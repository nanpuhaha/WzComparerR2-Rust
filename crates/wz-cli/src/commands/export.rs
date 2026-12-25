//! Export commands: `export-png`, `export-anim`, `export-xml`, and `skill-tooltip-export`.

use std::path::Path;

use super::daemon::DaemonMode;
use super::relay::{fall_back, relay, typed, with_artifact, RelayError};
use serde_json::{json, Value};
use wz_avatar::{render_skill_tooltip, Skill};
use wz_core::WzArchive;
use wz_db::linker::StringLinker;
use wz_db::skill_summary::{parse_skill_summary_with_resolver, SkillSummaryOptions};
use wz_db::skill_tooltip::SkillTooltip;
use wz_db::Arena;
use wz_image::{decode_png_ref_to_rgba, encode_apng_rgba8, encode_gif_rgba8, encode_png_rgba8};

fn split_img_and_subpath(full: &str) -> (&str, Option<&str>) {
    if let Some(pos) = full.find(".img/") {
        let split_at = pos + 4;
        (&full[..split_at], Some(&full[split_at + 1..]))
    } else {
        (full, None)
    }
}

pub fn cmd_export_png(
    wz: &Path,
    target_path: &str,
    sub_node: Option<&str>,
    out_path: &Path,
    mode: DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    // 경로 해석과 디코딩은 `canvas.export_png` 가 한다. `--daemon`(기본 auto)에 따라 데몬에 맡기고,
    // 데몬을 쓰지 않으면 같은 `wz-app` 함수를 프로세스 안에서 부른다(#234). `--node` 는 경로 뒤에 붙인다
    // (`a.img` + `b/c` → `a.img/b/c`).
    let with_node = |target: &str| match sub_node {
        Some(sub) => format!("{}/{sub}", target.trim_end_matches('/')),
        None => target.to_owned(),
    };
    let engine = wz_app::Engine::default();
    let cx = super::ops::local_context();
    let (output, bytes) = retry_with_img_suffix(target_path, |target| {
        let path = with_node(target);
        let relayed = relay(
            mode,
            "canvas.export_png",
            &[("root", wz)],
            json!({ "path": path }),
            with_artifact("png"),
        )?;
        if let Some(done) = relayed {
            return Ok(done);
        }
        let image = wz_app::ops::export_png(&engine, wz, &path, &cx)?;
        Ok((
            json!({ "width": image.width, "height": image.height }),
            image.bytes,
        ))
    })?;
    write_out(out_path, &bytes)?;
    println!(
        "PNG 저장 완료: {} ({}x{}, {} 바이트)",
        out_path.display(),
        output["width"],
        output["height"],
        bytes.len()
    );
    Ok(())
}

/// 예전 `find_entry_offset` 처럼 `.img` 를 빼고 쓴 이미지 이름(`canvas` → `canvas.img`)도 받는다.
/// 붙여도 없으면 처음 오류를 돌려준다.
fn retry_with_img_suffix<T>(
    target: &str,
    run: impl Fn(&str) -> Result<T, RelayError>,
) -> Result<T, RelayError> {
    match run(target) {
        Err(RelayError::App(err))
            if err.code == wz_app::ErrorCode::NotFound && !target.contains(".img") =>
        {
            run(&with_img_suffix(target)).map_err(|again| match again {
                RelayError::App(_) => RelayError::App(err),
                required => required,
            })
        }
        other => other,
    }
}

/// 산출물 파일을 쓴다. 폴더가 없으면 만든다.
fn write_out(out_path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(out_path, bytes)
}

/// `wz item-tooltip-image`: `item.tooltip_image` 과 같은 함수로 그려 PNG 로 저장한다.
pub fn cmd_item_tooltip_image(
    data_root: &Path,
    path: &str,
    strings: &str,
    out_path: &Path,
    json: bool,
    mode: DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    let relayed = relay(
        mode,
        "item.tooltip_image",
        &[("root", data_root)],
        json!({ "path": path, "strings": strings }),
        with_artifact("png"),
    )?;
    let (mut output, bytes) = match relayed {
        Some(done) => done,
        None => {
            let engine = wz_app::Engine::default();
            let cx = super::ops::local_context();
            let rendered = wz_app::ops::item_tooltip_image(&engine, data_root, path, strings, &cx)?;
            let output = json!({
                "path": rendered.path,
                "id": rendered.id,
                "width": rendered.image.width,
                "height": rendered.image.height,
                "text": rendered.text,
            });
            (output, rendered.image.bytes)
        }
    };
    write_out(out_path, &bytes)?;
    if json {
        output["out"] = out_path.display().to_string().into();
        println!("{}", serde_json::to_string_pretty(&output)?);
    } else {
        println!(
            "PNG 저장 완료: {} ({}x{}, {} 바이트)",
            out_path.display(),
            output["width"],
            output["height"],
            bytes.len()
        );
    }
    Ok(())
}

/// `wz tooltip-images` 가 경로로 만드는 파일 이름(`Mob/8800000.img` → `Mob_8800000.img.png`).
fn tooltip_file_name(path: &str) -> String {
    let stem: String = path
        .trim_matches('/')
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c => c,
        })
        .collect();
    format!("{stem}.png")
}

