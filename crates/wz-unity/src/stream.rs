//! 원본 `IUnityDataStream`·`UnityFileDataStream`·`AddressableShieldDataStream`.

use std::fs::File;
use std::path::Path;
use std::sync::Mutex;

use aes::cipher::{BlockCipherDecrypt, KeyInit};
use aes::Aes256;
use sha2::{Digest, Sha256};

use crate::error::{unity_err, Result};

/// 임의 위치에서 읽을 수 있는 바이트 원천.
pub trait DataStream: Send + Sync {
    fn len(&self) -> u64;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `offset` 부터 `buf.len()` 바이트를 채운다. 모자라면 오류.
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<()>;
}

/// 메모리 위의 바이트(시험·작은 파일).
#[derive(Debug, Clone)]
pub struct MemoryStream {
    data: Vec<u8>,
}

impl MemoryStream {
    pub fn new(data: Vec<u8>) -> Self {
        Self { data }
    }
}

impl DataStream for MemoryStream {
    fn len(&self) -> u64 {
        self.data.len() as u64
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        let range = checked_range(offset, buf.len(), self.len())?;
        buf.copy_from_slice(&self.data[range]);
        Ok(())
    }
}

/// 디스크 파일. 읽기는 잠금 하나로 줄 세운다(원본과 같다).
#[derive(Debug)]
pub struct FileStream {
    file: Mutex<File>,
    len: u64,
}

impl FileStream {
    pub fn open(path: &Path) -> Result<Self> {
        let file =
            File::open(path).map_err(|e| unity_err!("{} 을 열지 못했다: {e}", path.display()))?;
        let len = file.metadata()?.len();
        Ok(Self {
            file: Mutex::new(file),
            len,
        })
    }
}

impl DataStream for FileStream {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        use std::io::{Read, Seek, SeekFrom};
        checked_range(offset, buf.len(), self.len)?;
        let mut file = self
            .file
            .lock()
            .map_err(|_| unity_err!("파일 잠금이 깨졌다"))?;
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(buf).map_err(|e| {
            unity_err!(
                "파일을 다 읽지 못했다: 위치 {offset}, {} 바이트: {e}",
                buf.len()
            )
        })
    }
}

fn checked_range(offset: u64, count: usize, len: u64) -> Result<std::ops::Range<usize>> {
    let end = offset.checked_add(count as u64);
    match end {
        Some(end) if end <= len => Ok(offset as usize..end as usize),
        _ => Err(unity_err!(
            "읽기 범위를 벗어났다: 위치 {offset}, {count} 바이트, 길이 {len}"
        )),
    }
}

const SHIELD_MAGIC: [u8; 4] = [0xA4, 0xAC, 0xEF, 0x29];
const SHIELD_PREFIX: usize = 12;
const SHIELD_MAX_HEADER: usize = 4096;
const SHIELD_KEY: usize = 32;
const SHIELD_IV: usize = 16;
const SHIELD_HASH: usize = 32;

/// Addressable Shield 로 감싼 번들. 앞부분(UnityFS 헤더)만 AES-256-CBC 로 감쌌고,
/// 풀어 낸 헤더 뒤에 원본 본문을 이어 붙인 스트림처럼 보인다.
///
/// 배치: `A4 AC EF 29` | plainLen i32 LE | cipherLen i32 LE | 암호문 | 키 32 | IV 16 |
/// SHA-256(앞 전부) 32 | 본문.
pub struct ShieldStream {
    source: Box<dyn DataStream>,
    header: Vec<u8>,
    body_offset: u64,
}

