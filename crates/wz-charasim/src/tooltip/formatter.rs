//! Presentation formatters converting TooltipData into Plain Text, Markdown, HTML, and JSON.

use super::data::TooltipData;
use crate::error::Result;

/// Multi-format serializer for TooltipData.
#[derive(Debug)]
pub struct TooltipFormatter;

impl TooltipFormatter {
    /// Format tooltip data into clean human-readable plain text without formatting markup.
    pub fn to_plain_text(data: &TooltipData) -> String {
        let mut out = String::new();

        // 1. Starforce line
        if let Some(ref sf) = data.starforce {
            let mut stars = String::new();
            for i in 0..sf.max_stars {
                if i < sf.stars {
                    stars.push('★');
                } else {
                    stars.push('☆');
                }
            }
            out.push_str(&stars);
            out.push('\n');
        }

        // 2. Title
        let upgrade_suffix = if data.title.upgrade_count > 0 {
            format!(" (+{})", data.title.upgrade_count)
        } else {
            String::new()
        };
        out.push_str(&format!("{}{}\n", data.title.name, upgrade_suffix));
        out.push_str("----------------------------------------\n");

        // 3. Requirements
        if let Some(ref req) = data.requirements {
            out.push_str(&format!("REQ LEV : {}\n", req.req_level));
            out.push_str(&format!(
                "REQ STR : {:03}  REQ DEX : {:03}\n",
                req.req_str, req.req_dex
            ));
            out.push_str(&format!(
                "REQ INT : {:03}  REQ LUK : {:03}\n",
                req.req_int, req.req_luk
            ));
            out.push_str("----------------------------------------\n");
        }

        // 4. Sections
        for section in &data.sections {
            if section.has_separator_above {
                out.push_str("----------------------------------------\n");
            }
            if let Some(ref title) = section.title {
                out.push_str(&format!("[{title}]\n"));
            }
            for line in &section.lines {
                out.push_str(&line.plain_text());
                out.push('\n');
            }
        }

        // 5. Potential
        if let Some(ref pot) = data.potential {
            out.push_str("----------------------------------------\n");
            out.push_str(&format!("[잠재옵션: {}]\n", pot.grade.name_ko()));
            for line in &pot.lines {
                out.push_str(&format!("- {line}\n"));
            }
        }

        // 6. Additional Potential
        if let Some(ref add_pot) = data.additional_potential {
            out.push_str("----------------------------------------\n");
            out.push_str(&format!(
                "[에디셔널 잠재옵션: {}]\n",
                add_pot.grade.name_ko()
            ));
            for line in &add_pot.lines {
                out.push_str(&format!("- {line}\n"));
            }
        }

        // 7. Soul Weapon
        if let Some(ref soul) = data.soul_weapon {
            out.push_str("----------------------------------------\n");
            out.push_str(&format!("[소울: {}]\n", soul.name));
            out.push_str(&format!("{}\n", soul.option_text));
        }

        out
    }

    /// Format tooltip data into GitHub-flavored Markdown.
    pub fn to_markdown(data: &TooltipData) -> String {
        let mut out = String::new();

        // 1. Starforce
        if let Some(ref sf) = data.starforce {
            let mut stars = String::new();
            for i in 0..sf.max_stars {
                if i < sf.stars {
                    stars.push('★');
                } else {
                    stars.push('☆');
                }
            }
            out.push_str(&format!("**{stars}**\n\n"));
        }

        // 2. Title
        let upgrade_suffix = if data.title.upgrade_count > 0 {
            format!(" (+{})", data.title.upgrade_count)
        } else {
            String::new()
        };
        out.push_str(&format!("### {}{}\n\n", data.title.name, upgrade_suffix));

        // 3. Requirements table
        if let Some(ref req) = data.requirements {
            out.push_str("| REQ LEV | REQ STR | REQ DEX | REQ INT | REQ LUK |\n");
            out.push_str("|:---:|:---:|:---:|:---:|:---:|\n");
            out.push_str(&format!(
                "| {} | {} | {} | {} | {} |\n\n",
                req.req_level, req.req_str, req.req_dex, req.req_int, req.req_luk
            ));
        }

        // 4. Sections
        for section in &data.sections {
            if section.has_separator_above {
                out.push_str("\n---\n\n");
            }
            if let Some(ref title) = section.title {
                out.push_str(&format!("**{title}**\n\n"));
            }
            for line in &section.lines {
                out.push_str(&line.plain_text());
                out.push('\n');
            }
        }

        // 5. Potential
        if let Some(ref pot) = data.potential {
            out.push_str("\n---\n\n");
            out.push_str(&format!("**잠재옵션 ({})**\n", pot.grade.name_ko()));
            for line in &pot.lines {
                out.push_str(&format!("- {line}\n"));
            }
        }

        // 6. Additional Potential
        if let Some(ref add_pot) = data.additional_potential {
            out.push_str("\n---\n\n");
            out.push_str(&format!(
                "**에디셔널 잠재옵션 ({})**\n",
                add_pot.grade.name_ko()
            ));
            for line in &add_pot.lines {
                out.push_str(&format!("- {line}\n"));
            }
        }

        // 7. Soul Weapon
        if let Some(ref soul) = data.soul_weapon {
            out.push_str("\n---\n\n");
            out.push_str(&format!("**소울: {}**\n", soul.name));
            out.push_str(&format!("{}\n", soul.option_text));
        }

        out
    }

