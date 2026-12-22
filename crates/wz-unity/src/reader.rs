//! 원본 `UnityByteReader`: 엔디언을 고를 수 있는 바이트 리더.

use crate::error::{unity_err, Result};

/// 빌린 바이트 위를 앞으로만 읽는다. 모든 읽기는 남은 길이를 넘으면 오류다.
#[derive(Debug, Clone)]
pub struct ByteReader<'a> {
    buf: &'a [u8],
    pos: usize,
    little_endian: bool,
}

impl<'a> ByteReader<'a> {
    pub fn new(buf: &'a [u8], little_endian: bool) -> Self {
        Self {
            buf,
            pos: 0,
            little_endian,
        }
    }

    pub fn is_little_endian(&self) -> bool {
        self.little_endian
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    pub fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    pub fn is_empty(&self) -> bool {
        self.pos >= self.buf.len()
    }

    pub fn skip(&mut self, count: usize) -> Result<()> {
        self.take(count).map(|_| ())
    }

    /// 4바이트 경계로 맞춘다.
    pub fn align4(&mut self) -> Result<()> {
        let aligned = (self.pos + 3) & !3;
        if aligned > self.buf.len() {
            return Err(unity_err!(
                "정렬이 범위를 넘는다: {} 바이트가 필요한데 {} 바이트 남음",
                aligned - self.pos,
                self.remaining()
            ));
        }
        self.pos = aligned;
        Ok(())
    }

    pub fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        if self.remaining() < count {
            return Err(unity_err!(
                "데이터가 잘렸다: {count} 바이트가 필요한데 {} 바이트 남음(위치 {})",
                self.remaining(),
                self.pos
            ));
        }
        let out = &self.buf[self.pos..self.pos + count];
        self.pos += count;
        Ok(out)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut out = [0u8; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    pub fn bool(&mut self) -> Result<bool> {
        Ok(self.u8()? != 0)
    }

    pub fn u16(&mut self) -> Result<u16> {
        let b = self.array::<2>()?;
        Ok(if self.little_endian {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    }

    pub fn i16(&mut self) -> Result<i16> {
        Ok(self.u16()? as i16)
    }

    pub fn u32(&mut self) -> Result<u32> {
        let b = self.array::<4>()?;
        Ok(if self.little_endian {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    }

    pub fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }

    pub fn u64(&mut self) -> Result<u64> {
        let b = self.array::<8>()?;
        Ok(if self.little_endian {
            u64::from_le_bytes(b)
        } else {
            u64::from_be_bytes(b)
        })
    }

    pub fn i64(&mut self) -> Result<i64> {
        Ok(self.u64()? as i64)
    }

    pub fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_bits(self.u32()?))
    }

    /// NUL 로 끝나는 UTF-8 문자열. 깨진 바이트는 U+FFFD 로 바꾼다(원본 `Encoding.UTF8`).
    pub fn cstring(&mut self) -> Result<String> {
        let rest = &self.buf[self.pos..];
        let Some(end) = rest.iter().position(|&b| b == 0) else {
            return Err(unity_err!("C 문자열이 끝나지 않는다(위치 {})", self.pos));
        };
        let value = String::from_utf8_lossy(&rest[..end]).into_owned();
        self.pos += end + 1;
        Ok(value)
    }

    /// 길이(u32)가 앞에 붙고 4바이트로 정렬되는 문자열.
    pub fn aligned_string(&mut self) -> Result<String> {
        let bytes = self.byte_vector()?;
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }

    /// 길이(u32)가 앞에 붙고 4바이트로 정렬되는 바이트 배열.
    pub fn byte_vector(&mut self) -> Result<&'a [u8]> {
        let len = self.u32()? as usize;
        if len > self.remaining() {
            return Err(unity_err!(
                "길이가 맞지 않는다: {len}(남은 {} 바이트)",
                self.remaining()
            ));
        }
        let value = self.take(len)?;
        self.align4()?;
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_endians() {
        let data = [0x01, 0x02, 0x03, 0x04];
        assert_eq!(ByteReader::new(&data, false).u32().unwrap(), 0x0102_0304);
        assert_eq!(ByteReader::new(&data, true).u32().unwrap(), 0x0403_0201);
        assert_eq!(ByteReader::new(&data, true).u16().unwrap(), 0x0201);
    }

    #[test]
    fn strings_and_alignment() {
        let mut data = b"ab\0".to_vec();
        data.push(0); // 정렬 맞춤
        data.extend_from_slice(&3u32.to_le_bytes());
        data.extend_from_slice(b"xyz\0");
        data.extend_from_slice(&7u32.to_le_bytes());
        let mut r = ByteReader::new(&data, true);
        assert_eq!(r.cstring().unwrap(), "ab");
        r.align4().unwrap();
        assert_eq!(r.aligned_string().unwrap(), "xyz");
        assert_eq!(r.position(), 12);
        assert_eq!(r.u32().unwrap(), 7);
        assert!(r.is_empty());
    }

    #[test]
    fn truncation_is_an_error() {
        let data = [0u8; 3];
        let mut r = ByteReader::new(&data, true);
        assert!(r.u32().is_err());
        assert!(ByteReader::new(b"abc", true).cstring().is_err());
        let mut long = 100u32.to_le_bytes().to_vec();
        long.extend_from_slice(b"abc");
        assert!(ByteReader::new(&long, true).byte_vector().is_err());
    }
}
