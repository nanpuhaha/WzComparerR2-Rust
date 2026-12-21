use super::image::{dump_node_to_json, print_node};

pub fn print_diffs(title: &str, diffs: &[wz_diff::DiffItem]) {
    use wz_diff::DiffType;
    println!("{title} (총 {} 건)", diffs.len());
    for d in diffs {
        let tag = match d.diff_type {
            DiffType::Append => "+",
            DiffType::Delete => "-",
            DiffType::Changed => "*",
        };
        println!("[{tag}] {} ({})", d.path, d.description);
    }
}
pub fn cmd_diff(
    old_wz: &std::path::Path,
    new_wz: &std::path::Path,
    old_offset: Option<u64>,
    new_offset: Option<u64>,
    json: bool,
    png_comparison: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    use wz_app::ops::{diff_items, DiffFiles};
    use wz_diff::PngComparison;

    let png = match png_comparison.unwrap_or("size-and-data") {
        "size" => PngComparison::SizeOnly,
        "size-and-data" | "size_and_data" => PngComparison::SizeAndDataLength,
        // 원본 `WzFileComparer.PngComparison.Pixel` — 압축 해제된 픽셀 바이트 비교.
        "pixel" => PngComparison::Pixel,
        other => {
            return Err(
                format!("알 수 없는 PNG 비교 정책: {other} (size | size-and-data | pixel)").into(),
            )
        }
    };

    // 비교는 `archive.diff` 와 같은 `wz-app` 함수가 한다. 여기서는 출력만 맡는다.
    let single_image = old_offset.is_some() || new_offset.is_some();
    let diffs = diff_items(
        &wz_app::Engine::default(),
        &DiffFiles {
            old: old_wz,
            new: new_wz,
            old_offset,
            new_offset,
            png,
        },
        &super::ops::local_context(),
    )?;
    if json {
        println!("{}", serde_json::to_string_pretty(&diffs)?);
    } else if single_image {
        print_diffs("=== 이미지 노드 차이점 ===", &diffs);
    } else {
        print_diffs("=== WZ 디렉터리 트리 차이점 ===", &diffs);
    }
    Ok(())
}
pub fn cmd_dump(
    path: &std::path::Path,
    offset: u64,
    json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let archive = wz_core::WzArchive::open(path)?;
    let root = archive.parse_image_at(offset)?;

    if json {
        let dump_json = dump_node_to_json(&root);
        println!("{}", serde_json::to_string_pretty(&dump_json)?);
    } else {
        println!("=== 이미지 캔버스/노드 덤프 @{offset} ===");
        print_node(&root, 0, 0);
    }
    Ok(())
}
