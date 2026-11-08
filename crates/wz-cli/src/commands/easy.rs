use std::path::Path;

use wz_core::dirtree::{node_type, DirBlock};
use wz_diff::easy_compare::{
    detect_wz_type, easy_compare_files, easy_node_from_dir_entry, EasyFile, EasyNode, EasyOptions,
    EasyReport, SystemClock,
};

/// [`DirTree`] 를 [`EasyNode`] 로 옮긴다.
///
/// `blocks` 는 하위 디렉터리 블록의 선형 목록이고, `cursor` 는 원본
/// `Wz_File.GetDirTree` 가 블록을 소비하는 순서(전위 순회)를 따른다.
fn build_children(
    block: &DirBlock,
    blocks: &[DirBlock],
    cursor: &mut usize,
    archive: &wz_core::WzArchive,
) -> Vec<EasyNode> {
    let mut out = Vec::new();
    for entry in &block.entries {
        let name = entry
            .name
            .clone()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "<unnamed>".to_string());
        if entry.node_type == node_type::DIRECTORY {
            let mut node = EasyNode::new(name);
            if let Some(sub) = blocks.get(*cursor) {
                *cursor += 1;
                node.children = build_children(sub, blocks, cursor, archive);
            }
            out.push(node);
        } else {
            // `.img` 엔트리. 내부 트리 파싱에 실패하면 원본 `TryExtract` 실패와
            // 같이 메타만 남는다.
            out.push(easy_node_from_dir_entry(entry, &|offset| {
                archive.parse_image_at(offset).ok()
            }));
        }
    }
    out
}

fn load_archive_file(path: &Path) -> Result<(EasyFile, i32), Box<dyn std::error::Error>> {
    let archive = wz_core::WzArchive::open(path)?;
    let tree = archive.read_tree()?;
    let root_name = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "root".to_string());
    let mut cursor = 0;
    let children = build_children(&tree.root, &tree.blocks, &mut cursor, &archive);
    let child_names: Vec<String> = children.iter().map(|c| c.name.clone()).collect();
    let kind = detect_wz_type(&root_name, &child_names);
    let version = archive.detection().profile.wz_version as i32;
    let file_size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| root_name.clone());

    let mut node = EasyNode::new(root_name);
    node.children = children;
    Ok((
        EasyFile {
            kind,
            file_name,
            file_size,
            version,
            merged: Vec::new(),
            sub_files: Vec::new(),
            node,
        },
        version,
    ))
}

/// `wz easy-compare <old_wz> <new_wz> --out <dir>`.
///
/// 이미지 산출은 제외한다. HTML/CSS/인덱스만 만든다.
pub fn cmd_easy_compare(
    old_wz: &Path,
    new_wz: &Path,
    out: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let (old_file, old_version) = load_archive_file(old_wz)?;
    let (new_file, new_version) = load_archive_file(new_wz)?;

    if new_file.kind == "Base" || old_file.kind == "Base" {
        return Err("Base WZ 의 하위 파일 분할 비교는 아직 미이식입니다. \
             단일 타입 WZ(Character_000.wz 등)를 지정하세요."
            .into());
    }

    let opts = EasyOptions {
        // 1차 범위: PNG/MP3 실제 산출 없음.
        output_png: false,
        output_added_img: false,
        output_removed_img: false,
        ..EasyOptions::default()
    };
    let mut report = EasyReport::default();
    easy_compare_files(
        &new_file,
        &old_file,
        out,
        &mut report,
        &opts,
        &SystemClock,
        None,
    )?;

    let index = report.index_document(new_version, old_version);
    std::fs::write(out.join("index.html"), index.as_bytes())?;

    println!(
        "=== EasyComparer HTML 출력 ===\n대상: {} ({} ← {})",
        new_file.kind, new_version, old_version
    );
    for page in &report.pages {
        println!(
            "{}: 변경 {} / 추가 {} / 제거 {} → {}",
            page.kind,
            page.changed,
            page.added,
            page.removed,
            page.path.display()
        );
    }
    println!("index.html, style.css, {}.html", new_file.kind);
    Ok(())
}

#[cfg(test)]
mod tests {
    /// 실제 `Map0_000.wz` self-compare → 0건 출력 스모크.
    #[test]
    fn real_self_compare_has_zero_diffs() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let wz = root.join("Map/Map/Map0/Map0_000.wz");
        if !wz.exists() {
            return;
        }
        let out = std::env::temp_dir().join(format!(
            "wz_easy_cli_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        super::cmd_easy_compare(&wz, &wz, &out).unwrap();
        let html = std::fs::read_to_string(out.join("Map.html")).unwrap();
        assert!(html.contains("<a name=\"m_0\">변경:0</a>"));
        assert!(html.contains("<a name=\"m_1\">추가:0</a>"));
        assert!(html.contains("<a name=\"m_2\">제거:0</a>"));
        assert!(out.join("index.html").exists());
        let _ = std::fs::remove_dir_all(&out);
    }
}
