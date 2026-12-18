//! Export commands: `export-png`, `export-anim`, `export-xml`, and `skill-tooltip-export`.

use std::path::Path;
use std::sync::Arc;

use wz_avatar::{render_skill_tooltip, Skill};
use wz_core::image::{ImageValue, Node};
use wz_core::WzArchive;
use wz_db::linker::StringLinker;
use wz_db::skill_summary::{parse_skill_summary_with_resolver, SkillSummaryOptions};
use wz_db::skill_tooltip::SkillTooltip;
use wz_db::Arena;
use wz_image::{
    decode_png_ref_to_rgba, encode_apng_rgba8, encode_gif_rgba8, encode_png_rgba8,
    export_node_to_xml, AnimFrame,
};

fn split_img_and_subpath(full: &str) -> (&str, Option<&str>) {
    if let Some(pos) = full.find(".img/") {
        let split_at = pos + 4;
        (&full[..split_at], Some(&full[split_at + 1..]))
    } else {
        (full, None)
    }
}

fn find_child_path<'a>(mut node: &'a Node, subpath: &str) -> Option<&'a Node> {
    for seg in subpath.split('/').filter(|s| !s.is_empty()) {
        node = node
            .object_children()
            .iter()
            .find(|c| c.name.as_ref() == seg)?;
    }
    Some(node)
}

fn load_target_node(
    wz: &Path,
    target_path: &str,
    sub_node: Option<&str>,
) -> Result<(WzArchive, Node, Option<String>), Box<dyn std::error::Error>> {
    let archive = WzArchive::open(wz)?;
    let (img_path, inline_sub) = split_img_and_subpath(target_path);
    let offset = archive
        .find_entry_offset(img_path)
        .ok_or_else(|| format!("이미지를 찾을 수 없습니다: {img_path}"))?;
    let root = archive.parse_image_at(offset)?;
    let effective_sub = sub_node
        .map(str::to_string)
        .or_else(|| inline_sub.map(str::to_string));
    Ok((archive, root, effective_sub))
}

fn node_delay_ms(node: &Node) -> u32 {
    node.object_children()
        .iter()
        .find(|c| c.name.as_ref() == "delay")
        .and_then(|d| match &d.value {
            Some(ImageValue::Int(v)) => Some((*v).max(10) as u32),
            Some(ImageValue::Short(v)) => Some((*v).max(10) as u32),
            _ => None,
        })
        .unwrap_or(100)
}

pub fn collect_anim_frames(
    node: &Node,
    source: &Arc<dyn wz_pool::ByteSource>,
) -> Vec<(u32, u32, Vec<u8>, u32)> {
    let mut numbered: Vec<(u32, &Node)> = node
        .object_children()
        .iter()
        .filter_map(|c| c.name.parse::<u32>().ok().map(|n| (n, c)))
        .collect();
    numbered.sort_by_key(|(n, _)| *n);

    let mut out = Vec::new();
    for (_, frame) in numbered {
        if let Some(png) = frame.first_canvas() {
            if let Ok((w, h, rgba)) = decode_png_ref_to_rgba(&png, source) {
                out.push((w, h, rgba, node_delay_ms(frame)));
            }
        }
    }
    if out.is_empty() {
        if let Some(png) = node.first_canvas() {
            if let Ok((w, h, rgba)) = decode_png_ref_to_rgba(&png, source) {
                out.push((w, h, rgba, node_delay_ms(node)));
            }
        }
    }
    out
}

pub fn cmd_export_png(
    wz: &Path,
    target_path: &str,
    sub_node: Option<&str>,
    out_path: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let (archive, root, effective_sub) = load_target_node(wz, target_path, sub_node)?;
    let target = match effective_sub.as_deref() {
        Some(sub) => find_child_path(&root, sub)
            .ok_or_else(|| format!("하위 노드를 찾을 수 없습니다: {sub}"))?,
        None => &root,
    };
    let png_ref = target
        .first_canvas()
        .ok_or_else(|| "대상 노드에 Canvas(PNG)가 없습니다.".to_string())?;
    let (w, h, rgba) = decode_png_ref_to_rgba(&png_ref, archive.source())
        .map_err(|e| format!("PNG 디코딩 실패: {e}"))?;
    let bytes = encode_png_rgba8(w, h, &rgba);
    if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(out_path, &bytes)?;
    println!(
        "PNG 저장 완료: {} ({w}x{h}, {} 바이트)",
        out_path.display(),
        bytes.len()
    );
    Ok(())
}

