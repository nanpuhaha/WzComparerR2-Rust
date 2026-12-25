//! `wz unity-*`: 메이플스토리 월드 Classic World(Unity) 데이터(#151). `unity.*` 연산과 같은 함수를 쓴다.

use std::path::Path;

use serde_json::{json, Value};

use super::daemon::DaemonMode;
use super::relay::{relay, typed, with_artifact};

/// `wz unity-info`.
pub fn cmd_unity_info(
    root: &Path,
    json: bool,
    mode: DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    let relayed = relay(mode, "unity.info", &[("root", root)], json!({}), Ok)?;
    let out: Value = match relayed {
        Some(out) => out,
        None => serde_json::to_value(wz_app::ops::unity_info(&wz_app::Engine::default(), root)?)?,
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }
    let client = out["client"]["display_name"]
        .as_str()
        .unwrap_or("(이름 없음)");
    println!("{client}");
    println!(
        "  번들 폴더 {}",
        out["bundle_dir"].as_str().unwrap_or_default()
    );
    println!(
        "  번들 {}, 이미지 {}, 소리 묶음 {}, 프리팹 {}, 스프라이트시트 {}, 스프라이트셋 {}",
        out["bundles"],
        out["images"],
        out["sound_groups"],
        out["prefabs"],
        out["sprite_sheets"],
        out["sprite_sets"]
    );
    Ok(())
}

/// `wz unity-ls`.
pub fn cmd_unity_ls(
    root: &Path,
    path: &str,
    json: bool,
    mode: DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    let relayed = relay(
        mode,
        "unity.list",
        &[("root", root)],
        json!({ "path": path }),
        Ok,
    )?;
    let out: Value = match relayed {
        Some(out) => out,
        None => serde_json::to_value(wz_app::ops::unity_list(
            &wz_app::Engine::default(),
            root,
            path,
        )?)?,
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }
    for item in out["items"].as_array().into_iter().flatten() {
        let name = item["name"].as_str().unwrap_or_default();
        match item["kind"].as_str().unwrap_or_default() {
            "dir" => println!("{name}/"),
            "image" => println!("{name}"),
            kind => println!("{name}  [{kind}]"),
        }
    }
    Ok(())
}

/// `wz unity-image`: PNG 를 `out` 에 쓴다.
pub fn cmd_unity_image(
    root: &Path,
    path: &str,
    region: Option<&str>,
    out: &Path,
    mode: DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    let relayed = relay(
        mode,
        "unity.image",
        &[("root", root)],
        json!({ "path": path, "region": region }),
        with_artifact("png"),
    )?;
    let (output, bytes) = match relayed {
        Some(done) => done,
        None => {
            let source = wz_app::Engine::default().unity_source(root)?;
            let image = wz_app::ops::unity_png(&source, path.trim_matches('/'), region)?;
            (
                json!({ "width": image.width, "height": image.height }),
                image.bytes,
            )
        }
    };
    std::fs::write(out, &bytes)?;
    println!(
        "{} ({}x{})",
        out.display(),
        output["width"],
        output["height"]
    );
    Ok(())
}

/// `wz unity-sound`: 소리 조각을 Ogg Vorbis 로 `out` 에 쓴다.
pub fn cmd_unity_sound(
    root: &Path,
    path: &str,
    out: &Path,
    mode: DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    let relayed = relay(
        mode,
        "unity.sound",
        &[("root", root)],
        json!({ "path": path }),
        with_artifact("ogg"),
    )?;
    let (output, bytes) = match relayed {
        Some(done) => done,
        None => {
            let source = wz_app::Engine::default().unity_source(root)?;
            let sound = wz_app::ops::unity_ogg(&source, path.trim_matches('/'))?;
            let output = json!({
                "channels": sound.channels,
                "frequency": sound.frequency,
                "duration_ms": sound.duration_ms,
            });
            (output, sound.bytes)
        }
    };
    std::fs::write(out, &bytes)?;
    println!(
        "{} ({}ch {}Hz {}ms)",
        out.display(),
        output["channels"],
        output["frequency"],
        output["duration_ms"]
    );
    Ok(())
}