/// `tooltip.image` 출력을 프로세스 안 실행([`wz_app::ops::tooltip_images`])과 같은 모양으로 읽는다.
fn read_tooltip_items(
    mut output: Value,
) -> Result<Vec<wz_app::ops::TooltipResult>, wz_app::AppError> {
    let items: Vec<Value> = typed(output["items"].take())?;
    items
        .into_iter()
        .map(|mut item| {
            let path: String = typed(item["path"].take())?;
            if let Some(error) = item.get_mut("error") {
                let err = wz_app::AppError::new(
                    typed(error["code"].take())?,
                    typed::<String>(error["message"].take())?,
                );
                return Ok((path, Err(err)));
            }
            let bytes = super::relay::take_artifact(&mut item, "png")?;
            let rendered = wz_app::ops::RenderedTooltip {
                title: typed(item["title"].take())?,
                // 줄이 없으면 연산 출력에서 빠진다.
                lines: typed::<Option<_>>(item["lines"].take())?.unwrap_or_default(),
                image: wz_app::ops::PngImage {
                    width: typed(item["width"].take())?,
                    height: typed(item["height"].take())?,
                    bytes,
                },
            };
            Ok((path, Ok(rendered)))
        })
        .collect()
}

/// `wz tooltip-images`: `tooltip.image` 과 같은 함수로 그려 `--out` 폴더에 PNG 로 저장한다.
/// 경로 하나가 실패해도 나머지는 저장하고, 실패가 있으면 끝에 오류로 알린다.
pub fn cmd_tooltip_images(
    kind: &str,
    data_root: &Path,
    paths: Vec<String>,
    strings: &str,
    out_dir: &Path,
    json: bool,
    mode: DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    let relayed = relay(
        mode,
        "tooltip.image",
        &[("root", data_root)],
        json!({ "kind": kind, "paths": paths, "strings": strings }),
        read_tooltip_items,
    )?;
    let results = match relayed {
        Some(items) => items,
        None => {
            let input = wz_app::ops::TooltipImageInput {
                root: data_root.to_string_lossy().into_owned(),
                kind: serde_json::from_value(json!(kind))?,
                paths,
                strings: strings.to_owned(),
            };
            let engine = wz_app::Engine::default();
            let cx = super::ops::local_context();
            wz_app::ops::tooltip_images(&engine, &input, &cx)?
        }
    };
    std::fs::create_dir_all(out_dir)?;
    let mut report = Vec::with_capacity(results.len());
    let mut failed = 0usize;
    for (path, result) in results {
        match result {
            Ok(rendered) => {
                let file = out_dir.join(tooltip_file_name(&path));
                std::fs::write(&file, &rendered.image.bytes)?;
                if !json {
                    println!(
                        "PNG 저장 완료: {} ({}x{})",
                        file.display(),
                        rendered.image.width,
                        rendered.image.height
                    );
                }
                report.push(serde_json::json!({
                    "path": path,
                    "out": file.display().to_string(),
                    "title": rendered.title,
                    "lines": rendered.lines,
                    "width": rendered.image.width,
                    "height": rendered.image.height,
                }));
            }
            Err(err) => {
                failed += 1;
                if !json {
                    eprintln!("실패: {path}: {}", err.message);
                }
                report.push(serde_json::json!({
                    "path": path,
                    "error": { "code": err.code, "message": err.message },
                }));
            }
        }
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    }
    if failed > 0 {
        return Err(format!("{failed}개 경로를 그리지 못했다").into());
    }
    Ok(())
}

/// `wz avatar-render`: `avatar.render` 과 같은 함수로 합성해 PNG 로 저장한다.
#[allow(clippy::too_many_arguments)]
pub fn cmd_avatar_render(
    data_root: &Path,
    skin: i32,
    items: &[String],
    action: Option<String>,
    frame: Option<usize>,
    out_path: &Path,
    json: bool,
    mode: DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    let items = items
        .iter()
        .map(|text| {
            let (id, slot) = match text.split_once(':') {
                Some((id, slot)) => (id, Some(slot.trim().to_owned())),
                None => (text.as_str(), None),
            };
            let id = id
                .trim()
                .parse()
                .map_err(|_| format!("--item 은 `ID` 또는 `ID:슬롯` 이다: {text}"))?;
            Ok(wz_app::ops::AvatarItem { id, slot })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let relayed = relay(
        mode,
        "avatar.render",
        &[("root", data_root)],
        json!({
            "skin": skin,
            "items": items.iter().map(|i| json!({ "id": i.id, "slot": i.slot })).collect::<Vec<_>>(),
            "action": action,
            "frame": frame,
        }),
        with_artifact("png"),
    )?;
    let (output, bytes) = match relayed {
        Some(done) => done,
        None => {
            let input = wz_app::ops::AvatarRenderInput {
                root: data_root.display().to_string(),
                skin,
                items,
                action,
                frame,
            };
            let rendered = wz_app::ops::render_avatar(&input, &super::ops::local_context())?;
            let output = json!({
                "width": rendered.image.width,
                "height": rendered.image.height,
                "origin_x": rendered.origin.0,
                "origin_y": rendered.origin.1,
                "parts": rendered.parts,
            });
            (output, rendered.image.bytes)
        }
    };
    write_out(out_path, &bytes)?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "width": output["width"],
                "height": output["height"],
                "origin": [output["origin_x"], output["origin_y"]],
                "out": out_path.display().to_string(),
                "parts": output["parts"],
            }))?
        );
    } else {
        println!(
            "PNG 저장 완료: {} ({}x{}, 파트 {}개)",
            out_path.display(),
            output["width"],
            output["height"],
            count(&output["parts"])
        );
    }
    Ok(())
}

/// JSON 배열의 길이.
fn count(value: &Value) -> usize {
    value.as_array().map_or(0, Vec::len)
}

