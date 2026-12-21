//! `wz sound` — Sound_DX8 정보/추출/재생.

use std::path::Path;

pub fn cmd_sound(
    wz_path: &Path,
    sound_path: &str,
    out: Option<&Path>,
    play: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let clean = sound_path.trim_matches('/');
    let Some((img_name, sub)) = clean.split_once('/') else {
        return Err("사운드 경로는 '<이미지>.img/<이름>' 형식이어야 합니다".into());
    };
    let img_name = if img_name.ends_with(".img") {
        img_name.to_string()
    } else {
        format!("{img_name}.img")
    };
    // 경로 해석과 추출은 `sound.export` 와 같은 `wz-app` 함수가 한다.
    let engine = wz_app::Engine::default();
    let cx = super::ops::local_context();
    let extracted = wz_app::ops::export_sound(&engine, wz_path, &format!("{img_name}/{sub}"), &cx)?;
    println!(
        "sound: {} codec={:?} ext={} data_len={} duration_ms={} format={:?}",
        sound_path,
        extracted.codec,
        extracted.extension,
        extracted.data_len,
        extracted.duration_ms,
        extracted.format
    );

    let target = match out {
        Some(path) => {
            let path = if path.extension().is_none() {
                path.with_extension(extracted.extension)
            } else {
                path.to_path_buf()
            };
            std::fs::write(&path, &extracted.bytes)?;
            println!("저장: {} ({} bytes)", path.display(), extracted.bytes.len());
            Some(path)
        }
        None if play => {
            let path = std::env::temp_dir().join(format!(
                "wz-sound-{}.{}",
                std::process::id(),
                extracted.extension
            ));
            std::fs::write(&path, &extracted.bytes)?;
            Some(path)
        }
        None => None,
    };

    if play {
        let path = target.ok_or("재생할 파일이 없습니다")?;
        #[cfg(target_os = "macos")]
        let status = std::process::Command::new("afplay").arg(&path).status()?;
        #[cfg(not(target_os = "macos"))]
        let status = std::process::Command::new("ffplay")
            .args(["-nodisp", "-autoexit"])
            .arg(&path)
            .status()?;
        println!("재생 종료: {:?}", status.code());
    }
    Ok(())
}
