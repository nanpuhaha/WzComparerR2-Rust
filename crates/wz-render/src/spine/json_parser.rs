//! Spine 2D JSON skeleton format parser.

use serde_json::Value;
use std::collections::HashMap;

use super::data::{
    AnimationData, Attachment, AttachmentKey, BlendMode, BoneData, BoneWeight, ColorKey,
    DrawOrderKey, MeshAttachment, MeshVertices, PhysicsConstraintData, PhysicsConstraintKey,
    RegionAttachment, RotateKey, ScaleKey, ShearKey, SkeletonData, SkinData, SlotData, Timeline,
    TimelineCurve, TransformMode, TranslateKey,
};
use crate::error::{RenderError, Result};

/// Parse a Spine 2D skeleton from a JSON string or slice.
pub fn parse_skeleton_json(json_str: &str) -> Result<SkeletonData> {
    let root: Value = serde_json::from_str(json_str)
        .map_err(|e| RenderError::SpineError(format!("invalid Spine JSON: {e}")))?;

    let mut skeleton = SkeletonData::default();

    // 1. Header / skeleton section
    if let Some(skel) = root.get("skeleton") {
        if let Some(spine_ver) = skel.get("spine").and_then(Value::as_str) {
            skeleton.version = spine_ver.to_string();
        }
        if let Some(hash) = skel.get("hash").and_then(Value::as_str) {
            skeleton.hash = Some(hash.to_string());
        }
        skeleton.width = skel.get("width").and_then(Value::as_f64).unwrap_or(0.0) as f32;
        skeleton.height = skel.get("height").and_then(Value::as_f64).unwrap_or(0.0) as f32;
        skeleton.fps = skel.get("fps").and_then(Value::as_f64).unwrap_or(30.0) as f32;
    }

    // 2. Bones
    let mut bone_name_to_index: HashMap<String, usize> = HashMap::new();
    if let Some(Value::Array(bones_arr)) = root.get("bones") {
        for (idx, b_val) in bones_arr.iter().enumerate() {
            let name = b_val
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            bone_name_to_index.insert(name.clone(), idx);

            let length = b_val.get("length").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let x = b_val.get("x").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let y = b_val.get("y").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let rotation = b_val.get("rotation").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let scale_x = b_val.get("scaleX").and_then(Value::as_f64).unwrap_or(1.0) as f32;
            let scale_y = b_val.get("scaleY").and_then(Value::as_f64).unwrap_or(1.0) as f32;
            let shear_x = b_val.get("shearX").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let shear_y = b_val.get("shearY").and_then(Value::as_f64).unwrap_or(0.0) as f32;

            let transform_mode = match b_val.get("transform").and_then(Value::as_str) {
                Some("onlyTranslation") => TransformMode::OnlyTranslation,
                Some("noRotationOrReflection") => TransformMode::NoRotationOrReflection,
                Some("noScale") => TransformMode::NoScale,
                Some("noScaleOrReflection") => TransformMode::NoScaleOrReflection,
                _ => TransformMode::Normal,
            };

            skeleton.bones.push(BoneData {
                index: idx,
                name,
                parent_index: None, // Resolved in second pass
                length,
                x,
                y,
                rotation,
                scale_x,
                scale_y,
                shear_x,
                shear_y,
                transform_mode,
            });
        }

        // Second pass: resolve parent_index
        for (idx, b_val) in bones_arr.iter().enumerate() {
            if let Some(parent_name) = b_val.get("parent").and_then(Value::as_str) {
                if let Some(&p_idx) = bone_name_to_index.get(parent_name) {
                    skeleton.bones[idx].parent_index = Some(p_idx);
                }
            }
        }
    }

    // 3. Slots
    let mut slot_name_to_index: HashMap<String, usize> = HashMap::new();
    if let Some(Value::Array(slots_arr)) = root.get("slots") {
        for (idx, s_val) in slots_arr.iter().enumerate() {
            let name = s_val
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            slot_name_to_index.insert(name.clone(), idx);

            let bone_name = s_val.get("bone").and_then(Value::as_str).unwrap_or("");
            let bone_index = bone_name_to_index.get(bone_name).copied().unwrap_or(0);

            let attachment_name = s_val
                .get("attachment")
                .and_then(Value::as_str)
                .map(String::from);
            let color = parse_hex_color(
                s_val
                    .get("color")
                    .and_then(Value::as_str)
                    .unwrap_or("ffffffff"),
            );

            let blend_mode = match s_val.get("blend").and_then(Value::as_str) {
                Some("additive") => BlendMode::Additive,
                Some("multiply") => BlendMode::Multiply,
                Some("screen") => BlendMode::Screen,
                _ => BlendMode::Normal,
            };

            skeleton.slots.push(SlotData {
                index: idx,
                name,
                bone_index,
                attachment_name,
                color,
                blend_mode,
            });
        }
    }

    // 3.5 Spine 4.2+ Physics Constraints
    let mut physics_name_to_index: HashMap<String, usize> = HashMap::new();
    if let Some(Value::Array(phys_arr)) = root
        .get("physics")
        .or_else(|| root.get("physicsConstraints"))
    {
        for (idx, p_val) in phys_arr.iter().enumerate() {
            let name = p_val
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            physics_name_to_index.insert(name.clone(), idx);

            let bone_name = p_val.get("bone").and_then(Value::as_str).unwrap_or("");
            let bone_index = bone_name_to_index.get(bone_name).copied().unwrap_or(0);
            let order = p_val
                .get("order")
                .and_then(Value::as_u64)
                .unwrap_or(idx as u64) as usize;

            let inertia = p_val.get("inertia").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let strength = p_val.get("strength").and_then(Value::as_f64).unwrap_or(1.0) as f32;
            let damping = p_val.get("damping").and_then(Value::as_f64).unwrap_or(0.1) as f32;
            let mass = p_val.get("mass").and_then(Value::as_f64).unwrap_or(1.0) as f32;
            let wind = p_val.get("wind").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let gravity = p_val.get("gravity").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let mix = p_val.get("mix").and_then(Value::as_f64).unwrap_or(1.0) as f32;

            skeleton.physics_constraints.push(PhysicsConstraintData {
                index: idx,
                name,
                order,
                bone_index,
                inertia,
                strength,
                damping,
                mass,
                wind,
                gravity,
                mix,
            });
        }
    }

    // 4. Skins
    if let Some(skins_val) = root.get("skins") {
        // Spine 3.8+ format: skins is an array of objects [{ name: "...", attachments: { ... } }]
        if let Some(skins_arr) = skins_val.as_array() {
            for skin_item in skins_arr {
                if let Some(skin_name) = skin_item.get("name").and_then(Value::as_str) {
                    let mut skin = SkinData {
                        name: skin_name.to_string(),
                        attachments: HashMap::new(),
                    };
                    if let Some(attachments_obj) =
                        skin_item.get("attachments").and_then(Value::as_object)
                    {
                        parse_skin_attachments(attachments_obj, &slot_name_to_index, &mut skin);
                    }
                    if skeleton.default_skin.is_none() || skin_name == "default" {
                        skeleton.default_skin = Some(skin_name.to_string());
                    }
                    skeleton.skins.insert(skin_name.to_string(), skin);
                }
            }
        } else if let Some(skins_obj) = skins_val.as_object() {
            // Spine 3.7 and older: skins is an object { "default": { "slot": { "att": { ... } } } }
            for (skin_name, skin_val) in skins_obj {
                let mut skin = SkinData {
                    name: skin_name.clone(),
                    attachments: HashMap::new(),
                };
                if let Some(attachments_obj) = skin_val.as_object() {
                    parse_skin_attachments(attachments_obj, &slot_name_to_index, &mut skin);
                }
                if skeleton.default_skin.is_none() || skin_name == "default" {
                    skeleton.default_skin = Some(skin_name.clone());
                }
                skeleton.skins.insert(skin_name.clone(), skin);
            }
        }
    }

    // 5. Animations
    if let Some(Value::Object(anims_obj)) = root.get("animations") {
        for (anim_name, anim_val) in anims_obj {
            let mut animation = AnimationData {
                name: anim_name.clone(),
                duration: 0.0,
                timelines: Vec::new(),
            };

            // Bones timelines
            if let Some(Value::Object(bones_obj)) = anim_val.get("bones") {
                for (bone_name, b_timelines) in bones_obj {
                    if let Some(&bone_idx) = bone_name_to_index.get(bone_name) {
                        // Rotate (Spine 3.8 "angle", Spine 4.0/4.1 "value" or "angle")
                        if let Some(Value::Array(rot_keys)) = b_timelines.get("rotate") {
                            let mut keys = Vec::new();
                            for k in rot_keys {
                                let time =
                                    k.get("time").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                                let angle =
                                    k.get("angle")
                                        .or_else(|| k.get("value"))
                                        .and_then(Value::as_f64)
                                        .unwrap_or(0.0) as f32;
                                let curve = parse_curve_from_frame(k);
                                animation.duration = animation.duration.max(time);
                                keys.push(RotateKey { time, angle, curve });
                            }
                            animation.timelines.push(Timeline::Rotate {
                                bone_index: bone_idx,
                                keys,
                            });
                        }
                        // Translate (supports unified translate as well as separated translatex/translatey)
                        if let Some(Value::Array(trans_keys)) = b_timelines.get("translate") {
                            let mut keys = Vec::new();
                            for k in trans_keys {
                                let time =
                                    k.get("time").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                                let x = k.get("x").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                                let y = k.get("y").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                                let curve = parse_curve_from_frame(k);
                                animation.duration = animation.duration.max(time);
                                keys.push(TranslateKey { time, x, y, curve });
                            }
                            animation.timelines.push(Timeline::Translate {
                                bone_index: bone_idx,
                                keys,
                            });
                        }
                        // Scale (supports unified scale as well as separated scalex/scaley)
                        if let Some(Value::Array(scale_keys)) = b_timelines.get("scale") {
                            let mut keys = Vec::new();
                            for k in scale_keys {
                                let time =
                                    k.get("time").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                                let x = k.get("x").and_then(Value::as_f64).unwrap_or(1.0) as f32;
                                let y = k.get("y").and_then(Value::as_f64).unwrap_or(1.0) as f32;
                                let curve = parse_curve_from_frame(k);
                                animation.duration = animation.duration.max(time);
                                keys.push(ScaleKey { time, x, y, curve });
                            }
                            animation.timelines.push(Timeline::Scale {
                                bone_index: bone_idx,
                                keys,
                            });
                        }
                        // Shear
                        if let Some(Value::Array(shear_keys)) = b_timelines.get("shear") {
                            let mut keys = Vec::new();
                            for k in shear_keys {
                                let time =
                                    k.get("time").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                                let x = k.get("x").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                                let y = k.get("y").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                                let curve = parse_curve_from_frame(k);
                                animation.duration = animation.duration.max(time);
                                keys.push(ShearKey { time, x, y, curve });
                            }
                            animation.timelines.push(Timeline::Shear {
                                bone_index: bone_idx,
                                keys,
                            });
                        }
                    }
                }
            }

            // Slots timelines
            if let Some(Value::Object(slots_obj)) = anim_val.get("slots") {
                for (slot_name, s_timelines) in slots_obj {
                    if let Some(&slot_idx) = slot_name_to_index.get(slot_name) {
                        // Color (Spine 3.8 "color", Spine 4.0/4.1 "rgba" or "color")
                        if let Some(Value::Array(col_keys)) =
                            s_timelines.get("color").or_else(|| s_timelines.get("rgba"))
                        {
                            let mut keys = Vec::new();
                            for k in col_keys {
                                let time =
                                    k.get("time").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                                let color_str = k
                                    .get("color")
                                    .or_else(|| k.get("rgba"))
                                    .or_else(|| k.get("value"))
                                    .and_then(Value::as_str)
                                    .unwrap_or("ffffffff");
                                let color = parse_hex_color(color_str);
                                let curve = parse_curve_from_frame(k);
                                animation.duration = animation.duration.max(time);
                                keys.push(ColorKey { time, color, curve });
                            }
                            animation.timelines.push(Timeline::Color {
                                slot_index: slot_idx,
                                keys,
                            });
                        }
                        // Attachment
                        if let Some(Value::Array(att_keys)) = s_timelines.get("attachment") {
                            let mut keys = Vec::new();
                            for k in att_keys {
                                let time =
                                    k.get("time").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                                let name = k.get("name").and_then(Value::as_str).map(String::from);
                                animation.duration = animation.duration.max(time);
                                keys.push(AttachmentKey {
                                    time,
                                    attachment_name: name,
                                });
                            }
                            animation.timelines.push(Timeline::Attachment {
                                slot_index: slot_idx,
                                keys,
                            });
                        }
                    }
                }
            }

            // Draw order
            if let Some(Value::Array(draw_order_arr)) = anim_val
                .get("drawOrder")
                .or_else(|| anim_val.get("draworder"))
            {
                let mut keys = Vec::new();
                for d_val in draw_order_arr {
                    let time = d_val.get("time").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                    let mut offsets = Vec::new();
                    if let Some(Value::Array(off_arr)) = d_val.get("offsets") {
                        for item in off_arr {
                            let slot_name = item.get("slot").and_then(Value::as_str).unwrap_or("");
                            let offset =
                                item.get("offset").and_then(Value::as_i64).unwrap_or(0) as i32;
                            if let Some(&s_idx) = slot_name_to_index.get(slot_name) {
                                offsets.push((s_idx, offset));
                            }
                        }
                    }
                    animation.duration = animation.duration.max(time);
                    keys.push(DrawOrderKey { time, offsets });
                }
                animation.timelines.push(Timeline::DrawOrder { keys });
            }

            // Physics timelines (Spine 4.2+)
            if let Some(Value::Object(phys_obj)) = anim_val
                .get("physics")
                .or_else(|| anim_val.get("physicsConstraints"))
            {
                for (phys_name, p_keys_val) in phys_obj {
                    if let Some(&p_idx) = physics_name_to_index.get(phys_name) {
                        if let Some(Value::Array(keys_arr)) = p_keys_val.as_array() {
                            let mut keys = Vec::new();
                            for k in keys_arr {
                                let time =
                                    k.get("time").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                                let mix =
                                    k.get("mix").and_then(Value::as_f64).unwrap_or(1.0) as f32;
                                let inertia =
                                    k.get("inertia").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                                let strength =
                                    k.get("strength").and_then(Value::as_f64).unwrap_or(1.0) as f32;
                                let damping =
                                    k.get("damping").and_then(Value::as_f64).unwrap_or(0.1) as f32;
                                let wind =
                                    k.get("wind").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                                let gravity =
                                    k.get("gravity").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                                let curve = parse_curve_from_frame(k);

                                animation.duration = animation.duration.max(time);
                                keys.push(PhysicsConstraintKey {
                                    time,
                                    mix,
                                    inertia,
                                    strength,
                                    damping,
                                    wind,
                                    gravity,
                                    curve,
                                });
                            }
                            animation.timelines.push(Timeline::PhysicsConstraint {
                                constraint_index: p_idx,
                                keys,
                            });
                        }
                    }
                }
            }

            skeleton.animations.insert(anim_name.clone(), animation);
        }
    }

    Ok(skeleton)
}