/// 데몬 빌드에 Spine 런타임이 없을 때의 까닭.
const NO_DAEMON_SPINE: &str = "데몬 빌드에 Spine 런타임이 없다";

/// 데몬과 이 프로그램은 `spine` 기능만 다를 수 있다(연산 목록 지문은 같다). 이쪽에 런타임이 있으면
/// `auto` 는 데몬이 못 하는 그리기를 프로세스 안에서 한다. `require` 는 데몬의 답을 그대로 쓴다.
fn prefer_local_spine(mode: DaemonMode) -> bool {
    cfg!(feature = "spine") && mode == DaemonMode::Auto
}

/// 그리는 연산(`spine.render`, Spine 층이 있는 `anim.overlay`)의 데몬 답이 "런타임 없음"이면
/// [`prefer_local_spine`] 에 따라 프로세스 안에서 돌게 한다.
fn local_if_daemon_lacks_spine<T>(
    mode: DaemonMode,
    relayed: Result<Option<T>, RelayError>,
) -> Result<Option<T>, RelayError> {
    match relayed {
        Err(RelayError::App(err))
            if err.code == wz_app::ErrorCode::UnsupportedFormat && prefer_local_spine(mode) =>
        {
            fall_back(mode, err.message)
        }
        other => other,
    }
}

/// `wz spine-info`: `spine.info` 와 같은 함수(#111).
pub fn cmd_spine_info(
    data_root: &Path,
    path: &str,
    json: bool,
    mode: DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    let relayed = relay(
        mode,
        "spine.info",
        &[("root", data_root)],
        json!({ "path": path }),
        typed::<wz_app::ops::SpineInfoOutput>,
    )?;
    let relayed = match relayed {
        Some(info) if !info.runtime && prefer_local_spine(mode) => {
            fall_back(mode, NO_DAEMON_SPINE.into())?
        }
        other => other,
    };
    let info = match relayed {
        Some(info) => info,
        None => wz_app::ops::spine_info(
            &wz_app::Engine::default(),
            data_root,
            path,
            &super::ops::local_context(),
        )?,
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&info)?);
        return Ok(());
    }
    println!(
        "Spine {} ({}): 아틀라스 {}, 스켈레톤 {}",
        info.version, info.format, info.atlas, info.skeleton
    );
    for page in &info.pages {
        println!(
            "  페이지 {}{}",
            page.name,
            if page.found {
                ""
            } else {
                " (캔버스 없음)"
            }
        );
    }
    for anim in &info.animations {
        println!("  애니메이션 {} ({:.3}초)", anim.name, anim.duration);
    }
    if !info.runtime {
        println!("  이 빌드에는 Spine 런타임이 없어 그리지 못한다(`spine` 기능, docs/spine.md)");
    } else if !info.renderable {
        println!("  이 버전은 아직 그리지 못한다(4.x 만)");
    }
    if let Some(err) = &info.load_error {
        println!("  런타임이 읽지 못했다: {err}");
    }
    Ok(())
}

/// `wz chat-balloon-ring`: `chat_balloon.ring` 과 같은 합치기. `apng`·`gif` 는 파일 하나,
/// `frames` 는 폴더에 `frame_000.png`… 와 `frames.json`(크기·기준점·delay). 연산은 애니메이션 하나만
/// 돌려주므로 `frames` 는 늘 프로세스 안에서 만든다.
pub fn cmd_chat_balloon_ring(
    data_root: &Path,
    path: &str,
    format: &str,
    out: &Path,
    mode: DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    let local_frames = || {
        wz_app::ops::chat_balloon_ring(
            &wz_app::Engine::default(),
            data_root,
            path,
            &super::ops::local_context(),
        )
    };
    match format {
        "apng" | "gif" => {
            let relayed = relay(
                mode,
                "chat_balloon.ring",
                &[("root", data_root)],
                json!({ "path": path, "format": format }),
                with_artifact("animation"),
            )?;
            let (output, bytes) = match relayed {
                Some(done) => done,
                None => {
                    let frames = local_frames()?;
                    let (width, height, bytes) =
                        wz_app::ops::encode_frames(&frames, format == "gif")?;
                    let output =
                        json!({ "frames": frames.len(), "width": width, "height": height });
                    (output, bytes)
                }
            };
            write_out(out, &bytes)?;
            println!(
                "말풍선 반지 {}프레임 저장: {} ({}x{})",
                output["frames"],
                out.display(),
                output["width"],
                output["height"]
            );
        }
        "frames" => {
            let frames = local_frames()?;
            std::fs::create_dir_all(out)?;
            let (width, height, composed) = wz_image::compose_anim_frames(&frames);
            let mut files = Vec::new();
            for (i, rgba) in composed.iter().enumerate() {
                let name = format!("frame_{i:03}.png");
                std::fs::write(
                    out.join(&name),
                    wz_image::encode_png_rgba8(width, height, rgba),
                )?;
                files.push(name);
            }
            let summary = serde_json::json!({
                "width": width,
                "height": height,
                "delays_ms": frames.iter().map(|f| f.delay_ms).collect::<Vec<_>>(),
                "frames": files,
            });
            std::fs::write(
                out.join("frames.json"),
                serde_json::to_string_pretty(&summary)?,
            )?;
            println!(
                "말풍선 반지 {}프레임 저장: {} ({width}x{height})",
                files.len(),
                out.display()
            );
        }
        other => return Err(format!("알 수 없는 형식이다: {other} (apng|gif|frames)").into()),
    }
    Ok(())
}

