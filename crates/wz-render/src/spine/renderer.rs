//! WGPU batch rendering adapter for Spine 2D skeletons and skinned meshes.

use super::atlas::SpineAtlas;
use super::data::Attachment;
use super::runtime::Skeleton;
use crate::batch::SpriteBatch;

/// Renderer that transforms evaluated Spine skeleton geometry into batched WGPU draw commands.
pub struct SpineRenderer;

impl SpineRenderer {
    /// Render the current skeleton pose into a `SpriteBatch`.
    pub fn draw_skeleton(
        skeleton: &Skeleton,
        atlas: &SpineAtlas,
        batch: &mut SpriteBatch,
        offset: [f32; 2],
    ) {
        for &slot_idx in &skeleton.draw_order {
            let Some(att) = skeleton.get_attachment(slot_idx) else {
                continue;
            };

            match att {
                Attachment::Region(region) => {
                    let mut quad = skeleton.compute_region_vertices(slot_idx, region);

                    // Adjust UVs based on Spine atlas region if available
                    if let Some(atlas_reg) = atlas
                        .find_region(&region.path)
                        .or_else(|| atlas.find_region(&region.name))
                    {
                        let page = atlas.pages.get(atlas_reg.page_index);
                        let pw = page.map(|p| p.width).unwrap_or(2048);
                        let ph = page.map(|p| p.height).unwrap_or(2048);
                        let [u_min, v_min, u_max, v_max] = atlas_reg.uv_bounds(pw, ph);

                        quad[0].tex_coords = [u_min, v_max];
                        quad[1].tex_coords = [u_min, v_min];
                        quad[2].tex_coords = [u_max, v_min];
                        quad[3].tex_coords = [u_max, v_max];
                    }

                    // Apply global translation offset
                    for v in &mut quad {
                        v.position[0] += offset[0];
                        v.position[1] += offset[1];
                    }

                    batch.push_quad(&quad);
                }
                Attachment::Mesh(mesh) => {
                    let (mut vertices, indices) = skeleton.compute_mesh_vertices(slot_idx, mesh);

                    // Remap UVs if atlas region is available
                    if let Some(atlas_reg) = atlas
                        .find_region(&mesh.path)
                        .or_else(|| atlas.find_region(&mesh.name))
                    {
                        let page = atlas.pages.get(atlas_reg.page_index);
                        let pw = page.map(|p| p.width).unwrap_or(2048);
                        let ph = page.map(|p| p.height).unwrap_or(2048);
                        let [u_min, v_min, u_max, v_max] = atlas_reg.uv_bounds(pw, ph);
                        let u_range = u_max - u_min;
                        let v_range = v_max - v_min;

                        for v in &mut vertices {
                            v.tex_coords[0] = u_min + v.tex_coords[0] * u_range;
                            v.tex_coords[1] = v_min + v.tex_coords[1] * v_range;
                        }
                    }

                    // Apply global translation offset
                    for v in &mut vertices {
                        v.position[0] += offset[0];
                        v.position[1] += offset[1];
                    }

                    batch.push_mesh(&vertices, indices);
                }
                _ => {}
            }
        }
    }
}