pub fn cmd_export_anim(
    wz: &Path,
    target_path: &str,
    sub_node: Option<&str>,
    format: &str,
    out_path: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let (archive, root, effective_sub) = load_target_node(wz, target_path, sub_node)?;
    let target = match effective_sub.as_deref() {
        Some(sub) => find_child_path(&root, sub)
            .ok_or_else(|| format!("하위 노드를 찾을 수 없습니다: {sub}"))?,
        None => &root,
    };
    let raw_frames = collect_anim_frames(target, archive.source());
    if raw_frames.is_empty() {
        return Err("애니메이션 프레임을 찾지 못했습니다.".into());
    }

    let fmt = format.to_ascii_lowercase();
    if fmt == "frames" {
        std::fs::create_dir_all(out_path)?;
        for (idx, (w, h, rgba, _)) in raw_frames.iter().enumerate() {
            let p = out_path.join(format!("frame_{idx:04}.png"));
            std::fs::write(&p, encode_png_rgba8(*w, *h, rgba))?;
        }
        println!(
            "프레임 {}개 저장 완료: {}",
            raw_frames.len(),
            out_path.display()
        );
        return Ok(());
    }

    let max_w = raw_frames.iter().map(|(w, _, _, _)| *w).max().unwrap_or(1);
    let max_h = raw_frames.iter().map(|(_, h, _, _)| *h).max().unwrap_or(1);
    let normalized: Vec<(Vec<u8>, u32)> = raw_frames
        .iter()
        .map(|(w, h, rgba, delay)| {
            if *w == max_w && *h == max_h {
                (rgba.clone(), *delay)
            } else {
                let mut canvas = vec![0u8; (max_w * max_h * 4) as usize];
                for y in 0..*h as usize {
                    let src_row = &rgba[y * (*w as usize * 4)..(y + 1) * (*w as usize * 4)];
                    let dst_off = y * (max_w as usize * 4);
                    canvas[dst_off..dst_off + src_row.len()].copy_from_slice(src_row);
                }
                (canvas, *delay)
            }
        })
        .collect();

    let anim_frames: Vec<AnimFrame<'_>> = normalized
        .iter()
        .map(|(rgba, delay)| AnimFrame {
            width: max_w,
            height: max_h,
            rgba: rgba.as_slice(),
            delay_ms: *delay,
        })
        .collect();

    let bytes = match fmt.as_str() {
        "gif" => encode_gif_rgba8(max_w, max_h, &anim_frames, 0)?,
        "apng" | "png" => encode_apng_rgba8(max_w, max_h, &anim_frames, 0)?,
        other => {
            return Err(format!("지원하지 않는 애니메이션 포맷: {other} (gif|apng|frames)").into())
        }
    };

    if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(out_path, &bytes)?;
    println!(
        "애니메이션 저장 완료 ({fmt}): {} ({max_w}x{max_h}, {}프레임, {} 바이트)",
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
) -> Result<(), Box<dyn std::error::Error>> {
    let (archive, mut root, effective_sub) = load_target_node(wz, target_path, None)?;
    if root.name.is_empty() {
        let img_base = split_img_and_subpath(target_path)
            .0
            .rsplit('/')
            .next()
            .unwrap_or(target_path);
        root.name = Arc::from(img_base);
    }
    let target = match effective_sub.as_deref() {
        Some(sub) => find_child_path(&root, sub)
            .ok_or_else(|| format!("하위 노드를 찾을 수 없습니다: {sub}"))?,
        None => &root,
    };
    let xml = export_node_to_xml(target, include_png.then_some(archive.source()));
    if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(out_path, xml.as_bytes())?;
    println!(
        "XML 저장 완료: {} ({} 바이트)",
        out_path.display(),
        xml.len()
    );
    Ok(())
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
                let mut props = std::collections::HashMap::new();
                if let Some(common) = wz_avatar::chara_node::child(snode, "common") {
                    for c in common.object_children() {
                        if let Some(v) = match &c.value {
                            Some(ImageValue::Str(s)) => Some(s.to_string()),
                            Some(ImageValue::Int(v)) => Some(v.to_string()),
                            Some(ImageValue::Short(v)) => Some(v.to_string()),
                            _ => None,
                        } {
                            props.insert(c.name.to_string(), v);
                        }
                    }
                }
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
            if let Some(dr) = data_root.as_deref() {
                if let Some((w, h, rgba)) = render_skill_tooltip(dr, &title, &lines, icon) {
                    let png_path = out_dir.join(format!("{skill_id}.png"));
                    let _ = std::fs::write(&png_path, encode_png_rgba8(w, h, &rgba));
                    png_saved = true;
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
    Ok(())
}