/// `wz overlay`: `anim.overlay` 와 같은 함수로 층을 겹친다. `apng`·`gif` 는 파일 하나,
/// `frames` 는 폴더에 `frame_000.png`… 와 `frames.json`(크기·왼쪽 위·delay·층). 연산은 애니메이션
/// 하나만 돌려주므로 `frames` 는 늘 프로세스 안에서 만든다.
pub fn cmd_overlay(
    data_root: &Path,
    spec_path: &Path,
    format: &str,
    out: &Path,
    mode: DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    if !matches!(format, "apng" | "gif" | "frames") {
        return Err(format!("알 수 없는 형식이다: {format} (apng|gif|frames)").into());
    }
    let text = std::fs::read_to_string(spec_path)
        .map_err(|e| format!("장면 파일을 읽지 못했다: {}: {e}", spec_path.display()))?;
    let spec: wz_app::ops::OverlaySpec = serde_json::from_str(&text)
        .map_err(|e| format!("장면 파일이 올바르지 않다: {}: {e}", spec_path.display()))?;
    if format != "frames" && mode != DaemonMode::Off {
        // 장면은 `anim.overlay` 입력에서 `root`·`format` 만 뺀 모양이다. 장면 파일은 필드 순서 배열일
        // 수도 있어, 원문이 아니라 읽은 장면으로 요청 객체를 만든다.
        let mut input = serde_json::to_value(&spec)?;
        input["format"] = format.into();
        let relayed = relay(
            mode,
            "anim.overlay",
            &[("root", data_root)],
            input,
            with_artifact("animation"),
        );
        if let Some((output, bytes)) = local_if_daemon_lacks_spine(mode, relayed)? {
            write_out(out, &bytes)?;
            println!(
                "오버레이 층 {}개, {}프레임 저장: {} ({}x{})",
                count(&output["layers"]),
                output["frames"],
                out.display(),
                output["width"],
                output["height"]
            );
            return Ok(());
        }
    }
    let max_delay = match format {
        "apng" => Some(wz_app::ops::OVERLAY_APNG_MAX_DELAY_MS),
        "gif" => Some(wz_app::ops::OVERLAY_GIF_MAX_DELAY_MS),
        _ => None,
    };
    let result = wz_app::ops::render_overlay(
        &wz_app::Engine::default(),
        data_root,
        &spec,
        max_delay,
        &super::ops::local_context(),
    )?;
    let render = &result.render;
    if format == "frames" {
        std::fs::create_dir_all(out)?;
        let mut files = Vec::new();
        for (i, frame) in render.frames.iter().enumerate() {
            let name = format!("frame_{i:03}.png");
            std::fs::write(
                out.join(&name),
                wz_image::encode_png_rgba8(render.width, render.height, &frame.rgba),
            )?;
            files.push(name);
        }
        let summary = serde_json::json!({
            "width": render.width,
            "height": render.height,
            "left": render.viewport.x,
            "top": render.viewport.y,
            "delays_ms": render.frames.iter().map(|f| f.delay_ms).collect::<Vec<_>>(),
            "frames": files,
            "layers": result.layers,
        });
        std::fs::write(
            out.join("frames.json"),
            serde_json::to_string_pretty(&summary)?,
        )?;
    } else {
        write_out(out, &wz_app::ops::encode_overlay(render, format == "gif")?)?;
    }
    println!(
        "오버레이 층 {}개, {}프레임 저장: {} ({}x{})",
        result.layers.len(),
        render.frames.len(),
        out.display(),
        render.width,
        render.height
    );
    Ok(())
}

/// `wz spine-render`: `spine.render` 와 같은 함수로 프레임 PNG 와 `frames.json` 을 쓴다(#111).
pub fn cmd_spine_render(
    data_root: &Path,
    input: wz_app::ops::SpineRenderInput,
    out_dir: &Path,
    json: bool,
    mode: DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    let relayed = relay(
        mode,
        "spine.render",
        &[("root", data_root)],
        json!({
            "path": input.path,
            "animation": input.animation,
            "skin": input.skin,
            "fps": input.fps,
            "max_frames": input.max_frames,
        }),
        |mut output| {
            let frames: Vec<Value> = typed(output["frames"].take())?;
            let pngs = frames
                .iter()
                .map(wz_app::read_artifact)
                .collect::<Result<Vec<_>, _>>()?;
            Ok((output, pngs))
        },
    );
    let relayed = local_if_daemon_lacks_spine(mode, relayed)?;
    let (mut summary, pngs) = match relayed {
        Some(done) => done,
        None => {
            let rendered = wz_app::ops::render_spine(
                &wz_app::Engine::default(),
                data_root,
                &input,
                &super::ops::local_context(),
            )?;
            let summary = json!({
                "version": rendered.version,
                "animation": rendered.animation,
                "duration": rendered.duration,
                "width": rendered.width,
                "height": rendered.height,
                "origin": rendered.origin,
                "delay_ms": rendered.delay_ms,
                "missing_pages": rendered.missing_pages,
            });
            (summary, rendered.pngs())
        }
    };
    std::fs::create_dir_all(out_dir)?;
    let mut files = Vec::new();
    for (i, png) in pngs.iter().enumerate() {
        let name = format!("frame_{i:03}.png");
        std::fs::write(out_dir.join(&name), png)?;
        files.push(name);
    }
    summary["frames"] = json!(files);
    std::fs::write(
        out_dir.join("frames.json"),
        serde_json::to_string_pretty(&summary)?,
    )?;
    if json {
        println!("{}", serde_json::to_string_pretty(&summary)?);
    } else {
        println!(
            "프레임 {}장 저장: {} ({}x{}, {}ms, 기준점 {},{})",
            files.len(),
            out_dir.display(),
            summary["width"],
            summary["height"],
            summary["delay_ms"],
            summary["origin"][0],
            summary["origin"][1]
        );
        let missing: Vec<String> = typed(summary["missing_pages"].take())?;
        if !missing.is_empty() {
            println!("  텍스처를 못 찾은 페이지: {}", missing.join(", "));
        }
    }
    Ok(())
}

