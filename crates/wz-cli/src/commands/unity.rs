//! `wz unity-*`: 메이플스토리 월드 Classic World(Unity) 데이터(#151). `unity.*` 연산과 같은 함수를 쓴다.

use std::path::Path;

/// `wz unity-info`.
pub fn cmd_unity_info(root: &Path, json: bool) -> Result<(), Box<dyn std::error::Error>> {
    let out = serde_json::to_value(wz_app::ops::unity_info(&wz_app::Engine::default(), root)?)?;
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
pub fn cmd_unity_ls(root: &Path, path: &str, json: bool) -> Result<(), Box<dyn std::error::Error>> {
    let out = serde_json::to_value(wz_app::ops::unity_list(
        &wz_app::Engine::default(),
        root,
        path,
    )?)?;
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
) -> Result<(), Box<dyn std::error::Error>> {
    let engine = wz_app::Engine::default();
    let source = engine.unity_source(root)?;
    let image = wz_app::ops::unity_png(&source, path.trim_matches('/'), region)?;
    std::fs::write(out, &image.bytes)?;
    println!("{} ({}x{})", out.display(), image.width, image.height);
    Ok(())
}

/// `wz unity-sound`: 소리 조각을 Ogg Vorbis 로 `out` 에 쓴다.
pub fn cmd_unity_sound(
    root: &Path,
    path: &str,
    out: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let engine = wz_app::Engine::default();
    let source = engine.unity_source(root)?;
    let sound = wz_app::ops::unity_ogg(&source, path.trim_matches('/'))?;
    std::fs::write(out, &sound.bytes)?;
    println!(
        "{} ({}ch {}Hz {}ms)",
        out.display(),
        sound.channels,
        sound.frequency,
        sound.duration_ms
    );
    Ok(())
}