fn parse_skin_attachments(
    attachments_obj: &serde_json::Map<String, Value>,
    slot_name_to_index: &HashMap<String, usize>,
    skin: &mut SkinData,
) {
    for (slot_name, att_map_val) in attachments_obj {
        if let Some(&slot_idx) = slot_name_to_index.get(slot_name) {
            if let Some(att_map) = att_map_val.as_object() {
                for (att_name, att_val) in att_map {
                    if let Some(att) = parse_attachment(att_name, att_val) {
                        skin.attachments.insert((slot_idx, att_name.clone()), att);
                    }
                }
            }
        }
    }
}

fn parse_attachment(name: &str, val: &Value) -> Option<Attachment> {
    let att_type = val.get("type").and_then(Value::as_str).unwrap_or("region");
    let path = val
        .get("path")
        .and_then(Value::as_str)
        .unwrap_or(name)
        .to_string();

    match att_type {
        "region" => {
            let mut region = RegionAttachment {
                name: name.to_string(),
                path,
                x: val.get("x").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                y: val.get("y").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                scale_x: val.get("scaleX").and_then(Value::as_f64).unwrap_or(1.0) as f32,
                scale_y: val.get("scaleY").and_then(Value::as_f64).unwrap_or(1.0) as f32,
                rotation: val.get("rotation").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                width: val.get("width").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                height: val.get("height").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                color: parse_hex_color(
                    val.get("color")
                        .and_then(Value::as_str)
                        .unwrap_or("ffffffff"),
                ),
                offset: [0.0; 8],
                uvs: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            };
            region.update_offset();
            Some(Attachment::Region(region))
        }
        "mesh" | "weightedmesh" | "linkedmesh" => {
            let width = val.get("width").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let height = val.get("height").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let color = parse_hex_color(
                val.get("color")
                    .and_then(Value::as_str)
                    .unwrap_or("ffffffff"),
            );
            let hull = val.get("hull").and_then(Value::as_u64).unwrap_or(0) as usize;

            let mut triangles = Vec::new();
            if let Some(Value::Array(tri_arr)) = val.get("triangles") {
                for t in tri_arr {
                    if let Some(idx) = t.as_u64() {
                        triangles.push(idx as u32);
                    }
                }
            }

            let mut uvs = Vec::new();
            if let Some(Value::Array(uv_arr)) = val.get("uvs") {
                let mut i = 0;
                while i + 1 < uv_arr.len() {
                    let u = uv_arr[i].as_f64().unwrap_or(0.0) as f32;
                    let v = uv_arr[i + 1].as_f64().unwrap_or(0.0) as f32;
                    uvs.push([u, v]);
                    i += 2;
                }
            }

            let mut edges = Vec::new();
            if let Some(Value::Array(edg_arr)) = val.get("edges") {
                for e in edg_arr {
                    if let Some(idx) = e.as_u64() {
                        edges.push(idx as u32);
                    }
                }
            }

            let vertices = if let Some(Value::Array(vert_arr)) = val.get("vertices") {
                parse_mesh_vertices(vert_arr, uvs.len())
            } else {
                MeshVertices::Static(Vec::new())
            };

            Some(Attachment::Mesh(MeshAttachment {
                name: name.to_string(),
                path,
                vertices,
                triangles,
                uvs,
                hull,
                edges,
                width,
                height,
                color,
            }))
        }
        "boundingbox" => {
            let mut vertices = Vec::new();
            if let Some(Value::Array(v_arr)) = val.get("vertices") {
                for v in v_arr {
                    vertices.push(v.as_f64().unwrap_or(0.0) as f32);
                }
            }
            Some(Attachment::BoundingBox {
                name: name.to_string(),
                vertices,
            })
        }
        "clipping" => {
            let end_slot = val.get("end").and_then(Value::as_u64).unwrap_or(0) as usize;
            let mut vertices = Vec::new();
            if let Some(Value::Array(v_arr)) = val.get("vertices") {
                for v in v_arr {
                    vertices.push(v.as_f64().unwrap_or(0.0) as f32);
                }
            }
            Some(Attachment::Clipping {
                name: name.to_string(),
                end_slot,
                vertices,
            })
        }
        _ => None,
    }
}