/// `wz map-minimap`: `map.minimap` 과 같은 함수로 미니맵 창을 PNG 로 저장한다(#114).
pub fn cmd_map_minimap(
    data_root: &Path,
    path: &str,
    mirror: bool,
    center: Option<&str>,
    out_path: &Path,
    json: bool,
    mode: DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    let center = match center {
        Some(text) => {
            let parts: Vec<i32> = text
                .split(',')
                .map(|p| p.trim().parse::<i32>())
                .collect::<Result<_, _>>()
                .map_err(|_| format!("--center 는 `x,y` 정수다: {text}"))?;
            let [x, y] = parts[..] else {
                return Err(format!("--center 는 `x,y` 두 값이다: {text}").into());
            };
            Some([x, y])
        }
        None => None,
    };
    let relayed = relay(
        mode,
        "map.minimap",
        &[("root", data_root)],
        json!({ "path": path, "mirror": mirror, "center": center }),
        with_artifact("png"),
    )?;
    let (mut output, bytes) = match relayed {
        Some(done) => done,
        None => {
            let input = wz_app::ops::MinimapRenderInput {
                root: data_root.display().to_string(),
                path: path.to_owned(),
                mirror,
                center,
            };
            let rendered = wz_app::ops::render_minimap(
                &wz_app::Engine::default(),
                &input,
                &super::ops::local_context(),
            )?;
            let output = json!({
                "width": rendered.image.width,
                "height": rendered.image.height,
                "area": rendered.area,
                "canvas": rendered.canvas,
                "icons": rendered.icons,
                "missing_icons": rendered.missing_icons,
                "street_name": rendered.street_name,
                "map_name": rendered.map_name,
                "names_drawn": rendered.names_drawn,
                "mark": rendered.mark,
            });
            (output, rendered.image.bytes)
        }
    };
    write_out(out_path, &bytes)?;
    if json {
        output["out"] = out_path.display().to_string().into();
        println!("{}", serde_json::to_string_pretty(&output)?);
    } else {
        println!(
            "PNG 저장 완료: {} ({}x{}, 아이콘 {}, 못 찾은 아이콘 {}, 제목 {})",
            out_path.display(),
            output["width"],
            output["height"],
            output["icons"],
            output["missing_icons"],
            if output["names_drawn"] == true {
                "그림"
            } else {
                "없음(게임 폰트·문자열 없음)"
            }
        );
    }
    Ok(())
}

/// `wz map-render`: `map.render` 과 같은 함수로 맵 장면을 그려 PNG 로 저장한다.
pub fn cmd_map_render(
    data_root: &Path,
    path: &str,
    rect: Option<&str>,
    out_path: &Path,
    json: bool,
    mode: DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    let rect = match rect {
        Some(text) => {
            let parts: Vec<i32> = text
                .split(',')
                .map(|p| p.trim().parse::<i32>())
                .collect::<Result<_, _>>()
                .map_err(|_| format!("--rect 는 `left,top,right,bottom` 정수다: {text}"))?;
            let [left, top, right, bottom] = parts[..] else {
                return Err(format!("--rect 는 `left,top,right,bottom` 네 값이다: {text}").into());
            };
            Some(wz_app::ops::MapRect {
                left,
                top,
                right,
                bottom,
            })
        }
        None => None,
    };
    let relayed = relay(
        mode,
        "map.render",
        &[("root", data_root)],
        json!({ "path": path, "rect": rect }),
        with_artifact("png"),
    )?;
    let (mut output, bytes) = match relayed {
        Some(done) => done,
        None => {
            let input = wz_app::ops::MapRenderInput {
                root: data_root.display().to_string(),
                path: path.to_owned(),
                rect,
            };
            let rendered = wz_app::ops::render_map(
                &wz_app::Engine::default(),
                &input,
                &super::ops::local_context(),
            )?;
            let output = json!({
                "width": rendered.image.width,
                "height": rendered.image.height,
                "rect": rendered.rect,
                "counts": rendered.counts,
            });
            (output, rendered.image.bytes)
        }
    };
    write_out(out_path, &bytes)?;
    if json {
        output["out"] = out_path.display().to_string().into();
        println!("{}", serde_json::to_string_pretty(&output)?);
    } else {
        let c = &output["counts"];
        println!(
            "PNG 저장 완료: {} ({}x{}, 배경 {} · 오브젝트 {} · 타일 {}, 못 찾음 {})",
            out_path.display(),
            output["width"],
            output["height"],
            c["backs"],
            c["objects"],
            c["tiles"],
            c["missing"]
        );
    }
    Ok(())
}

/// `wz export-anim` 의 옵션(원본 `FrmGifClipOptions`·`FrmCaptureAniOptions`·`ImageHandlerConfig`).
#[derive(Debug, Clone)]
pub struct AnimExportOptions {
    pub format: String,
    pub start_ms: Option<u32>,
    pub stop_ms: Option<u32>,
    pub clip: Option<String>,
    pub size: Option<String>,
    pub background: String,
    pub capture_ms: Option<u32>,
    pub ffmpeg: String,
    pub ffmpeg_args: Option<String>,
    pub min_delay: u32,
}

