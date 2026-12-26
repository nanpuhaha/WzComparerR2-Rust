//! `wz sound` — Sound_DX8 정보/추출/재생.

use std::path::Path;

use serde::Deserialize;
use wz_app::ops::SoundFormat;

/// `sound.export` 출력에서 소리 파일을 뺀 것.
#[derive(Deserialize)]
struct SoundInfo {
    codec: String,
    extension: String,
    data_len: u32,
    duration_ms: i32,
    #[serde(default)]
    format: Option<SoundFormat>,
}

pub fn cmd_sound(
    wz_path: &Path,
    sound_path: &str,
    out: Option<&Path>,
    play: bool,
    mode: super::daemon::DaemonMode,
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
    let path = format!("{img_name}/{sub}");
    // 경로 해석과 추출은 `sound.export` 와 같은 `wz-app` 함수가 한다.
    let relayed = super::relay::relay(
        mode,
        "sound.export",
        &[("root", wz_path)],
        serde_json::json!({ "path": path }),
        |mut output| {
            let bytes = super::relay::take_artifact(&mut output, "sound")?;
            Ok((super::relay::typed::<SoundInfo>(output)?, bytes))
        },
    )?;
    let (info, bytes) = match relayed {
        Some(done) => done,
        None => {
            let file = wz_app::ops::export_sound(
                &wz_app::Engine::default(),
                wz_path,
                &path,
                &super::ops::local_context(),
            )?;
            let info = SoundInfo {
                codec: file.codec_name().to_owned(),
                extension: file.extension.to_owned(),
                data_len: file.data_len,
                duration_ms: file.duration_ms,
                format: file.format.as_ref().map(SoundFormat::from),
            };
            (info, file.bytes)
        }
    };
    println!(
        "sound: {} codec={} ext={} data_len={} duration_ms={} format={:?}",
        sound_path,
        codec_label(&info.codec),
        info.extension,
        info.data_len,
        info.duration_ms,
        info.format.as_ref().map(wave_format)
    );

    let target = match out {
        Some(path) => {
            let path = if path.extension().is_none() {
                path.with_extension(&info.extension)
            } else {
                path.to_path_buf()
            };
            std::fs::write(&path, &bytes)?;
            println!("저장: {} ({} bytes)", path.display(), bytes.len());
            Some(path)
        }
        None if play => {
            let path = std::env::temp_dir().join(format!(
                "wz-sound-{}.{}",
                std::process::id(),
                info.extension
            ));
            std::fs::write(&path, &bytes)?;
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

/// 연산의 코덱 이름을 이 명령이 써 온 표기로.
fn codec_label(codec: &str) -> &str {
    match codec {
        "pcm" => "Pcm",
        "mp3" => "Mp3",
        "binary" => "Binary",
        "ogg" => "Ogg",
        other => other,
    }
}

/// 이 명령이 써 온 `WaveFormat { … }` 표기로 찍기 위한 값.
fn wave_format(f: &SoundFormat) -> wz_core::WaveFormat {
    wz_core::WaveFormat {
        format_tag: f.format_tag,
        channels: f.channels,
        samples_per_sec: f.samples_per_sec,
        avg_bytes_per_sec: f.avg_bytes_per_sec,
        block_align: f.block_align,
        bits_per_sample: f.bits_per_sample,
        cb_size: f.cb_size,
    }
}