/// Parse mesh vertices into either Static 2D positions or Weighted bone references.
fn parse_mesh_vertices(vert_arr: &[Value], uv_vertex_count: usize) -> MeshVertices {
    // If length == uv_vertex_count * 2, it is static vertices [x0, y0, x1, y1, ...]
    if vert_arr.len() == uv_vertex_count * 2 {
        let mut static_verts = Vec::with_capacity(uv_vertex_count);
        let mut i = 0;
        while i + 1 < vert_arr.len() {
            let x = vert_arr[i].as_f64().unwrap_or(0.0) as f32;
            let y = vert_arr[i + 1].as_f64().unwrap_or(0.0) as f32;
            static_verts.push([x, y]);
            i += 2;
        }
        MeshVertices::Static(static_verts)
    } else {
        // Weighted vertices format:
        // [boneCount, boneIndex0, localX0, localY0, weight0, ... , boneCountNext, ...]
        let mut weighted_verts = Vec::with_capacity(uv_vertex_count);
        let mut i = 0;
        while i < vert_arr.len() {
            let bone_count = vert_arr[i].as_u64().unwrap_or(0) as usize;
            i += 1;
            let mut weights = Vec::with_capacity(bone_count);
            for _ in 0..bone_count {
                if i + 3 < vert_arr.len() {
                    let b_idx = vert_arr[i].as_u64().unwrap_or(0) as usize;
                    let lx = vert_arr[i + 1].as_f64().unwrap_or(0.0) as f32;
                    let ly = vert_arr[i + 2].as_f64().unwrap_or(0.0) as f32;
                    let w = vert_arr[i + 3].as_f64().unwrap_or(0.0) as f32;
                    weights.push(BoneWeight {
                        bone_index: b_idx,
                        weight: w,
                        local_pos: [lx, ly],
                    });
                    i += 4;
                } else {
                    break;
                }
            }
            weighted_verts.push(weights);
        }
        MeshVertices::Weighted(weighted_verts)
    }
}