/// `왼쪽,위,오른쪽,아래`.
fn parse_clip_rect(text: &str) -> Result<wz_image::AnimRect, String> {
    let parts: Vec<i32> = text
        .split(',')
        .map(|p| p.trim().parse::<i32>())
        .collect::<Result<_, _>>()
        .map_err(|_| format!("--clip 은 `왼쪽,위,오른쪽,아래` 정수 넷이다: {text}"))?;
    let [left, top, right, bottom] = parts[..] else {
        return Err(format!(
            "--clip 은 `왼쪽,위,오른쪽,아래` 정수 넷이다: {text}"
        ));
    };
    Ok(wz_image::AnimRect {
        left,
        top,
        right,
        bottom,
    })
}

/// `너비x높이`.
fn parse_size(text: &str) -> Result<(u32, u32), String> {
    let bad = || format!("--size 는 `너비x높이` 다: {text}");
    let (w, h) = text.split_once(['x', 'X', '*']).ok_or_else(bad)?;
    Ok((
        w.trim().parse().map_err(|_| bad())?,
        h.trim().parse().map_err(|_| bad())?,
    ))
}

/// `#RRGGBB`.
fn parse_hex_color(text: &str) -> Result<[u8; 3], String> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return Err(format!("색은 `#RRGGBB` 다: {text}"));
    }
    let v = u32::from_str_radix(hex, 16).map_err(|_| format!("색은 `#RRGGBB` 다: {text}"))?;
    Ok([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// transparent | #RRGGBB | mosaic[:#c0,#c1,size].
fn parse_background(text: &str) -> Result<wz_image::AnimBackground, String> {
    let lower = text.trim().to_ascii_lowercase();
    if lower == "transparent" {
        return Ok(wz_image::AnimBackground::Transparent);
    }
    if let Some(rest) = lower.strip_prefix("mosaic") {
        // 원본 `MosaicInfo` 의 기본(빈 색·0)일 때 GUI 가 쓰는 밝은 회색·흰색 8칸과 비슷하게.
        let (mut c0, mut c1, mut block) = ([204, 204, 204], [255, 255, 255], 8u32);
        if let Some(args) = rest.strip_prefix(':') {
            let parts: Vec<&str> = args.split(',').collect();
            let [a, b, n] = parts[..] else {
                return Err(format!(
                    "--background mosaic:#RRGGBB,#RRGGBB,칸크기 이다: {text}"
                ));
            };
            c0 = parse_hex_color(a)?;
            c1 = parse_hex_color(b)?;
            block = n
                .trim()
                .parse()
                .map_err(|_| format!("모자이크 칸 크기는 정수다: {n}"))?;
        } else if !rest.is_empty() {
            return Err(format!("알 수 없는 배경: {text}"));
        }
        return Ok(wz_image::AnimBackground::Mosaic {
            color0: [c0[0], c0[1], c0[2], 255],
            color1: [c1[0], c1[1], c1[2], 255],
            block: block.max(1),
        });
    }
    Ok(wz_image::AnimBackground::Color(parse_hex_color(text)?))
}

pub fn cmd_export_anim(
    wz: &Path,
    target_path: &str,
    sub_node: Option<&str>,
    options: &AnimExportOptions,
    out_path: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    // 경로 해석·링크(`_outlink` 등) 해석·디코딩은 `wz-app` 이 한다(`export-png` 와 같다).
    // `--node` 는 경로 안의 하위 경로를 바꾼다(`a.img/b` + `c` → `a.img/c`).
    let with_node = |target: &str| match sub_node {
        Some(sub) => format!(
            "{}/{sub}",
            split_img_and_subpath(target).0.trim_end_matches('/')
        ),
        None => target.to_owned(),
    };
    let engine = wz_app::Engine::default();
    let cx = super::ops::local_context();
    let raw_frames = match wz_app::ops::anim_frames(&engine, wz, &with_node(target_path), &cx) {
        // `export-png` 처럼 `.img` 를 빼고 쓴 이미지 이름도 받는다.
        Err(err) if err.code == wz_app::ErrorCode::NotFound && !target_path.contains(".img") => {
            let target = with_img_suffix(target_path);
            wz_app::ops::anim_frames(&engine, wz, &with_node(&target), &cx).map_err(|_| err)?
        }
        other => other?,
    };
    if raw_frames.is_empty() {
        return Err("애니메이션 프레임을 찾지 못했습니다.".into());
    }

    let clip = wz_image::AnimClip {
        start_ms: options.start_ms,
        stop_ms: options.stop_ms,
        rect: options.clip.as_deref().map(parse_clip_rect).transpose()?,
        output: options.size.as_deref().map(parse_size).transpose()?,
        background: parse_background(&options.background)?,
    };
    let write = |bytes: &[u8]| -> Result<(), Box<dyn std::error::Error>> {
        if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(out_path, bytes)?;
        Ok(())
    };

    // 한 시점 캡처: 그 시각에 보이는 프레임만 같은 사각형·배경·크기로 그린다.
    if let Some(at) = options.capture_ms {
        let idx = wz_image::frame_at(&raw_frames, u64::from(at)).ok_or("프레임이 없다")?;
        let mut one = raw_frames[idx].clone();
        one.delay_ms = 1;
        let still = wz_image::clip_anim(
            &[one],
            &wz_image::AnimClip {
                start_ms: None,
                stop_ms: None,
                rect: Some(
                    clip.rect
                        .unwrap_or_else(|| wz_image::anim_bounds(&raw_frames)),
                ),
                ..clip
            },
        )?;
        let (rgba, _) = &still.frames[0];
        write(&encode_png_rgba8(still.width, still.height, rgba))?;
        println!(
            "캡처 저장 완료: {} ({}ms, 프레임 {idx}, {}x{})",
            out_path.display(),
            at,
            still.width,
            still.height
        );
        return Ok(());
    }

    // 잘라내기·크기·배경을 하나도 주지 않은 `frames` 는 예전처럼 각 프레임을 제 크기로 쓴다.
    // 합친 캔버스를 만들지 않으므로 원점이 멀리 떨어진 프레임도 상한에 걸리지 않는다.
    let untouched = clip.start_ms.is_none()
        && clip.stop_ms.is_none()
        && clip.rect.is_none()
        && clip.output.is_none()
        && matches!(clip.background, wz_image::AnimBackground::Transparent);
    if untouched && options.format.eq_ignore_ascii_case("frames") {
        std::fs::create_dir_all(out_path)?;
        for (idx, f) in raw_frames.iter().enumerate() {
            let p = out_path.join(format!("frame_{idx:04}.png"));
            std::fs::write(&p, encode_png_rgba8(f.width, f.height, &f.rgba))?;
        }
        println!(
            "프레임 {}개 저장 완료: {}",
            raw_frames.len(),
            out_path.display()
        );
        return Ok(());
    }

    let clipped = wz_image::clip_anim(&raw_frames, &clip)?;
    let (width, height) = (clipped.width, clipped.height);
    let fmt = options.format.to_ascii_lowercase();
    match fmt.as_str() {
        "frames" => {
            std::fs::create_dir_all(out_path)?;
            for (idx, (rgba, _)) in clipped.frames.iter().enumerate() {
                let p = out_path.join(format!("frame_{idx:04}.png"));
                std::fs::write(&p, encode_png_rgba8(width, height, rgba))?;
            }
            println!(
                "프레임 {}개 저장 완료: {}",
                clipped.frames.len(),
                out_path.display()
            );
            return Ok(());
        }
        "ffmpeg" => {
            // 원본 `FFmpegEncoder` 는 고정 프레임률(`IsFixedFrameRate`)이라 `MinDelay` 간격으로 다시 뽑는다.
            let step = options.min_delay.max(1);
            let frames = wz_image::resample_fixed(&clipped, step);
            if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)?;
            }
            super::ffmpeg::encode_with_ffmpeg(
                &options.ffmpeg,
                options
                    .ffmpeg_args
                    .as_deref()
                    .unwrap_or(super::ffmpeg::DEFAULT_FFMPEG_ARGS),
                width,
                height,
                step,
                &frames,
                out_path,
            )?;
            println!(
                "애니메이션 저장 완료 (ffmpeg): {} ({width}x{height}, {}프레임, {step}ms 간격)",
                out_path.display(),
                frames.len()
            );
            return Ok(());
        }
        _ => {}
    }
    let anim_frames = clipped.anim_frames();
    let bytes = match fmt.as_str() {
        "gif" => encode_gif_rgba8(width, height, &anim_frames, 0)?,
        "index-gif" => wz_image::encode_index_gif_rgba8(width, height, &anim_frames, 0)?,
        "apng" | "png" => encode_apng_rgba8(width, height, &anim_frames, 0)?,
        other => {
            return Err(format!(
                "지원하지 않는 애니메이션 포맷: {other} (gif|index-gif|apng|frames|ffmpeg)"
            )
            .into())
        }
    };
    write(&bytes)?;
    println!(
        "애니메이션 저장 완료 ({fmt}): {} ({width}x{height}, {}프레임, {} 바이트)",
        out_path.display(),
        anim_frames.len(),
        bytes.len()
    );
    Ok(())
}

