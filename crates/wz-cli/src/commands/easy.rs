use std::path::Path;

use wz_diff::easy_compare::{
    easy_compare_files, load_easy_file, EasyOptions, EasyReport, SystemClock,
};

/// `wz easy-compare <old_wz> <new_wz> --out <dir>`.
///
/// 이미지 산출은 제외한다. HTML/CSS/인덱스만 만든다.
pub fn cmd_easy_compare(
    old_wz: &Path,
    new_wz: &Path,
    out: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let (old_file, old_version) =
        load_easy_file(old_wz).map_err(Box::<dyn std::error::Error>::from)?;
    let (new_file, new_version) =
        load_easy_file(new_wz).map_err(Box::<dyn std::error::Error>::from)?;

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