/// `wz unity-compare`: 두 Classic World 데이터의 이미지별 차이.
pub fn cmd_unity_compare(
    old: &Path,
    new: &Path,
    pixels: bool,
    json: bool,
    mode: DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    let options = wz_unity_compare_options(pixels);
    let relayed = relay(
        mode,
        "unity.compare",
        &[("old", old), ("new", new)],
        json!({ "pixels": options.pixels, "max_node_changes": options.max_node_changes }),
        typed::<wz_app::ops::UnityCompareOutput>,
    )?;
    let out = match relayed {
        Some(out) => out,
        None => wz_app::ops::unity_compare(
            &wz_app::Engine::default(),
            old,
            new,
            options,
            &super::ops::local_context(),
        )?,
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }
    println!(
        "추가 {} · 제거 {} · 변경 {}{}",
        out.added,
        out.removed,
        out.changed,
        if out.truncated {
            " (목록 잘림)"
        } else {
            ""
        }
    );
    for change in &out.changes {
        for line in change_lines(change) {
            println!("{line}");
        }
    }
    Ok(())
}

/// `wz unity-easy-compare`: 두 Classic World 데이터의 EasyComparer HTML 보고서를 `out` 에 쓴다.
pub fn cmd_unity_easy_compare(
    old: &Path,
    new: &Path,
    out: &Path,
    options: &wz_app::ops::UnityEasyOptions,
) -> Result<(), Box<dyn std::error::Error>> {
    let summary = wz_app::ops::unity_easy_compare(
        &wz_app::Engine::default(),
        old,
        new,
        out,
        &wz_diff::easy_compare::SystemClock,
        options,
        &super::ops::local_context(),
    )?;
    println!("=== EasyComparer HTML 출력 (Classic World) ===");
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
    if let Some(ids) = &summary.tooltip_ids {
        super::easy::print_tooltip_ids(ids);
    }
    println!("{}", out.join("index.html").display());
    Ok(())
}

/// 이미지 변화 하나를 텍스트 줄로. 경로·값·오류 모두 한 줄씩 남는다.
fn change_lines(change: &wz_app::ops::UnityImageChange) -> Vec<String> {
    let mark = match &*change.kind {
        "added" => "+",
        "removed" => "-",
        _ => "~",
    };
    let mut lines = vec![format!(
        "{mark} {} [{}]",
        one_line(&change.path),
        change.content
    )];
    for node in &change.nodes {
        lines.push(format!(
            "    {} {}: {} → {}",
            node.kind,
            one_line(&node.path),
            node.old.as_deref().map_or("∅".into(), one_line),
            node.new.as_deref().map_or("∅".into(), one_line)
        ));
    }
    if change.truncated {
        lines.push("    … 마디 변화가 더 있다(상한에서 잘림, --json 도 같다)".into());
    }
    if let Some(err) = &change.error {
        lines.push(format!("    읽지 못함: {}", one_line(err)));
    }
    lines
}

/// 데이터 값의 줄바꿈·탭을 `\\n` 처럼 적어 변화 하나가 한 줄에 남게 한다.
fn one_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
    out
}

fn wz_unity_compare_options(pixels: bool) -> wz_app::ops::UnityCompareOptions {
    wz_app::ops::UnityCompareOptions {
        pixels,
        ..wz_app::ops::UnityCompareOptions::default()
    }
}

#[cfg(test)]
mod tests {
    use super::{change_lines, one_line};

    #[test]
    fn data_values_stay_on_one_line() {
        assert_eq!(one_line("a\nb\r\tc\\d"), "a\\nb\\r\\tc\\\\d");
        assert_eq!(one_line("한 줄"), "한 줄");
    }

    #[test]
    fn read_errors_stay_on_one_line() {
        let change = wz_app::ops::UnityImageChange {
            path: "Character/a.img".into(),
            kind: "changed".into(),
            content: "wzjs".into(),
            nodes: Vec::new(),
            truncated: false,
            error: Some("stand\n0: 깨짐".into()),
        };
        let lines = change_lines(&change);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1], "    읽지 못함: stand\\n0: 깨짐");
    }
}
