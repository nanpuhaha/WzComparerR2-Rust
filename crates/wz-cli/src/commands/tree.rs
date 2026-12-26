pub fn cmd_tree(
    path: &std::path::Path,
    hash_version: u64,
    shallow: bool,
    json: bool,
    mode: super::daemon::DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    use wz_core::WzArchive;

    if json {
        // `archive.tree`(#64)과 같은 함수.
        let relayed = super::relay::relay(
            mode,
            "archive.tree",
            &[("path", path)],
            serde_json::json!({ "hash_version": hash_version, "shallow": shallow }),
            super::relay::typed::<wz_app::ops::TreeOutput>,
        )?;
        let out = match relayed {
            Some(out) => out,
            None => wz_app::ops::tree_file(
                &wz_app::Engine::default(),
                path,
                hash_version,
                shallow,
                &super::ops::local_context(),
            )?,
        };
        println!("{}", serde_json::to_string(&out)?);
        return Ok(());
    }

    let archive = WzArchive::open_with_hash_version(path, hash_version)?;

    println!("파일: {}", archive.source().describe());
    println!(
        "프로파일: {} / KMST{}",
        archive.detection().reason,
        archive.detection().profile.wz_version
    );
    println!("hashVersion: {:#018x}", archive.detection().hash_version);
    println!("headerSize: {}", archive.detection().detected.header_len);

    let tree = archive.read_tree_with_mode(shallow)?;
    print_tree(&tree, 0);
    Ok(())
}
pub fn print_tree(tree: &wz_core::dirtree::DirTree, indent: usize) {
    use wz_core::dirtree::node_type;
    let pad = "  ".repeat(indent);
    println!("{}./", pad);
    for e in &tree.root.entries {
        let kind = match e.node_type {
            node_type::DIRECTORY => "dir ",
            node_type::IMAGE_NAMED_BY_REF => "img*",
            _ => "img ",
        };
        let name = e.name.as_deref().unwrap_or("<참조>");
        match e.offset {
            Some(off) => println!("{pad}  {kind} {name}  @{off} ({} 바이트)", e.data_len),
            None => println!("{pad}  {kind} {name}  @? (오프셋 미해결)"),
        }
    }
    for b in &tree.blocks {
        println!("{}├─ 하위 블록 ({} 엔트리)", pad, b.entries.len());
        for e in &b.entries {
            let kind = match e.node_type {
                node_type::DIRECTORY => "dir ",
                node_type::IMAGE_NAMED_BY_REF => "img*",
                _ => "img ",
            };
            let name = e.name.as_deref().unwrap_or("<참조>");
            match e.offset {
                Some(off) => println!("{pad}│  {kind} {name}  @{off}"),
                None => println!("{pad}│  {kind} {name}  @?"),
            }
        }
    }
}
