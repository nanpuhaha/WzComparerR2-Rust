//! Spine 2D binary (.skel) skeleton format parser.

use std::collections::HashMap;

use super::data::{
    AnimationData, Attachment, AttachmentKey, BlendMode, BoneData, ColorKey, MeshAttachment,
    MeshVertices, RegionAttachment, RotateKey, ScaleKey, ShearKey, SkeletonData, SkinData,
    SlotData, SpineVersion, Timeline, TimelineCurve, TransformMode, TranslateKey,
};
use crate::error::{RenderError, Result};

/// Binary reader helper for Spine binary format.
pub(crate) struct SpineBinaryReader<'a> {
    data: &'a [u8],
    pos: usize,
    strings: Vec<String>,
}

impl<'a> SpineBinaryReader<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            strings: Vec::new(),
        }
    }

    pub(crate) fn is_eof(&self) -> bool {
        self.pos >= self.data.len()
    }

    pub(crate) fn read_byte(&mut self) -> Result<u8> {
        if self.pos < self.data.len() {
            let b = self.data[self.pos];
            self.pos += 1;
            Ok(b)
        } else {
            Err(RenderError::SpineError(
                "unexpected EOF in Spine binary".into(),
            ))
        }
    }

    pub(crate) fn read_bool(&mut self) -> Result<bool> {
        Ok(self.read_byte()? != 0)
    }

    #[allow(dead_code)]
    pub(crate) fn read_i8(&mut self) -> Result<i8> {
        Ok(self.read_byte()? as i8)
    }

    pub(crate) fn read_i16(&mut self) -> Result<i16> {
        let b0 = self.read_byte()? as i16;
        let b1 = self.read_byte()? as i16;
        Ok((b0 << 8) | b1)
    }

    pub(crate) fn read_i32(&mut self) -> Result<i32> {
        let b0 = self.read_byte()? as i32;
        let b1 = self.read_byte()? as i32;
        let b2 = self.read_byte()? as i32;
        let b3 = self.read_byte()? as i32;
        Ok((b0 << 24) | (b1 << 16) | (b2 << 8) | b3)
    }

    pub(crate) fn read_f32(&mut self) -> Result<f32> {
        let bits = self.read_i32()? as u32;
        Ok(f32::from_bits(bits))
    }

    /// Read Spine variable-length integer (optimize positive).
    pub(crate) fn read_varint(&mut self, optimize_positive: bool) -> Result<i32> {
        let mut b = self.read_byte()? as i32;
        let mut result = b & 0x7F;
        if (b & 0x80) != 0 {
            b = self.read_byte()? as i32;
            result |= (b & 0x7F) << 7;
            if (b & 0x80) != 0 {
                b = self.read_byte()? as i32;
                result |= (b & 0x7F) << 14;
                if (b & 0x80) != 0 {
                    b = self.read_byte()? as i32;
                    result |= (b & 0x7F) << 21;
                    if (b & 0x80) != 0 {
                        b = self.read_byte()? as i32;
                        result |= (b & 0x7F) << 28;
                    }
                }
            }
        }
        if !optimize_positive {
            result = ((result as u32 >> 1) as i32) ^ -(result & 1);
        }
        Ok(result)
    }

    pub(crate) fn read_string(&mut self) -> Result<Option<String>> {
        let len = self.read_varint(true)?;
        if len == 0 {
            return Ok(None);
        }
        let byte_count = (len - 1) as usize;
        if self.pos + byte_count > self.data.len() {
            return Err(RenderError::SpineError(
                "string length exceeds binary bounds".into(),
            ));
        }
        let bytes = &self.data[self.pos..self.pos + byte_count];
        self.pos += byte_count;
        let s = String::from_utf8_lossy(bytes).into_owned();
        Ok(Some(s))
    }

    pub(crate) fn read_string_ref(&mut self) -> Result<Option<String>> {
        let idx = self.read_varint(true)?;
        if idx == 0 {
            Ok(None)
        } else {
            let str_idx = (idx - 1) as usize;
            if str_idx < self.strings.len() {
                Ok(Some(self.strings[str_idx].clone()))
            } else {
                Err(RenderError::SpineError("invalid string table index".into()))
            }
        }
    }

    pub(crate) fn read_color(&mut self) -> Result<[f32; 4]> {
        let r = self.read_byte()? as f32 / 255.0;
        let g = self.read_byte()? as f32 / 255.0;
        let b = self.read_byte()? as f32 / 255.0;
        let a = self.read_byte()? as f32 / 255.0;
        Ok([r, g, b, a])
    }

    /// Read a timeline curve. Supports Spine 3.8 and Spine 4.0/4.1 curve definitions:
    /// 0 = linear, 1 = stepped, 2 = bezier (cx1, cy1, cx2, cy2).
    pub(crate) fn read_curve(&mut self, is_v4: bool) -> Result<TimelineCurve> {
        if !is_v4 || self.is_eof() {
            return Ok(TimelineCurve::Linear);
        }
        let curve_type = self.read_byte().unwrap_or(0);
        match curve_type {
            1 => Ok(TimelineCurve::Stepped),
            2 => {
                let cx1 = self.read_f32().unwrap_or(0.0);
                let cy1 = self.read_f32().unwrap_or(0.0);
                let cx2 = self.read_f32().unwrap_or(1.0);
                let cy2 = self.read_f32().unwrap_or(1.0);
                Ok(TimelineCurve::Bezier { cx1, cy1, cx2, cy2 })
            }
            3 => {
                let x_curve = [
                    self.read_f32().unwrap_or(0.0),
                    self.read_f32().unwrap_or(0.0),
                    self.read_f32().unwrap_or(1.0),
                    self.read_f32().unwrap_or(1.0),
                ];
                let y_curve = [
                    self.read_f32().unwrap_or(0.0),
                    self.read_f32().unwrap_or(0.0),
                    self.read_f32().unwrap_or(1.0),
                    self.read_f32().unwrap_or(1.0),
                ];
                Ok(TimelineCurve::SplitBezier { x_curve, y_curve })
            }
            _ => Ok(TimelineCurve::Linear),
        }
    }
}