impl ShieldStream {
    fn open(source: Box<dyn DataStream>, prefix: [u8; SHIELD_PREFIX]) -> Result<Self> {
        let plain_len = i32::from_le_bytes([prefix[4], prefix[5], prefix[6], prefix[7]]);
        let cipher_len = i32::from_le_bytes([prefix[8], prefix[9], prefix[10], prefix[11]]);
        if plain_len < 0
            || plain_len as usize > SHIELD_MAX_HEADER
            || cipher_len != (plain_len / SHIELD_IV as i32 + 1) * SHIELD_IV as i32
        {
            return Err(unity_err!("Addressable Shield 헤더 길이가 맞지 않는다"));
        }
        let (plain_len, cipher_len) = (plain_len as usize, cipher_len as usize);
        let hash_offset = SHIELD_PREFIX + cipher_len + SHIELD_KEY + SHIELD_IV;
        let body_offset = hash_offset + SHIELD_HASH;
        if source.len() < body_offset as u64 {
            return Err(unity_err!("Addressable Shield 메타데이터가 잘렸다"));
        }
        let mut meta = vec![0u8; body_offset];
        source.read_at(0, &mut meta)?;
        let hash = Sha256::digest(&meta[..hash_offset]);
        // 원본처럼 차이를 모아 한 번에 비교한다.
        let diff = hash
            .iter()
            .zip(&meta[hash_offset..body_offset])
            .fold(0u8, |acc, (a, b)| acc | (a ^ b));
        if diff != 0 {
            return Err(unity_err!("Addressable Shield SHA-256 검증에 실패했다"));
        }
        let key = &meta[SHIELD_PREFIX + cipher_len..SHIELD_PREFIX + cipher_len + SHIELD_KEY];
        let mut iv = [0u8; SHIELD_IV];
        iv.copy_from_slice(&meta[SHIELD_PREFIX + cipher_len + SHIELD_KEY..hash_offset]);
        let header =
            aes256_cbc_pkcs7_decrypt(key, iv, &meta[SHIELD_PREFIX..SHIELD_PREFIX + cipher_len])
                .ok_or_else(|| unity_err!("Addressable Shield 헤더를 풀지 못했다"))?;
        if header.len() != plain_len {
            return Err(unity_err!(
                "Addressable Shield 로 푼 헤더 길이가 맞지 않는다: {} != {plain_len}",
                header.len()
            ));
        }
        Ok(Self {
            source,
            header,
            body_offset: body_offset as u64,
        })
    }
}

impl DataStream for ShieldStream {
    fn len(&self) -> u64 {
        self.header.len() as u64 + self.source.len() - self.body_offset
    }

    fn read_at(&self, mut offset: u64, buf: &mut [u8]) -> Result<()> {
        checked_range(offset, buf.len(), self.len())
            .map_err(|_| unity_err!("Addressable Shield 스트림 읽기 범위를 벗어났다"))?;
        let mut written = 0;
        let header_len = self.header.len() as u64;
        if offset < header_len {
            let take = (buf.len() as u64).min(header_len - offset) as usize;
            buf[..take].copy_from_slice(&self.header[offset as usize..offset as usize + take]);
            offset += take as u64;
            written = take;
        }
        if written < buf.len() {
            self.source
                .read_at(self.body_offset + offset - header_len, &mut buf[written..])?;
        }
        Ok(())
    }
}

/// 감싼 파일이면 [`ShieldStream`] 으로 바꾸고, 아니면 그대로 돌려준다.
pub fn wrap_if_shielded(source: Box<dyn DataStream>) -> Result<Box<dyn DataStream>> {
    if source.len() < 4 {
        return Ok(source);
    }
    let mut prefix = [0u8; SHIELD_PREFIX];
    source.read_at(0, &mut prefix[..4])?;
    if prefix[..4] != SHIELD_MAGIC {
        return Ok(source);
    }
    if source.len() < SHIELD_PREFIX as u64 {
        return Err(unity_err!("Addressable Shield 접두가 잘렸다"));
    }
    source.read_at(4, &mut prefix[4..])?;
    Ok(Box::new(ShieldStream::open(source, prefix)?))
}

fn aes256_cbc_pkcs7_decrypt(key: &[u8], iv: [u8; 16], data: &[u8]) -> Option<Vec<u8>> {
    if data.is_empty() || !data.len().is_multiple_of(16) {
        return None;
    }
    let cipher = Aes256::new_from_slice(key).ok()?;
    let mut prev = iv;
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.as_chunks::<16>().0 {
        let mut block = aes::Block::from(*chunk);
        cipher.decrypt_block(&mut block);
        out.extend(block.iter().zip(prev.iter()).map(|(a, b)| a ^ b));
        prev = *chunk;
    }
    let pad = *out.last()? as usize;
    if pad == 0 || pad > 16 || out[out.len() - pad..].iter().any(|&b| b as usize != pad) {
        return None;
    }
    out.truncate(out.len() - pad);
    Some(out)
}

