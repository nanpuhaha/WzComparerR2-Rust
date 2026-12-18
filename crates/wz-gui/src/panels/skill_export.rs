//! `FrmSkillTooltipExport` equivalent panel: batch export skill tooltips by job.

use std::path::Path;

use crate::state::AppState;
use wz_avatar::{render_skill_tooltip, Skill};
use wz_db::skill_summary::{parse_skill_summary_with_resolver, SkillSummaryOptions};
use wz_db::skill_tooltip::SkillTooltip;
use wz_image::{decode_png_ref_to_rgba, encode_png_rgba8};

#[derive(Clone, Debug)]
pub struct JobGroup {
    pub name: &'static str,
    pub codes: &'static [i32],
}

pub const JOB_GROUPS: &[JobGroup] = &[
    JobGroup {
        name: "초보자 / 공용",
        codes: &[
            0, 1000, 2000, 2001, 2002, 2003, 2004, 2005, 3000, 3001, 3002, 4001, 4002, 5000, 6000,
            6001, 6002, 6003, 10000, 13000, 14000, 15000, 16000,
        ],
    },
    JobGroup {
        name: "히어로",
        codes: &[100, 110, 111, 112, 114],
    },
    JobGroup {
        name: "팔라딘",
        codes: &[100, 120, 121, 122, 124],
    },
    JobGroup {
        name: "다크나이트",
        codes: &[100, 130, 131, 132, 134],
    },
    JobGroup {
        name: "아크메이지(불,독)",
        codes: &[200, 210, 211, 212, 214],
    },
    JobGroup {
        name: "아크메이지(썬,콜)",
        codes: &[200, 220, 221, 222, 224],
    },
    JobGroup {
        name: "비숍",
        codes: &[200, 230, 231, 232, 234],
    },
    JobGroup {
        name: "보우마스터",
        codes: &[300, 310, 311, 312, 314],
    },
    JobGroup {
        name: "신궁",
        codes: &[300, 320, 321, 322, 324],
    },
    JobGroup {
        name: "패스파인더",
        codes: &[301, 330, 331, 332, 334],
    },
    JobGroup {
        name: "나이트로드",
        codes: &[400, 410, 411, 412, 414],
    },
    JobGroup {
        name: "섀도어",
        codes: &[400, 420, 421, 422, 424],
    },
    JobGroup {
        name: "듀얼블레이드",
        codes: &[400, 430, 431, 432, 433, 434, 436],
    },
    JobGroup {
        name: "바이퍼",
        codes: &[500, 510, 511, 512, 514],
    },
    JobGroup {
        name: "캡틴",
        codes: &[500, 520, 521, 522, 524],
    },
    JobGroup {
        name: "캐논슈터",
        codes: &[501, 530, 531, 532, 534],
    },
    JobGroup {
        name: "시그너스 기사단",
        codes: &[
            1100, 1110, 1111, 1112, 1200, 1210, 1211, 1212, 1300, 1310, 1311, 1312, 1400, 1410,
            1411, 1412, 1500, 1510, 1511, 1512, 5100, 5110, 5111, 5112,
        ],
    },
    JobGroup {
        name: "영웅 (아란/에반/메르/팬텀/루미/은월)",
        codes: &[
            2100, 2110, 2111, 2112, 2200, 2210, 2211, 2212, 2213, 2214, 2215, 2216, 2217, 2218,
            2300, 2310, 2311, 2312, 2400, 2410, 2411, 2412, 2500, 2510, 2511, 2512, 2700, 2710,
            2711, 2712,
        ],
    },
    JobGroup {
        name: "레지스탕스 / 데몬 / 제논",
        codes: &[
            3100, 3110, 3111, 3112, 3101, 3120, 3121, 3122, 3200, 3210, 3211, 3212, 3300, 3310,
            3311, 3312, 3500, 3510, 3511, 3512, 3600, 3610, 3611, 3612, 3700, 3710, 3711, 3712,
        ],
    },
    JobGroup {
        name: "노바 / 레프 / 아니마",
        codes: &[
            6100, 6110, 6111, 6112, 6300, 6310, 6311, 6312, 6400, 6410, 6411, 6412, 6500, 6510,
            6511, 6512, 15100, 15110, 15111, 15112, 15200, 15210, 15211, 15212, 15400, 15410,
            15411, 15412, 15500, 15510, 15511, 15512, 16200, 16210, 16211, 16212, 16400, 16410,
            16411, 16412,
        ],
    },
    JobGroup {
        name: "초월자 / 키네시스",
        codes: &[10100, 10110, 10111, 10112, 14200, 14210, 14211, 14212],
    },
];

pub struct SkillExportState {
    pub selected: Vec<bool>,
    pub sort_by_name: bool,
    pub status: String,
}

impl Default for SkillExportState {
    fn default() -> Self {
        Self {
            selected: vec![false; JOB_GROUPS.len()],
            sort_by_name: false,
            status: String::new(),
        }
    }
}

impl SkillExportState {
    pub fn select_all(&mut self) {
        self.selected.fill(true);
    }

    pub fn reverse_selection(&mut self) {
        for s in &mut self.selected {
            *s = !*s;
        }
    }

    pub fn selected_codes(&self) -> Vec<i32> {
        let mut codes = Vec::new();
        for (idx, group) in JOB_GROUPS.iter().enumerate() {
            if self.selected.get(idx).copied().unwrap_or(false) {
                for &c in group.codes {
                    if !codes.contains(&c) {
                        codes.push(c);
                    }
                }
            }
        }
        codes
    }
}

