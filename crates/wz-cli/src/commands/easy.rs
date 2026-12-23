use std::path::Path;

use wz_diff::easy_compare::SystemClock;

/// `wz easy-compare <old_wz> <new_wz> --out <dir>`.
///
/// 이미지 산출은 제외한다. HTML/CSS/인덱스만 만든다.
pub fn cmd_easy_compare(
    old_wz: &Path,
    new_wz: &Path,
    out: &Path,
    tooltip_roots: Option<wz_app::ops::TooltipRoots<'_>>,
    images: &wz_app::ops::EasyImageOptions,
) -> Result<(), Box<dyn std::error::Error>> {
    if tooltip_roots.is_some() && !images.tooltips.any() {
        return Err(
            "--old-root·--new-root 는 툴팁 그림용이라 --tooltips 와 함께 주어야 한다".into(),
        );
    }
    let cx = super::ops::local_context();
    let engine = wz_app::Engine::default();
    // 툴팁 데이터 루트·폰트·`String` 은 보고서를 쓰기 전에 확인한다(실패하면 아무것도 쓰지 않는다).
    let sides = tooltip_roots
        .map(|roots| wz_app::ops::TooltipSides::open(&engine, roots, &images.tooltips, &cx))
        .transpose()?;
    // 읽기·비교·HTML 쓰기는 `archive.easy_compare` 와 같은 `wz_app::ops::easy_compare` 가 한다.
    let summary = wz_app::ops::easy_compare(old_wz, new_wz, out, &SystemClock, images, None, &cx)?;
    println!(
        "=== EasyComparer HTML 출력 ===\n대상: {} ({} ← {})",
        summary.kind, summary.new_version, summary.old_version
    );
    for page in &summary.pages {
        println!(
            "{}: 변경 {} / 추가 {} / 제거 {} → {}",
            page.kind,
            page.changed,
            page.added,
            page.removed,
            out.join(&page.file).display()
        );
    }
    println!("index.html, style.css, {}.html", summary.kind);
    if let Some(ids) = &summary.tooltip_ids {
        print_tooltip_ids(ids);
        if let Some(sides) = &sides {
            let pages: Vec<String> = summary.pages.iter().map(|p| p.file.clone()).collect();
            let counts =
                wz_app::ops::save_tooltip_images(&engine, sides, ids, out, &pages, None, &cx)?;
            println!(
                "툴팁 그림: {}개, 두 쪽 모두 없음 {}, 렌더러 없음(NPC·업적) {}, 건너뜀 {}, 실패 {}",
                counts.written, counts.missing, counts.unsupported, counts.skipped, counts.failed
            );
            if !counts.folders.is_empty() {
                println!("  폴더: {}", counts.folders.join(", "));
            }
            if !counts.action_skills.is_empty() {
                let ids: Vec<String> = counts.action_skills.iter().map(i32::to_string).collect();
                println!("  바뀐 동작으로 더한 스킬: {}", ids.join(", "));
            }
            for failure in &counts.failures {
                println!(
                    "  실패 {} {}: {}",
                    serde_json::to_value(failure.kind)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_owned))
                        .unwrap_or_default(),
                    failure.id,
                    failure.message
                );
            }
            for warning in &counts.warnings {
                println!("  경고: {warning}");
            }
        }
    }
    if images.output_png {
        let assets = summary.assets;
        println!(
            "이미지·사운드: {}개 ({} 바이트), 실패 {}",
            assets.written, assets.bytes, assets.failed
        );
    }
    Ok(())
}

/// 모은 툴팁 ID 를 종류마다 한 줄로.
pub(crate) fn print_tooltip_ids(ids: &wz_app::ops::EasyTooltipIds) {
    let summary = ids.summary();
    println!(
        "툴팁 ID: {}",
        if summary.is_empty() {
            "없음"
        } else {
            &summary
        }
    );
    for (name, list) in [
        ("스킬", &ids.skill),
        ("아이템", &ids.item),
        ("장비", &ids.gear),
        ("맵", &ids.map),
        ("몬스터", &ids.mob),
        ("NPC", &ids.npc),
        ("퀘스트", &ids.quest),
        ("업적", &ids.achievement),
    ] {
        if !list.is_empty() {
            let line: Vec<String> = list.iter().map(ToString::to_string).collect();
            println!("  {name}: {}", line.join(", "));
        }
    }
    if !ids.changed_actions.is_empty() {
        println!("  바뀐 동작: {}", ids.changed_actions.join(", "));
    }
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
        super::cmd_easy_compare(
            &wz,
            &wz,
            &out,
            None,
            &wz_app::ops::EasyImageOptions::default(),
        )
        .unwrap();
        let html = std::fs::read_to_string(out.join("Map.html")).unwrap();
        assert!(html.contains("<a name=\"m_0\">변경:0</a>"));
        assert!(html.contains("<a name=\"m_1\">추가:0</a>"));
        assert!(html.contains("<a name=\"m_2\">제거:0</a>"));
        assert!(out.join("index.html").exists());
        let _ = std::fs::remove_dir_all(&out);
    }
}
