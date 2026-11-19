//! Spine 2D texture atlas (.atlas) parser and UV mapper.

use std::collections::HashMap;

use crate::error::{RenderError, Result};

/// A single texture page in a Spine atlas.
#[derive(Debug, Clone, PartialEq)]
pub struct SpineAtlasPage {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub min_filter: String,
    pub mag_filter: String,
    pub repeat_x: bool,
    pub repeat_y: bool,
}

/// A packed sub-texture region within an atlas page.
#[derive(Debug, Clone, PartialEq)]
pub struct SpineAtlasRegion {
    pub name: String,
    pub page_index: usize,
    pub page_name: String,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub orig_width: u32,
    pub orig_height: u32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub rotate: bool,
    pub index: i32,
}

impl SpineAtlasRegion {
    /// Normalized UV bounds [u_min, v_min, u_max, v_max] within the atlas page texture.
    pub fn uv_bounds(&self, page_width: u32, page_height: u32) -> [f32; 4] {
        let pw = page_width.max(1) as f32;
        let ph = page_height.max(1) as f32;

        let u_min = self.x as f32 / pw;
        let v_min = self.y as f32 / ph;
        let u_max = (self.x + self.width) as f32 / pw;
        let v_max = (self.y + self.height) as f32 / ph;

        [u_min, v_min, u_max, v_max]
    }
}

/// Complete parsed Spine texture atlas.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpineAtlas {
    pub pages: Vec<SpineAtlasPage>,
    pub regions: HashMap<String, SpineAtlasRegion>,
}

impl SpineAtlas {
    /// Find a region by name.
    pub fn find_region(&self, name: &str) -> Option<&SpineAtlasRegion> {
        self.regions.get(name)
    }

    /// Parse a Spine .atlas text file.
    pub fn parse(atlas_text: &str) -> Result<Self> {
        let mut atlas = SpineAtlas::default();
        let mut current_page: Option<SpineAtlasPage> = None;
        let mut current_region: Option<SpineAtlasRegion> = None;

        for raw_line in atlas_text.lines() {
            let line = raw_line.trim_end();
            if line.is_empty() {
                if let Some(reg) = current_region.take() {
                    atlas.regions.insert(reg.name.clone(), reg);
                }
                continue;
            }

            // Property line containing ':'
            if let Some((key, val)) = line.split_once(':') {
                let key = key.trim();
                let val = val.trim();

                if let Some(ref mut reg) = current_region {
                    match key {
                        "rotate" => reg.rotate = val.parse().unwrap_or(false),
                        "xy" => {
                            if let Some((x_str, y_str)) = val.split_once(',') {
                                reg.x = x_str.trim().parse().unwrap_or(0);
                                reg.y = y_str.trim().parse().unwrap_or(0);
                            }
                        }
                        "size" => {
                            if let Some((w_str, h_str)) = val.split_once(',') {
                                reg.width = w_str.trim().parse().unwrap_or(0);
                                reg.height = h_str.trim().parse().unwrap_or(0);
                            }
                        }
                        "orig" => {
                            if let Some((w_str, h_str)) = val.split_once(',') {
                                reg.orig_width = w_str.trim().parse().unwrap_or(0);
                                reg.orig_height = h_str.trim().parse().unwrap_or(0);
                            }
                        }
                        "offset" => {
                            if let Some((x_str, y_str)) = val.split_once(',') {
                                reg.offset_x = x_str.trim().parse().unwrap_or(0.0);
                                reg.offset_y = y_str.trim().parse().unwrap_or(0.0);
                            }
                        }
                        "index" => reg.index = val.parse().unwrap_or(-1),
                        _ => {}
                    }
                } else if let Some(ref mut page) = current_page {
                    match key {
                        "size" => {
                            if let Some((w_str, h_str)) = val.split_once(',') {
                                page.width = w_str.trim().parse().unwrap_or(0);
                                page.height = h_str.trim().parse().unwrap_or(0);
                            }
                        }
                        "format" => page.format = val.to_string(),
                        "filter" => {
                            if let Some((min_f, mag_f)) = val.split_once(',') {
                                page.min_filter = min_f.trim().to_string();
                                page.mag_filter = mag_f.trim().to_string();
                            }
                        }
                        "repeat" => {
                            page.repeat_x = val.contains('x');
                            page.repeat_y = val.contains('y');
                        }
                        _ => {}
                    }
                }
            } else {
                // Non-property line: either a new page or a new region
                if line.contains('.') || line.ends_with(".png") || line.ends_with(".jpg") {
                    // Flush existing region
                    if let Some(reg) = current_region.take() {
                        atlas.regions.insert(reg.name.clone(), reg);
                    }
                    // Flush existing page
                    if let Some(page) = current_page.take() {
                        atlas.pages.push(page);
                    }
                    current_page = Some(SpineAtlasPage {
                        name: line.trim().to_string(),
                        width: 0,
                        height: 0,
                        format: "RGBA8888".into(),
                        min_filter: "Linear".into(),
                        mag_filter: "Linear".into(),
                        repeat_x: false,
                        repeat_y: false,
                    });
                } else {
                    // Start of a region
                    if let Some(reg) = current_region.take() {
                        atlas.regions.insert(reg.name.clone(), reg);
                    }
                    let page_idx = atlas.pages.len();
                    let page_name = current_page
                        .as_ref()
                        .map(|p| p.name.clone())
                        .unwrap_or_default();

                    current_region = Some(SpineAtlasRegion {
                        name: line.trim().to_string(),
                        page_index: page_idx,
                        page_name,
                        x: 0,
                        y: 0,
                        width: 0,
                        height: 0,
                        orig_width: 0,
                        orig_height: 0,
                        offset_x: 0.0,
                        offset_y: 0.0,
                        rotate: false,
                        index: -1,
                    });
                }
            }
        }

        // Flush remainder
        if let Some(reg) = current_region.take() {
            atlas.regions.insert(reg.name.clone(), reg);
        }
        if let Some(page) = current_page.take() {
            atlas.pages.push(page);
        }

        if atlas.pages.is_empty() && atlas.regions.is_empty() {
            return Err(RenderError::SpineError("empty atlas text".into()));
        }

        Ok(atlas)
    }
}