/// Parse hex color "RRGGBBAA" or "RRGGBB" into [r, g, b, a] in [0.0, 1.0].
pub(crate) fn parse_hex_color(hex: &str) -> [f32; 4] {
    let clean = hex.trim_start_matches('#');
    let r = u8::from_str_radix(clean.get(0..2).unwrap_or("ff"), 16).unwrap_or(255) as f32 / 255.0;
    let g = u8::from_str_radix(clean.get(2..4).unwrap_or("ff"), 16).unwrap_or(255) as f32 / 255.0;
    let b = u8::from_str_radix(clean.get(4..6).unwrap_or("ff"), 16).unwrap_or(255) as f32 / 255.0;
    let a = if clean.len() >= 8 {
        u8::from_str_radix(clean.get(6..8).unwrap_or("ff"), 16).unwrap_or(255) as f32 / 255.0
    } else {
        1.0
    };
    [r, g, b, a]
}

/// Parse timeline curve from a keyframe JSON value (linear, stepped, bezier, or split bezier).
/// Supports Spine 3.8 curve formats, Spine 4.0/4.1 c1/c2/c3/c4, and Spine 4.2+ SplitBezier.
fn parse_curve_from_frame(k: &Value) -> TimelineCurve {
    if let (Some(c1), Some(c2), Some(c3), Some(c4)) = (
        k.get("c1").and_then(Value::as_f64),
        k.get("c2").and_then(Value::as_f64),
        k.get("c3").and_then(Value::as_f64),
        k.get("c4").and_then(Value::as_f64),
    ) {
        return TimelineCurve::Bezier {
            cx1: c1 as f32,
            cy1: c2 as f32,
            cx2: c3 as f32,
            cy2: c4 as f32,
        };
    }

    match k.get("curve") {
        Some(Value::String(s)) => {
            if s == "stepped" {
                TimelineCurve::Stepped
            } else {
                TimelineCurve::Linear
            }
        }
        Some(Value::Number(n)) => {
            if n.as_i64() == Some(1) {
                TimelineCurve::Stepped
            } else {
                TimelineCurve::Linear
            }
        }
        Some(Value::Array(arr)) if arr.len() >= 8 => {
            let x_curve = [
                arr[0].as_f64().unwrap_or(0.0) as f32,
                arr[1].as_f64().unwrap_or(0.0) as f32,
                arr[2].as_f64().unwrap_or(1.0) as f32,
                arr[3].as_f64().unwrap_or(1.0) as f32,
            ];
            let y_curve = [
                arr[4].as_f64().unwrap_or(0.0) as f32,
                arr[5].as_f64().unwrap_or(0.0) as f32,
                arr[6].as_f64().unwrap_or(1.0) as f32,
                arr[7].as_f64().unwrap_or(1.0) as f32,
            ];
            TimelineCurve::SplitBezier { x_curve, y_curve }
        }
        Some(Value::Array(arr)) if arr.len() >= 4 => {
            let cx1 = arr[0].as_f64().unwrap_or(0.0) as f32;
            let cy1 = arr[1].as_f64().unwrap_or(0.0) as f32;
            let cx2 = arr[2].as_f64().unwrap_or(1.0) as f32;
            let cy2 = arr[3].as_f64().unwrap_or(1.0) as f32;
            TimelineCurve::Bezier { cx1, cy1, cx2, cy2 }
        }
        _ => TimelineCurve::Linear,
    }
}