pub fn show(ui: &mut egui::Ui, state: &AppState, panel: &mut SkillExportState) {
    ui.horizontal(|ui| {
        if ui.button("모두 선택").clicked() {
            panel.select_all();
        }
        if ui.button("선택 반전").clicked() {
            panel.reverse_selection();
        }
        let sort_label = if panel.sort_by_name {
            "정렬: 가나다 순서"
        } else {
            "정렬: 기본 순서"
        };
        if ui.button(sort_label).clicked() {
            panel.sort_by_name = !panel.sort_by_name;
        }
        if ui.button("폴더 선택 및 내보내기").clicked() {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                match export_selected_skills(state, &panel.selected_codes(), &dir) {
                    Ok(count) => {
                        panel.status =
                            format!("내보내기 완료: {count}개 스킬 -> {}", dir.display());
                    }
                    Err(e) => {
                        panel.status = format!("내보내기 오류: {e}");
                    }
                }
            }
        }
    });

    if !panel.status.is_empty() {
        ui.label(&panel.status);
    }

    let mut indices: Vec<usize> = (0..JOB_GROUPS.len()).collect();
    if panel.sort_by_name {
        indices.sort_by(|&a, &b| JOB_GROUPS[a].name.cmp(JOB_GROUPS[b].name));
    }

    egui::ScrollArea::vertical()
        .max_height(180.0)
        .show(ui, |ui| {
            for idx in indices {
                ui.checkbox(&mut panel.selected[idx], JOB_GROUPS[idx].name);
            }
        });
}

fn export_selected_skills(
    state: &AppState,
    codes: &[i32],
    out_dir: &Path,
) -> Result<usize, String> {
    let archive = state
        .archive
        .as_ref()
        .ok_or_else(|| "먼저 Skill WZ 또는 MS 파일을 여세요.".to_string())?;
    let tree = state
        .tree
        .as_ref()
        .ok_or_else(|| "디렉터리 트리가 없습니다.".to_string())?;

    let mut entries = Vec::new();
    let mut cursor = 0usize;
    fn walk_imgs(
        block: &wz_core::dirtree::DirBlock,
        blocks: &[wz_core::dirtree::DirBlock],
        cursor: &mut usize,
        out: &mut Vec<(i32, u64)>,
    ) {
        for e in &block.entries {
            let Some(name) = e.name.as_deref() else {
                continue;
            };
            if e.node_type == wz_core::dirtree::node_type::DIRECTORY {
                if let Some(sub) = blocks.get(*cursor) {
                    *cursor += 1;
                    walk_imgs(sub, blocks, cursor, out);
                }
            } else if let Some(off) = e.offset {
                if let Some(stem) = name.strip_suffix(".img") {
                    if let Ok(job_id) = stem.parse::<i32>() {
                        out.push((job_id, off));
                    }
                }
            }
        }
    }
    walk_imgs(&tree.root, &tree.blocks, &mut cursor, &mut entries);

    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let mut count = 0usize;
    let mut index = Vec::new();

    for (job_id, off) in entries {
        if !codes.is_empty() && !codes.contains(&job_id) {
            continue;
        }
        let Ok(root) = archive.parse_image_at(off) else {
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
            let str_entry = state
                .string_linker
                .as_ref()
                .and_then(|l| l.string_skill.get(&skill_id));
            let sname = str_entry
                .map(|e| e.name.clone())
                .unwrap_or_else(|| format!("Skill {skill_id}"));
            let sdesc = str_entry.and_then(|e| e.desc.clone());
            let tip = SkillTooltip::from_node(snode, skill_id, sname, sdesc);
            let mut lines = vec![format!(
                "ID: {skill_id} (Job {job_id}) / MaxLv: {}",
                skill.max_level()
            )];
            if let Some(d) = &tip.desc {
                lines.push(d.clone());
            }
            if let Some(e) = str_entry {
                let lv = skill.max_level().max(1);
                let mut props = std::collections::HashMap::new();
                if let Some(common) = wz_avatar::chara_node::child(snode, "common") {
                    for c in common.object_children() {
                        if let Some(v) = match &c.value {
                            Some(wz_core::image::ImageValue::Str(s)) => Some(s.to_string()),
                            Some(wz_core::image::ImageValue::Int(v)) => Some(v.to_string()),
                            Some(wz_core::image::ImageValue::Short(v)) => Some(v.to_string()),
                            _ => None,
                        } {
                            props.insert(c.name.to_string(), v);
                        }
                    }
                }
                for h in &e.skill_h {
                    let s = parse_skill_summary_with_resolver(
                        h,
                        lv,
                        &props,
                        SkillSummaryOptions::default(),
                    );
                    if !s.is_empty() {
                        lines.push(s);
                    }
                }
            }
            let icon = skill
                .icon
                .png
                .as_ref()
                .and_then(|png| decode_png_ref_to_rgba(png, archive.source()).ok());
            if let Some(dr) = state.data_root.as_deref() {
                if let Some((w, h, rgba)) = render_skill_tooltip(dr, &tip.name, &lines, icon) {
                    let _ = std::fs::write(
                        out_dir.join(format!("{skill_id}.png")),
                        encode_png_rgba8(w, h, &rgba),
                    );
                }
            }
            index.push(serde_json::json!({
                "job_id": job_id,
                "skill_id": skill_id,
                "name": tip.name,
                "lines": lines,
            }));
            count += 1;
        }
    }

    let json = serde_json::to_string_pretty(&index).map_err(|e| e.to_string())?;
    std::fs::write(out_dir.join("skills_index.json"), json).map_err(|e| e.to_string())?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_all_and_reverse_work() {
        let mut s = SkillExportState::default();
        assert!(s.selected_codes().is_empty());
        s.select_all();
        assert!(!s.selected_codes().is_empty());
        s.reverse_selection();
        assert!(s.selected_codes().is_empty());
    }
}