/// 시험용: [`wrap_if_shielded`] 가 푸는 배치로 `plain` 의 앞 `header_len` 바이트를 감싼다.
#[cfg(test)]
pub(crate) fn shield_for_test(
    plain: &[u8],
    header_len: usize,
    key: [u8; 32],
    iv: [u8; 16],
) -> Vec<u8> {
    use aes::cipher::BlockCipherEncrypt;
    let header = &plain[..header_len];
    let pad = 16 - header.len() % 16;
    let mut padded = header.to_vec();
    padded.extend(std::iter::repeat_n(pad as u8, pad));
    let cipher = Aes256::new_from_slice(&key).unwrap();
    let mut prev = iv;
    let mut enc = Vec::new();
    for chunk in padded.as_chunks::<16>().0 {
        let mut block = aes::Block::from(*chunk);
        for (b, p) in block.iter_mut().zip(prev.iter()) {
            *b ^= p;
        }
        cipher.encrypt_block(&mut block);
        prev.copy_from_slice(&block);
        enc.extend_from_slice(&block);
    }
    let mut out = SHIELD_MAGIC.to_vec();
    out.extend_from_slice(&(header.len() as i32).to_le_bytes());
    out.extend_from_slice(&(enc.len() as i32).to_le_bytes());
    out.extend_from_slice(&enc);
    out.extend_from_slice(&key);
    out.extend_from_slice(&iv);
    let hash = Sha256::digest(&out);
    out.extend_from_slice(&hash);
    out.extend_from_slice(&plain[header_len..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain() -> Vec<u8> {
        (0u8..=200).collect()
    }

    #[test]
    fn plain_streams_pass_through() {
        let s = wrap_if_shielded(Box::new(MemoryStream::new(plain()))).unwrap();
        let mut buf = [0u8; 3];
        s.read_at(10, &mut buf).unwrap();
        assert_eq!(buf, [10, 11, 12]);
        assert!(s.read_at(199, &mut buf).is_err());
    }

    #[test]
    fn shield_unwraps_the_header_and_keeps_the_body() {
        let data = plain();
        let shielded = shield_for_test(&data, 40, [7; 32], [3; 16]);
        assert_ne!(shielded[..40], data[..40]);
        let s = wrap_if_shielded(Box::new(MemoryStream::new(shielded))).unwrap();
        assert_eq!(s.len(), data.len() as u64);
        let mut all = vec![0u8; data.len()];
        s.read_at(0, &mut all).unwrap();
        assert_eq!(all, data);
        // 헤더와 본문 경계에 걸친 읽기
        let mut mid = [0u8; 10];
        s.read_at(35, &mut mid).unwrap();
        assert_eq!(mid[..], data[35..45]);
    }

    #[test]
    fn shield_rejects_a_bad_hash() {
        let mut shielded = shield_for_test(&plain(), 40, [7; 32], [3; 16]);
        let hash_at = 12 + 48 + 32 + 16;
        shielded[hash_at] ^= 1;
        let err = wrap_if_shielded(Box::new(MemoryStream::new(shielded)))
            .err()
            .unwrap();
        assert!(err.message().contains("SHA-256"), "{err}");
    }

    #[test]
    fn file_stream_reads_ranges() {
        let dir = std::env::temp_dir().join(format!("wz-unity-fs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.bin");
        std::fs::write(&path, plain()).unwrap();
        let s = FileStream::open(&path).unwrap();
        let mut buf = [0u8; 2];
        s.read_at(100, &mut buf).unwrap();
        assert_eq!(buf, [100, 101]);
        assert!(s.read_at(200, &mut buf).is_err());
        drop(s);
        std::fs::remove_file(&path).unwrap();
    }
}
