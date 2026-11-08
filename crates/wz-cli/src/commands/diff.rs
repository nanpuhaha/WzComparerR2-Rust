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
    use wz_diff::{DiffEngine, PngByteSources, PngComparison};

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

    let (old_off, new_off) = match (old_offset, new_offset) {
        (Some(o1), Some(o2)) => (Some(o1), Some(o2)),
        (Some(o1), None) => (Some(o1), Some(o1)),
        (None, Some(o2)) => (Some(o2), Some(o2)),
        (None, None) => (None, None),
    };

    match (old_off, new_off) {
        (Some(o1), Some(o2)) => {
            let a1 = wz_core::WzArchive::open(old_wz)?;
            let a2 = wz_core::WzArchive::open(new_wz)?;
            let n1 = a1.parse_image_at(o1)?;
            let n2 = a2.parse_image_at(o2)?;
            // 단일 이미지 경로도 아카이브 소스를 넘겨야 `Pixel` 이 동작한다.
            let diffs = DiffEngine::diff_core_nodes_with_sources(
                Some(&n1),
                Some(&n2),
                "root",
                png,
                PngByteSources::new(Some(a1.source()), Some(a2.source())),
            );
            if json {
                println!("{}", serde_json::to_string_pretty(&diffs)?);
            } else {
                print_diffs("=== 이미지 노드 차이점 ===", &diffs);
            }
        }
        _ => {
            let a1 = wz_core::WzArchive::open(old_wz)?;
            let a2 = wz_core::WzArchive::open(new_wz)?;
            let t1 = a1.read_tree()?;
            let t2 = a2.read_tree()?;
            // 디렉터리 트리 비교는 `.img` 내부를 펼치지 않으므로 `Pixel`
            // 정책을 쓸 수 없다. 아카이브 경로는 이미지를 펼치면서 각
            // `PngRef` 의 바이트 소스도 함께 넘긴다.
            let diffs = DiffEngine::diff_archives_with(&a1, &t1, &a2, &t2, "root", png);

            if json {
                println!("{}", serde_json::to_string_pretty(&diffs)?);
            } else {
                print_diffs("=== WZ 디렉터리 트리 차이점 ===", &diffs);
            }
        }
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