    /// Format tooltip data into styled, self-contained HTML matching WzComparerR2 dark card aesthetic.
    pub fn to_html(data: &TooltipData) -> String {
        let mut out = String::new();
        out.push_str(
            "<div style=\"background-color:#1c1d22; color:#ffffff; font-family:'Malgun Gothic',sans-serif; \
             padding:14px; border-radius:6px; border:1px solid #444; width:280px; box-shadow:0 4px 12px rgba(0,0,0,0.5);\">\n",
        );

        // Starforce
        if let Some(ref sf) = data.starforce {
            let mut stars = String::new();
            for i in 0..sf.max_stars {
                if i < sf.stars {
                    stars.push('★');
                } else {
                    stars.push('☆');
                }
            }
            out.push_str(&format!(
                "  <div style=\"text-align:center; color:#ffcc00; font-size:12px; margin-bottom:4px;\">{stars}</div>\n"
            ));
        }

        // Title
        let upgrade_suffix = if data.title.upgrade_count > 0 {
            format!(" (+{})", data.title.upgrade_count)
        } else {
            String::new()
        };
        out.push_str(&format!(
            "  <div style=\"text-align:center; font-weight:bold; font-size:15px; color:{}; margin-bottom:8px;\">{}{}</div>\n",
            data.title.color.to_hex(),
            data.title.name,
            upgrade_suffix
        ));

        // Separator
        out.push_str("  <hr style=\"border:none; border-top:1px dashed #555; margin:8px 0;\" />\n");

        // Requirements
        if let Some(ref req) = data.requirements {
            out.push_str(
                "  <div style=\"font-size:12px; line-height:1.4; color:#bbb; margin-bottom:8px;\">\n",
            );
            out.push_str(&format!(
                "    <div>REQ LEV : <span style=\"color:#fff;\">{}</span></div>\n",
                req.req_level
            ));
            out.push_str(&format!(
                "    <div>REQ STR:{} DEX:{} INT:{} LUK:{}</div>\n",
                req.req_str, req.req_dex, req.req_int, req.req_luk
            ));
            out.push_str("  </div>\n");
            out.push_str(
                "  <hr style=\"border:none; border-top:1px dashed #555; margin:8px 0;\" />\n",
            );
        }

        // Sections
        for section in &data.sections {
            if section.has_separator_above {
                out.push_str(
                    "  <hr style=\"border:none; border-top:1px dashed #555; margin:8px 0;\" />\n",
                );
            }
            out.push_str("  <div style=\"font-size:12px; line-height:1.5;\">\n");
            for line in &section.lines {
                out.push_str("    <div>");
                for seg in &line.segments {
                    let weight = if seg.bold { "bold" } else { "normal" };
                    let font_style = if seg.italic { "italic" } else { "normal" };
                    out.push_str(&format!(
                        "<span style=\"color:{}; font-weight:{}; font-style:{};\">{}</span>",
                        seg.color.to_hex(),
                        weight,
                        font_style,
                        seg.text
                    ));
                }
                out.push_str("</div>\n");
            }
            out.push_str("  </div>\n");
        }

        // Potential
        if let Some(ref pot) = data.potential {
            out.push_str(
                "  <hr style=\"border:none; border-top:1px dashed #555; margin:8px 0;\" />\n",
            );
            out.push_str(&format!(
                "  <div style=\"font-size:12px; color:{}; margin-bottom:4px;\">● 잠재옵션 ({})</div>\n",
                pot.grade.color().to_hex(),
                pot.grade.name_ko()
            ));
            out.push_str("  <div style=\"font-size:11px; line-height:1.4; color:#ffffff;\">\n");
            for line in &pot.lines {
                out.push_str(&format!("    <div>{line}</div>\n"));
            }
            out.push_str("  </div>\n");
        }

        out.push_str("</div>\n");
        out
    }

    /// Serialize TooltipData into formatted JSON string.
    #[cfg(feature = "serde")]
    pub fn to_json(data: &TooltipData) -> Result<String> {
        let json_str = serde_json::to_string_pretty(data)?;
        Ok(json_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tooltip::data::{
        JobRequirements, TooltipCategory, TooltipLine, TooltipRequirements, TooltipSection,
        TooltipTitle,
    };
    use crate::tooltip::style::TooltipColors;

    #[test]
    fn test_formatters() {
        let title = TooltipTitle {
            name: "앱솔랩스 메이지글러브".to_string(),
            sub_name: None,
            upgrade_count: 1,
            color: TooltipColors::ORANGE,
        };

        let mut data = TooltipData::new(1082000, TooltipCategory::Gear, title);
        data.requirements = Some(TooltipRequirements {
            req_level: 160,
            level_reduction: 0,
            req_str: 0,
            req_dex: 0,
            req_int: 480,
            req_luk: 0,
            req_pop: 0,
            jobs: JobRequirements::default(),
        });

        let mut sec = TooltipSection::new();
        sec.add_line(TooltipLine::plain("마력 : +5"));
        data.sections.push(sec);

        let plain = TooltipFormatter::to_plain_text(&data);
        assert!(plain.contains("앱솔랩스 메이지글러브 (+1)"));
        assert!(plain.contains("REQ LEV : 160"));
        assert!(plain.contains("마력 : +5"));

        let md = TooltipFormatter::to_markdown(&data);
        assert!(md.contains("### 앱솔랩스 메이지글러브 (+1)"));
        assert!(md.contains("| 160 | 0 | 0 | 480 | 0 |"));

        let html = TooltipFormatter::to_html(&data);
        assert!(html.contains("앱솔랩스 메이지글러브 (+1)"));
        assert!(html.contains("<div style=\"background-color:#1c1d22"));

        #[cfg(feature = "serde")]
        {
            let json = TooltipFormatter::to_json(&data).unwrap();
            assert!(json.contains("\"id\": 1082000"));
        }
    }
}