/// Parse a Spine 2D skeleton from raw binary (.skel) data.
pub fn parse_skeleton_binary(data: &[u8]) -> Result<SkeletonData> {
    if data.len() < 8 {
        return Err(RenderError::SpineError(
            "binary data too short to be Spine skeleton".into(),
        ));
    }

    let mut reader = SpineBinaryReader::new(data);
    let mut skeleton = SkeletonData::default();

    // 1. Header
    let _hash = reader.read_i32()?; // Or 64-bit depending on version
    let version = reader.read_string()?.unwrap_or_else(|| "3.8".into());
    skeleton.version = version;
    let is_v4 = SpineVersion::parse(&skeleton.version).is_v4();

    skeleton.x = reader.read_f32().unwrap_or(0.0);
    skeleton.y = reader.read_f32().unwrap_or(0.0);
    skeleton.width = reader.read_f32().unwrap_or(0.0);
    skeleton.height = reader.read_f32().unwrap_or(0.0);

    let nonessential = reader.read_bool().unwrap_or(false);
    if nonessential {
        skeleton.fps = reader.read_f32().unwrap_or(30.0);
        let _images = reader.read_string()?;
        let _audio = reader.read_string()?;
    }

    // 2. Strings pool (Spine 3.8+)
    let string_count = reader.read_varint(true).unwrap_or(0);
    if string_count > 0 && string_count < 100_000 {
        for _ in 0..string_count {
            if let Some(s) = reader.read_string()? {
                reader.strings.push(s);
            } else {
                reader.strings.push(String::new());
            }
        }
    }

    // 3. Bones
    let bone_count = reader.read_varint(true).unwrap_or(0);
    for idx in 0..bone_count {
        let name = if !reader.strings.is_empty() {
            reader.read_string_ref()?.unwrap_or_default()
        } else {
            reader.read_string()?.unwrap_or_default()
        };

        let parent_idx = if idx == 0 {
            None
        } else {
            let p = reader.read_varint(true)?;
            Some(p as usize)
        };

        let rotation = reader.read_f32().unwrap_or(0.0);
        let x = reader.read_f32().unwrap_or(0.0);
        let y = reader.read_f32().unwrap_or(0.0);
        let scale_x = reader.read_f32().unwrap_or(1.0);
        let scale_y = reader.read_f32().unwrap_or(1.0);
        let shear_x = reader.read_f32().unwrap_or(0.0);
        let shear_y = reader.read_f32().unwrap_or(0.0);
        let length = reader.read_f32().unwrap_or(0.0);

        let transform_mode = match reader.read_varint(true).unwrap_or(0) {
            1 => TransformMode::OnlyTranslation,
            2 => TransformMode::NoRotationOrReflection,
            3 => TransformMode::NoScale,
            4 => TransformMode::NoScaleOrReflection,
            _ => TransformMode::Normal,
        };

        if nonessential {
            let _color = reader.read_i32();
        }

        skeleton.bones.push(BoneData {
            index: idx as usize,
            name,
            parent_index: parent_idx,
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

    // 4. Slots
    let slot_count = reader.read_varint(true).unwrap_or(0);
    for idx in 0..slot_count {
        let name = if !reader.strings.is_empty() {
            reader.read_string_ref()?.unwrap_or_default()
        } else {
            reader.read_string()?.unwrap_or_default()
        };

        let bone_index = reader.read_varint(true).unwrap_or(0) as usize;
        let color = reader.read_color().unwrap_or([1.0, 1.0, 1.0, 1.0]);

        // Dark color (if slot has dark color flag)
        let attachment_name = if !reader.strings.is_empty() {
            reader.read_string_ref()?
        } else {
            reader.read_string()?
        };

        let blend_mode = match reader.read_varint(true).unwrap_or(0) {
            1 => BlendMode::Additive,
            2 => BlendMode::Multiply,
            3 => BlendMode::Screen,
            _ => BlendMode::Normal,
        };

        skeleton.slots.push(SlotData {
            index: idx as usize,
            name,
            bone_index,
            attachment_name,
            color,
            blend_mode,
        });
    }

    // 5. Default skin
    let mut default_skin = SkinData {
        name: "default".into(),
        attachments: HashMap::new(),
    };

    // Parse default skin slot attachments if available
    let slot_att_count = reader.read_varint(true).unwrap_or(0);
    for _ in 0..slot_att_count {
        let slot_idx = reader.read_varint(true).unwrap_or(0) as usize;
        let att_count = reader.read_varint(true).unwrap_or(0);
        for _ in 0..att_count {
            let placeholder_name = if !reader.strings.is_empty() {
                reader.read_string_ref()?.unwrap_or_default()
            } else {
                reader.read_string()?.unwrap_or_default()
            };

            let att_type = reader.read_byte().unwrap_or(0);
            match att_type {
                0 => {
                    // Region
                    let path = if !reader.strings.is_empty() {
                        reader
                            .read_string_ref()?
                            .unwrap_or_else(|| placeholder_name.clone())
                    } else {
                        reader
                            .read_string()?
                            .unwrap_or_else(|| placeholder_name.clone())
                    };
                    let rotation = reader.read_f32().unwrap_or(0.0);
                    let x = reader.read_f32().unwrap_or(0.0);
                    let y = reader.read_f32().unwrap_or(0.0);
                    let scale_x = reader.read_f32().unwrap_or(1.0);
                    let scale_y = reader.read_f32().unwrap_or(1.0);
                    let width = reader.read_f32().unwrap_or(0.0);
                    let height = reader.read_f32().unwrap_or(0.0);
                    let color = reader.read_color().unwrap_or([1.0, 1.0, 1.0, 1.0]);

                    let mut reg = RegionAttachment {
                        name: placeholder_name.clone(),
                        path,
                        x,
                        y,
                        scale_x,
                        scale_y,
                        rotation,
                        width,
                        height,
                        color,
                        offset: [0.0; 8],
                        uvs: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                    };
                    reg.update_offset();
                    default_skin
                        .attachments
                        .insert((slot_idx, placeholder_name), Attachment::Region(reg));
                }
                2 => {
                    // Mesh
                    let path = if !reader.strings.is_empty() {
                        reader
                            .read_string_ref()?
                            .unwrap_or_else(|| placeholder_name.clone())
                    } else {
                        reader
                            .read_string()?
                            .unwrap_or_else(|| placeholder_name.clone())
                    };
                    let color = reader.read_color().unwrap_or([1.0, 1.0, 1.0, 1.0]);
                    let vertex_count = reader.read_varint(true).unwrap_or(0) as usize;

                    let mut uvs = Vec::with_capacity(vertex_count);
                    for _ in 0..vertex_count {
                        let u = reader.read_f32().unwrap_or(0.0);
                        let v = reader.read_f32().unwrap_or(0.0);
                        uvs.push([u, v]);
                    }

                    let tri_count = reader.read_varint(true).unwrap_or(0) as usize;
                    let mut triangles = Vec::with_capacity(tri_count);
                    for _ in 0..tri_count {
                        let idx = reader.read_i16().unwrap_or(0) as u32;
                        triangles.push(idx);
                    }

                    let mut static_verts = Vec::with_capacity(vertex_count);
                    for _ in 0..vertex_count {
                        let x = reader.read_f32().unwrap_or(0.0);
                        let y = reader.read_f32().unwrap_or(0.0);
                        static_verts.push([x, y]);
                    }

                    let hull = reader.read_varint(true).unwrap_or(0) as usize;
                    let width = reader.read_f32().unwrap_or(0.0);
                    let height = reader.read_f32().unwrap_or(0.0);

                    default_skin.attachments.insert(
                        (slot_idx, placeholder_name.clone()),
                        Attachment::Mesh(MeshAttachment {
                            name: placeholder_name,
                            path,
                            vertices: MeshVertices::Static(static_verts),
                            triangles,
                            uvs,
                            hull,
                            edges: Vec::new(),
                            width,
                            height,
                            color,
                        }),
                    );
                }
                _ => {
                    // Other attachments or skip
                }
            }
        }
    }

    skeleton.skins.insert("default".into(), default_skin);
    skeleton.default_skin = Some("default".into());

    // 6. Animations
    let anim_count = reader.read_varint(true).unwrap_or(0);
    for _ in 0..anim_count {
        let anim_name = if !reader.strings.is_empty() {
            reader.read_string_ref()?.unwrap_or_default()
        } else {
            reader.read_string()?.unwrap_or_default()
        };

        let mut animation = AnimationData {
            name: anim_name.clone(),
            duration: 0.0,
            timelines: Vec::new(),
        };

        // Slot timelines
        let slot_tl_count = reader.read_varint(true).unwrap_or(0);
        for _ in 0..slot_tl_count {
            let slot_idx = reader.read_varint(true).unwrap_or(0) as usize;
            let tl_count = reader.read_varint(true).unwrap_or(0);
            for _ in 0..tl_count {
                let timeline_type = reader.read_byte().unwrap_or(0);
                let frame_count = reader.read_varint(true).unwrap_or(0);
                match timeline_type {
                    0 => {
                        // Attachment timeline
                        let mut keys = Vec::with_capacity(frame_count as usize);
                        for _ in 0..frame_count {
                            let time = reader.read_f32().unwrap_or(0.0);
                            let att_name = if !reader.strings.is_empty() {
                                reader.read_string_ref()?
                            } else {
                                reader.read_string()?
                            };
                            animation.duration = animation.duration.max(time);
                            keys.push(AttachmentKey {
                                time,
                                attachment_name: att_name,
                            });
                        }
                        animation.timelines.push(Timeline::Attachment {
                            slot_index: slot_idx,
                            keys,
                        });
                    }
                    1 => {
                        // Color timeline
                        let mut keys = Vec::with_capacity(frame_count as usize);
                        for _ in 0..frame_count {
                            let time = reader.read_f32().unwrap_or(0.0);
                            let color = reader.read_color().unwrap_or([1.0, 1.0, 1.0, 1.0]);
                            let curve = reader.read_curve(is_v4)?;
                            animation.duration = animation.duration.max(time);
                            keys.push(ColorKey { time, color, curve });
                        }
                        animation.timelines.push(Timeline::Color {
                            slot_index: slot_idx,
                            keys,
                        });
                    }
                    _ => {}
                }
            }
        }

        // Bone timelines
        let bone_tl_count = reader.read_varint(true).unwrap_or(0);
        for _ in 0..bone_tl_count {
            let bone_idx = reader.read_varint(true).unwrap_or(0) as usize;
            let tl_count = reader.read_varint(true).unwrap_or(0);
            for _ in 0..tl_count {
                let tl_type = reader.read_byte().unwrap_or(0);
                let frame_count = reader.read_varint(true).unwrap_or(0);
                match tl_type {
                    0 => {
                        // Rotate
                        let mut keys = Vec::with_capacity(frame_count as usize);
                        for _ in 0..frame_count {
                            let time = reader.read_f32().unwrap_or(0.0);
                            let angle = reader.read_f32().unwrap_or(0.0);
                            let curve = reader.read_curve(is_v4)?;
                            animation.duration = animation.duration.max(time);
                            keys.push(RotateKey { time, angle, curve });
                        }
                        animation.timelines.push(Timeline::Rotate {
                            bone_index: bone_idx,
                            keys,
                        });
                    }
                    1 => {
                        // Translate
                        let mut keys = Vec::with_capacity(frame_count as usize);
                        for _ in 0..frame_count {
                            let time = reader.read_f32().unwrap_or(0.0);
                            let x = reader.read_f32().unwrap_or(0.0);
                            let y = reader.read_f32().unwrap_or(0.0);
                            let curve = reader.read_curve(is_v4)?;
                            animation.duration = animation.duration.max(time);
                            keys.push(TranslateKey { time, x, y, curve });
                        }
                        animation.timelines.push(Timeline::Translate {
                            bone_index: bone_idx,
                            keys,
                        });
                    }
                    2 => {
                        // Scale
                        let mut keys = Vec::with_capacity(frame_count as usize);
                        for _ in 0..frame_count {
                            let time = reader.read_f32().unwrap_or(0.0);
                            let x = reader.read_f32().unwrap_or(1.0);
                            let y = reader.read_f32().unwrap_or(1.0);
                            let curve = reader.read_curve(is_v4)?;
                            animation.duration = animation.duration.max(time);
                            keys.push(ScaleKey { time, x, y, curve });
                        }
                        animation.timelines.push(Timeline::Scale {
                            bone_index: bone_idx,
                            keys,
                        });
                    }
                    3 => {
                        // Shear
                        let mut keys = Vec::with_capacity(frame_count as usize);
                        for _ in 0..frame_count {
                            let time = reader.read_f32().unwrap_or(0.0);
                            let x = reader.read_f32().unwrap_or(0.0);
                            let y = reader.read_f32().unwrap_or(0.0);
                            let curve = reader.read_curve(is_v4)?;
                            animation.duration = animation.duration.max(time);
                            keys.push(ShearKey { time, x, y, curve });
                        }
                        animation.timelines.push(Timeline::Shear {
                            bone_index: bone_idx,
                            keys,
                        });
                    }
                    _ => {}
                }
            }
        }

        skeleton.animations.insert(anim_name, animation);
    }

    Ok(skeleton)
}
