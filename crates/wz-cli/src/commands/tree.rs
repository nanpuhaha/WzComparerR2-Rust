use wz_app::ops::{EntryType, TreeEntry, TreeOutput};

pub fn cmd_tree(
    path: &std::path::Path,
    hash_version: u64,
    shallow: bool,
    json: bool,
    mode: super::daemon::DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    // `archive.tree`(#64)과 같은 함수. 버전·헤더 길이는 텍스트에만 쓴다.
    let relayed = super::relay::relay(
        mode,
        "archive.tree",
        &[("path", path)],
        serde_json::json!({
            "hash_version": hash_version,
            "shallow": shallow,
            "with_version": !json,
        }),
        super::relay::typed::<TreeOutput>,
    )?;
    let out = match relayed {
        Some(out) => out,
        None => wz_app::ops::tree_file(
            &wz_app::Engine::default(),
            path,
            hash_version,
            shallow,
            !json,
            &super::ops::local_context(),
        )?,
    };
    if json {
        println!("{}", serde_json::to_string(&out)?);
        return Ok(());
    }
    let (Some(version), Some(header_size)) = (&out.version, out.header_size) else {
        return Err("트리 결과에 버전이 없다".into());
    };
    println!("파일: {}", path.display());
    println!("프로파일: {} / KMST{}", version.reason, version.wz_version);
    println!("hashVersion: {}", version.hash_version);
    println!("headerSize: {header_size}");
    print_tree(&out);
    Ok(())
}

fn print_tree(tree: &TreeOutput) {
    println!("./");
    for entry in &tree.root {
        let (kind, name) = label(entry);
        match entry.offset {
            Some(off) => println!("  {kind} {name}  @{off} ({} 바이트)", entry.len),
            None => println!("  {kind} {name}  @? (오프셋 미해결)"),
        }
    }
    for block in &tree.subdirs {
        println!("├─ 하위 블록 ({} 엔트리)", block.len());
        for entry in block {
            let (kind, name) = label(entry);
            match entry.offset {
                Some(off) => println!("│  {kind} {name}  @{off}"),
                None => println!("│  {kind} {name}  @?"),
            }
        }
    }
}

/// 종류와 이름. 풀지 못한 이름은 빈 문자열로 온다.
fn label(entry: &TreeEntry) -> (&'static str, &str) {
    let kind = match entry.kind {
        EntryType::Dir => "dir ",
        EntryType::ImageRef => "img*",
        EntryType::Image => "img ",
    };
    let name = if entry.name.is_empty() {
        "<참조>"
    } else {
        &entry.name
    };
    (kind, name)
}
