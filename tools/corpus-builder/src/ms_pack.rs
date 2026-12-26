//! 합성 MS v2 팩(`Data/Packs/*.ms`) 쓰기. 읽는 쪽은 `wz_core::ms` 다.

/// MS v2 팩(`Data/Packs/<이름>_NNNNN.ms`)의 바이트. `entries` 는 팩 안 전체 경로(`Mob/0100100.img`)와
/// 이미지 본문이다. 암호 키가 파일 이름에서 나오므로 `file_name` 그대로 저장해야 열린다.
pub fn ms_v2_pack(file_name: &str, entries: &[(&str, &[u8])]) -> Vec<u8> {
    use wz_core::crypto::chacha::{derive_image_key, ChaCha20Stream};
    use wz_core::ms::{normalize_file_name, CHACHA20_KEY_OBSCURE, MS_V2_SUPPORTED_VERSION};

    const RAND: u8 = 0x42;
    // 읽을 때 난수 바이트를 부호 유지로 한 칸 민다.
    const RAND_SHIFTED: u8 = 0x21;
    const SALT_RAW: [u8; 2] = [0x10, 0x35];
    const ENTRY_KEY: [u8; 16] = [0x11; 16];

    let name = normalize_file_name(file_name);
    let sum: u32 = name.bytes().map(u32::from).sum();
    let salt: String = SALT_RAW
        .iter()
        .map(|&a| char::from(((u32::from(a | 0x4B) << 1) - u32::from(a) - 75) as u8))
        .collect();
    let salt_bytes: Vec<u8> = SALT_RAW
        .iter()
        .flat_map(|&a| [a ^ RAND_SHIFTED, 0])
        .collect();
    let salted: Vec<u8> = format!("{name}{salt}")
        .encode_utf16()
        .map(|c| c as u8)
        .collect();
    let len = salted.len();
    let header_key: [u8; 32] =
        std::array::from_fn(|i| salted[i % len].wrapping_add(i as u8) ^ CHACHA20_KEY_OBSCURE[i]);
    let table_key: [u8; 32] = std::array::from_fn(|i| {
        (i as u8).wrapping_add(((i % 3 + 2) as u8).wrapping_mul(salted[len - 1 - i % len]))
            ^ CHACHA20_KEY_OBSCURE[i]
    });

    let version = MS_V2_SUPPORTED_VERSION;
    let encrypted_version = version ^ RAND_SHIFTED;
    let hashed_salt_len = i32::from(SALT_RAW.len() as u8 ^ RAND_SHIFTED);
    let count = entries.len() as i32;
    let hash = hashed_salt_len
        + i32::from(encrypted_version)
        + i32::from(version)
        + count
        + salt_bytes.iter().map(|&b| i32::from(b)).sum::<i32>();

    let mut out = vec![RAND; (sum % 312 + 30) as usize];
    out.push(encrypted_version);
    out.extend_from_slice(&hashed_salt_len.to_le_bytes());
    out.extend_from_slice(&salt_bytes);
    let mut head = [0u8; 8];
    head[..4].copy_from_slice(&hash.to_le_bytes());
    head[4..].copy_from_slice(&count.to_le_bytes());
    ChaCha20Stream::new(&header_key, &[0; 12]).apply_keystream(&mut head);
    out.extend_from_slice(&head);
    out.resize(out.len() + (sum * 3 % 212 + 64) as usize, 0);

    // 엔트리 테이블: 64바이트 블록마다 카운터가 늘고, 필드가 블록 끝에 딱 맞게 끝나면 0 으로 돌아간다.
    let mut stream = ChaCha20Stream::new(&table_key, &[0; 12]);
    let mut used = 0usize;
    let mut start_pos = 0i32;
    let mut put = |out: &mut Vec<u8>, field: &[u8]| {
        let at = out.len();
        out.extend_from_slice(field);
        stream.apply_keystream(&mut out[at..]);
        used += field.len();
        if !field.is_empty() && used.is_multiple_of(64) {
            stream.reposition(0);
        }
    };
    for (path, body) in entries {
        let units: Vec<u16> = path.encode_utf16().collect();
        let size = body.len() as i32;
        let aligned = body.len().next_multiple_of(1024) as i32;
        let check =
            start_pos + size + aligned + ENTRY_KEY.iter().map(|&b| i32::from(b)).sum::<i32>();
        put(&mut out, &(units.len() as i32).to_le_bytes());
        put(
            &mut out,
            &units
                .iter()
                .flat_map(|u| u.to_le_bytes())
                .collect::<Vec<u8>>(),
        );
        for value in [check, 0, start_pos, size, aligned, 0, 0] {
            put(&mut out, &value.to_le_bytes());
        }
        put(&mut out, &ENTRY_KEY);
        put(&mut out, &0i32.to_le_bytes());
        put(&mut out, &0i32.to_le_bytes());
        start_pos += aligned / 1024;
    }

    out.resize(out.len().next_multiple_of(1024), 0);
    for (path, body) in entries {
        let at = out.len();
        out.extend_from_slice(body);
        let key = derive_image_key(&salt, path, &ENTRY_KEY);
        ChaCha20Stream::new_with_counter(&key.chacha_key, &key.chacha_nonce, key.chacha_counter)
            .apply_keystream(&mut out[at..at + body.len().min(1024)]);
        out.resize(out.len().next_multiple_of(1024), 0);
    }
    out
}

/// PKG1 의 루트 이미지를 모두 `dir` 아래 경로로 옮겨 담은 [`ms_v2_pack`]. 같은 데이터를
/// `Mob/Mob_000.wz` 와 `Packs/Mob_00000.ms` 두 배치로 만들 때 쓴다.
///
/// # Errors
///
/// `pkg1` 을 읽지 못하면 오류.
pub fn ms_v2_pack_from_pkg1(file_name: &str, dir: &str, pkg1: &[u8]) -> wz_error::Result<Vec<u8>> {
    let source = std::sync::Arc::new(wz_pool::MemorySource::new(pkg1.to_vec()));
    let archive = wz_core::WzArchive::open_source(source, 0)?;
    let tree = archive.read_tree()?;
    let mut bodies = Vec::new();
    for entry in &tree.root.entries {
        if let (Some(name), Some(offset)) = (entry.name.as_deref(), entry.offset) {
            let mut body = vec![0; entry.data_len as usize];
            archive.source().read_at(offset, &mut body)?;
            bodies.push((format!("{dir}/{name}"), body));
        }
    }
    let entries: Vec<(&str, &[u8])> = bodies
        .iter()
        .map(|(path, body)| (path.as_str(), body.as_slice()))
        .collect();
    Ok(ms_v2_pack(file_name, &entries))
}