pub fn cmd_export_xml(
    wz: &Path,
    target_path: &str,
    include_png: bool,
    out_path: &Path,
    mode: DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    // 경로 해석과 변환은 `node.export_xml` 과 같은 `wz-app` 함수가 한다. `.img` 를 빼고 쓴 이름은
    // `export-png` 처럼 받는다.
    let engine = wz_app::Engine::default();
    let cx = super::ops::local_context();
    let xml = retry_with_img_suffix(target_path, |target| {
        let relayed = relay(
            mode,
            "node.export_xml",
            &[("root", wz)],
            json!({ "path": target, "include_png": include_png }),
            with_artifact("xml"),
        )?;
        match relayed {
            Some((_, bytes)) => Ok(bytes),
            None => {
                Ok(wz_app::ops::export_xml(&engine, wz, target, include_png, &cx)?.into_bytes())
            }
        }
    })?;
    write_out(out_path, &xml)?;
    println!(
        "XML 저장 완료: {} ({} 바이트)",
        out_path.display(),
        xml.len()
    );
    Ok(())
}

/// 예전 `find_entry_offset` 처럼 `.img` 를 빼고 쓴 이미지 경로를 받는다. 경로 전체가 이미지이므로
/// 마지막 조각에 붙인다(`canvas` → `canvas.img`, `Map0/000010000` → `Map0/000010000.img`).
pub(crate) fn with_img_suffix(path: &str) -> String {
    format!("{}.img", path.trim_end_matches('/'))
}

