//! 합성 MS v2 팩을 `wz-core` 로 읽어 원래 이미지 본문이 나오는지 확인한다.

#![allow(clippy::unwrap_used)]

#[test]
fn ms_v2_pack_reads_back() {
    let dir = tempdir();
    // 엔트리 경계가 64바이트 블록과 여러 위치에서 만나고, 본문이 암호 구간(1024)을 넘게 한다.
    let bodies: Vec<(String, Vec<u8>)> = (0..200usize)
        .map(|i| {
            let name = format!("Mob/{}{i}.img", "x".repeat(i % 37));
            (name, (0..i * 13).map(|b| (b * 7 + i) as u8).collect())
        })
        .collect();
    let entries: Vec<(&str, &[u8])> = bodies
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    let path = dir.join("Mob_00000.ms");
    std::fs::write(&path, corpus_builder::ms_v2_pack("Mob_00000.ms", &entries)).unwrap();
    let archive = wz_core::WzArchive::open(&path).unwrap();
    assert_eq!(archive.detection().detected.profile, "MS_V2");
    for (name, body) in &bodies {
        if body.is_empty() {
            continue;
        }
        let at = archive.find_entry_offset(name).unwrap();
        let mut got = vec![0u8; body.len()];
        archive.source().read_at(at, &mut got).unwrap();
        assert_eq!(&got, body, "{name}");
    }
    drop(archive);
    std::fs::remove_dir_all(dir).unwrap();
}

fn tempdir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("corpus-ms-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