pub fn cmd_skill_tooltip_export(
    skill_wz: &Path,
    string_wz: &Path,
    jobs: &[i32],
    sort_by_name: bool,
    out_dir: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let archive = WzArchive::open(skill_wz)?;
    let string_archive = WzArchive::open(string_wz)?;
    let (arena, str_root) = Arena::from_archive(&string_archive);
    let mut linker = StringLinker::new();
    linker.load_string_wz(&arena, str_root);

    let loaded = crate::commands::open_archive(skill_wz)?;
    let data_root = crate::commands::find_chara_data_root(skill_wz);

    let mut entries: Vec<(i32, String, u64)> = Vec::new();
    for (name, off) in loaded.entries_slice() {
        let base = name.rsplit('/').next().unwrap_or(name);
        let Some(stem) = base.strip_suffix(".img") else {
            continue;
        };
        let Ok(job_id) = stem.parse::<i32>() else {
            continue;
        };
        if !jobs.is_empty() && !jobs.contains(&job_id) {
            continue;
        }
        entries.push((job_id, name.clone(), *off));
    }

    if sort_by_name {
        entries.sort_by(|a, b| a.1.cmp(&b.1));
    } else {
        entries.sort_by_key(|a| a.0);
    }

    std::fs::create_dir_all(out_dir)?;
    let mut exported = Vec::new();
    let mut png_failures = 0usize;
    for (job_id, img_name, off) in &entries {
        let Ok(root) = archive.parse_image_at(*off) else {
            continue;
        };
        let Some(skill_dir) = wz_avatar::chara_node::child(&root, "skill") else {
            continue;
        };
        for snode in skill_dir.object_children() {
            let Ok(skill_id) = snode.name.parse::<i32>() else {
                continue;
            };
            let base = vec!["skill".to_string(), snode.name.to_string()];
            let Some(skill) = Skill::create_from_node(&root, &base, snode) else {
                continue;
            };
            let str_entry = linker.string_skill.get(&skill_id);
            let sname = str_entry
                .map(|e| e.name.clone())
                .unwrap_or_else(|| format!("Skill {skill_id}"));
            let sdesc = str_entry.and_then(|e| e.desc.clone());
            let tip = SkillTooltip::from_node(snode, skill_id, sname.clone(), sdesc);
            let title = if tip.name.is_empty() {
                format!("Skill {skill_id}")
            } else {
                tip.name.clone()
            };
            let mut lines = Vec::new();
            lines.push(format!(
                "ID: {skill_id} (Job {job_id}) / MaxLv: {}",
                skill.max_level()
            ));
            if let Some(desc) = &tip.desc {
                lines.push(desc.clone());
            }
            if let Some(e) = str_entry {
                let lv = skill.max_level().max(1);
                let props: std::collections::HashMap<String, String> =
                    skill.get_common(lv).into_iter().collect();
                for h in &e.skill_h {
                    let summary = parse_skill_summary_with_resolver(
                        h,
                        lv,
                        &props,
                        SkillSummaryOptions::default(),
                    );
                    if !summary.is_empty() {
                        lines.push(summary);
                    }
                }
            }

            let icon = skill
                .icon
                .png
                .as_ref()
                .and_then(|png| decode_png_ref_to_rgba(png, archive.source()).ok());
            let mut png_saved = false;
            let mut png_error = None;
            if let Some(dr) = data_root.as_deref() {
                if let Some((w, h, rgba)) = render_skill_tooltip(dr, &title, &lines, icon) {
                    let png_path = out_dir.join(format!("{skill_id}.png"));
                    match std::fs::write(&png_path, encode_png_rgba8(w, h, &rgba)) {
                        Ok(()) => png_saved = true,
                        Err(e) => {
                            eprintln!("PNG 저장 실패: {}: {e}", png_path.display());
                            png_error = Some(e.to_string());
                            png_failures += 1;
                        }
                    }
                }
            }
            exported.push(serde_json::json!({
                "job_id": job_id,
                "image": img_name,
                "skill_id": skill_id,
                "name": title,
                "max_level": skill.max_level(),
                "lines": lines,
                "png_saved": png_saved,
                "png_error": png_error,
            }));
        }
    }

    let index_path = out_dir.join("skills_index.json");
    std::fs::write(&index_path, serde_json::to_string_pretty(&exported)?)?;
    println!(
        "스킬 툴팁 내보내기 완료: {}개 스킬 -> {}",
        exported.len(),
        out_dir.display()
    );
    if png_failures > 0 {
        return Err(format!("툴팁 PNG {png_failures}개를 저장하지 못했습니다.").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{tooltip_file_name, with_img_suffix};

    #[test]
    fn tooltip_file_name_flattens_the_path() {
        assert_eq!(tooltip_file_name("Mob/8800000.img"), "Mob_8800000.img.png");
        assert_eq!(
            tooltip_file_name("/Skill/100.img/skill/1001003/"),
            "Skill_100.img_skill_1001003.png"
        );
        assert_eq!(tooltip_file_name(r"a\b:c"), "a_b_c.png");
    }

    /// 폴더 안 이미지도 마지막 조각에 `.img` 를 붙인다(예전 `find_entry_offset` 과 같다).
    #[test]
    fn img_suffix_goes_on_the_image_segment() {
        assert_eq!(with_img_suffix("canvas"), "canvas.img");
        assert_eq!(with_img_suffix("Map0/000010000"), "Map0/000010000.img");
        assert_eq!(with_img_suffix("Map0/000010000/"), "Map0/000010000.img");
    }
}
