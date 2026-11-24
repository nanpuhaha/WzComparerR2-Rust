//! Spine 2D skeletal animation data models and structure definitions.

use std::collections::HashMap;

/// Spine version classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpineVersion {
    #[default]
    V3_8,
    V4_0,
    V4_1,
    V4_2,
    Other,
}

impl SpineVersion {
    pub fn parse(s: &str) -> Self {
        let trimmed = s.trim();
        if trimmed.starts_with("4.2") {
            Self::V4_2
        } else if trimmed.starts_with("4.1") {
            Self::V4_1
        } else if trimmed.starts_with("4.0") {
            Self::V4_0
        } else if trimmed.starts_with("3.8") || trimmed.starts_with("3.") {
            Self::V3_8
        } else {
            Self::Other
        }
    }

    pub fn is_v4(&self) -> bool {
        matches!(self, Self::V4_0 | Self::V4_1 | Self::V4_2)
    }
}

/// Blending mode for Spine slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlendMode {
    #[default]
    Normal,
    Additive,
    Multiply,
    Screen,
}

/// Transform inheritance mode for bones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransformMode {
    #[default]
    Normal,
    OnlyTranslation,
    NoRotationOrReflection,
    NoScale,
    NoScaleOrReflection,
}

/// Bone definition in a skeleton.
#[derive(Debug, Clone, PartialEq)]
pub struct BoneData {
    pub index: usize,
    pub name: String,
    pub parent_index: Option<usize>,
    pub length: f32,
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub shear_x: f32,
    pub shear_y: f32,
    pub transform_mode: TransformMode,
}

impl Default for BoneData {
    fn default() -> Self {
        Self {
            index: 0,
            name: String::new(),
            parent_index: None,
            length: 0.0,
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            shear_x: 0.0,
            shear_y: 0.0,
            transform_mode: TransformMode::Normal,
        }
    }
}

/// Slot definition in a skeleton.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotData {
    pub index: usize,
    pub name: String,
    pub bone_index: usize,
    pub attachment_name: Option<String>,
    pub color: [f32; 4],
    pub blend_mode: BlendMode,
}

impl Default for SlotData {
    fn default() -> Self {
        Self {
            index: 0,
            name: String::new(),
            bone_index: 0,
            attachment_name: None,
            color: [1.0, 1.0, 1.0, 1.0],
            blend_mode: BlendMode::Normal,
        }
    }
}

/// Single weighted vertex influenced by one or more bones.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoneWeight {
    pub bone_index: usize,
    pub weight: f32,
    pub local_pos: [f32; 2],
}

/// Vertex data representation for mesh attachments.
#[derive(Debug, Clone, PartialEq)]
pub enum MeshVertices {
    /// Static 2D coordinates influenced only by the slot's bone.
    Static(Vec<[f32; 2]>),
    /// Deformable/skinned vertices influenced by weighted bone combinations.
    Weighted(Vec<Vec<BoneWeight>>),
}

/// Region (textured quad) attachment.
#[derive(Debug, Clone, PartialEq)]
pub struct RegionAttachment {
    pub name: String,
    pub path: String,
    pub x: f32,
    pub y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub rotation: f32,
    pub width: f32,
    pub height: f32,
    pub color: [f32; 4],
    pub offset: [f32; 8], // 4 vertices * 2 coordinates in local bone space
    pub uvs: [[f32; 2]; 4],
}

impl Default for RegionAttachment {
    fn default() -> Self {
        Self {
            name: String::new(),
            path: String::new(),
            x: 0.0,
            y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation: 0.0,
            width: 0.0,
            height: 0.0,
            color: [1.0, 1.0, 1.0, 1.0],
            offset: [0.0; 8],
            uvs: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        }
    }
}

impl RegionAttachment {
    /// Compute the 4 corner local offsets from x, y, scale, rotation, width, height.
    pub fn update_offset(&mut self) {
        let half_w = (self.width / 2.0) * self.scale_x;
        let half_h = (self.height / 2.0) * self.scale_y;
        let rad = self.rotation.to_radians();
        let cos = rad.cos();
        let sin = rad.sin();

        let local_x_cos = cos * half_w;
        let local_x_sin = sin * half_w;
        let local_y_cos = cos * half_h;
        let local_y_sin = sin * half_h;

        // Bottom-left, top-left, top-right, bottom-right
        self.offset[0] = -local_x_cos + local_y_sin + self.x;
        self.offset[1] = -local_x_sin - local_y_cos + self.y;

        self.offset[2] = -local_x_cos - local_y_sin + self.x;
        self.offset[3] = -local_x_sin + local_y_cos + self.y;

        self.offset[4] = local_x_cos - local_y_sin + self.x;
        self.offset[5] = local_x_sin + local_y_cos + self.y;

        self.offset[6] = local_x_cos + local_y_sin + self.x;
        self.offset[7] = local_x_sin - local_y_cos + self.y;
    }
}

/// Mesh or Skinned Mesh attachment.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshAttachment {
    pub name: String,
    pub path: String,
    pub vertices: MeshVertices,
    pub triangles: Vec<u32>,
    pub uvs: Vec<[f32; 2]>,
    pub hull: usize,
    pub edges: Vec<u32>,
    pub width: f32,
    pub height: f32,
    pub color: [f32; 4],
}

impl Default for MeshAttachment {
    fn default() -> Self {
        Self {
            name: String::new(),
            path: String::new(),
            vertices: MeshVertices::Static(Vec::new()),
            triangles: Vec::new(),
            uvs: Vec::new(),
            hull: 0,
            edges: Vec::new(),
            width: 0.0,
            height: 0.0,
            color: [1.0, 1.0, 1.0, 1.0],
        }
    }
}

/// Attachment variant.
#[derive(Debug, Clone, PartialEq)]
pub enum Attachment {
    Region(RegionAttachment),
    Mesh(MeshAttachment),
    BoundingBox {
        name: String,
        vertices: Vec<f32>,
    },
    Clipping {
        name: String,
        end_slot: usize,
        vertices: Vec<f32>,
    },
}

impl Attachment {
    pub fn name(&self) -> &str {
        match self {
            Self::Region(r) => &r.name,
            Self::Mesh(m) => &m.name,
            Self::BoundingBox { name, .. } => name,
            Self::Clipping { name, .. } => name,
        }
    }
}

/// Skin containing attachments keyed by (slot_index, attachment_name).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkinData {
    pub name: String,
    pub attachments: HashMap<(usize, String), Attachment>,
}

/// Interpolation curve for animation timelines.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum TimelineCurve {
    #[default]
    Linear,
    Stepped,
    Bezier {
        cx1: f32,
        cy1: f32,
        cx2: f32,
        cy2: f32,
    },
    /// Split Bezier curve with independent X and Y control points (Spine 4.2+).
    SplitBezier {
        x_curve: [f32; 4], // cx1, cy1, cx2, cy2 for X
        y_curve: [f32; 4], // cx1, cy1, cx2, cy2 for Y
    },
}

impl TimelineCurve {
    /// Evaluate interpolation factor t in [0.0, 1.0].
    pub fn interpolate(&self, t: f32) -> f32 {
        match self {
            Self::Linear => t,
            Self::Stepped => 0.0,
            Self::Bezier { cx1, cy1, cx2, cy2 } => Self::solve_bezier(t, *cx1, *cy1, *cx2, *cy2),
            Self::SplitBezier { x_curve, .. } => {
                Self::solve_bezier(t, x_curve[0], x_curve[1], x_curve[2], x_curve[3])
            }
        }
    }

    /// Evaluate 2D interpolation factors for multi-dimensional timelines (e.g. Translate/Scale).
    pub fn interpolate2(&self, t: f32) -> (f32, f32) {
        match self {
            Self::Linear => (t, t),
            Self::Stepped => (0.0, 0.0),
            Self::Bezier { cx1, cy1, cx2, cy2 } => {
                let v = Self::solve_bezier(t, *cx1, *cy1, *cx2, *cy2);
                (v, v)
            }
            Self::SplitBezier { x_curve, y_curve } => {
                let fx = Self::solve_bezier(t, x_curve[0], x_curve[1], x_curve[2], x_curve[3]);
                let fy = Self::solve_bezier(t, y_curve[0], y_curve[1], y_curve[2], y_curve[3]);
                (fx, fy)
            }
        }
    }

    fn solve_bezier(t: f32, cx1: f32, cy1: f32, cx2: f32, cy2: f32) -> f32 {
        if (cx1 - cy1).abs() < 1e-4 && (cx2 - cy2).abs() < 1e-4 {
            return t;
        }
        // Newton-Raphson approximation for cubic Bezier parameter s where B_x(s) == t
        let mut s = t;
        for _ in 0..5 {
            let s2 = s * s;
            let s3 = s2 * s;
            let inv_s = 1.0 - s;
            let inv_s2 = inv_s * inv_s;

            // B_x(s) = 3 * inv_s2 * s * cx1 + 3 * inv_s * s2 * cx2 + s3
            let bx = 3.0 * inv_s2 * s * cx1 + 3.0 * inv_s * s2 * cx2 + s3;
            let diff = bx - t;
            if diff.abs() < 1e-4 {
                break;
            }
            // dB_x/ds = 3*cx1*(1-4s+3s2) + 3*cx2*(2s-3s2) + 3s2
            let dbx = 3.0 * cx1 * (1.0 - 4.0 * s + 3.0 * s2)
                + 3.0 * cx2 * (2.0 * s - 3.0 * s2)
                + 3.0 * s2;
            if dbx.abs() < 1e-6 {
                break;
            }
            s -= diff / dbx;
            s = s.clamp(0.0, 1.0);
        }

        // B_y(s)
        let inv_s = 1.0 - s;
        let inv_s2 = inv_s * inv_s;
        let s2 = s * s;
        let s3 = s2 * s;
        3.0 * inv_s2 * s * cy1 + 3.0 * inv_s * s2 * cy2 + s3
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RotateKey {
    pub time: f32,
    pub angle: f32,
    pub curve: TimelineCurve,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TranslateKey {
    pub time: f32,
    pub x: f32,
    pub y: f32,
    pub curve: TimelineCurve,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScaleKey {
    pub time: f32,
    pub x: f32,
    pub y: f32,
    pub curve: TimelineCurve,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShearKey {
    pub time: f32,
    pub x: f32,
    pub y: f32,
    pub curve: TimelineCurve,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ColorKey {
    pub time: f32,
    pub color: [f32; 4],
    pub curve: TimelineCurve,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AttachmentKey {
    pub time: f32,
    pub attachment_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeformKey {
    pub time: f32,
    pub offset: usize,
    pub vertices: Vec<f32>,
    pub curve: TimelineCurve,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DrawOrderKey {
    pub time: f32,
    pub offsets: Vec<(usize, i32)>, // (slot_index, offset)
}

/// Keyframe for a Spine 4.2+ physics constraint timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct PhysicsConstraintKey {
    pub time: f32,
    pub mix: f32,
    pub inertia: f32,
    pub strength: f32,
    pub damping: f32,
    pub wind: f32,
    pub gravity: f32,
    pub curve: TimelineCurve,
}

/// Spine animation timeline variants.
#[derive(Debug, Clone, PartialEq)]
pub enum Timeline {
    Rotate {
        bone_index: usize,
        keys: Vec<RotateKey>,
    },
    Translate {
        bone_index: usize,
        keys: Vec<TranslateKey>,
    },
    Scale {
        bone_index: usize,
        keys: Vec<ScaleKey>,
    },
    Shear {
        bone_index: usize,
        keys: Vec<ShearKey>,
    },
    Color {
        slot_index: usize,
        keys: Vec<ColorKey>,
    },
    Attachment {
        slot_index: usize,
        keys: Vec<AttachmentKey>,
    },
    Deform {
        slot_index: usize,
        attachment_name: String,
        keys: Vec<DeformKey>,
    },
    DrawOrder {
        keys: Vec<DrawOrderKey>,
    },
    /// Spine 4.2+ Physics constraint timeline.
    PhysicsConstraint {
        constraint_index: usize,
        keys: Vec<PhysicsConstraintKey>,
    },
}

/// Animation definition.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationData {
    pub name: String,
    pub duration: f32,
    pub timelines: Vec<Timeline>,
}

/// Spine 4.2+ Physics constraint blueprint.
#[derive(Debug, Clone, PartialEq)]
pub struct PhysicsConstraintData {
    pub index: usize,
    pub name: String,
    pub order: usize,
    pub bone_index: usize,
    pub inertia: f32,
    pub strength: f32,
    pub damping: f32,
    pub mass: f32,
    pub wind: f32,
    pub gravity: f32,
    pub mix: f32,
}

impl Default for PhysicsConstraintData {
    fn default() -> Self {
        Self {
            index: 0,
            name: String::new(),
            order: 0,
            bone_index: 0,
            inertia: 0.0,
            strength: 1.0,
            damping: 0.1,
            mass: 1.0,
            wind: 0.0,
            gravity: 0.0,
            mix: 1.0,
        }
    }
}

/// Complete parsed Spine skeleton definition.
#[derive(Debug, Clone, PartialEq)]
pub struct SkeletonData {
    pub version: String,
    pub hash: Option<String>,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub fps: f32,
    pub bones: Vec<BoneData>,
    pub slots: Vec<SlotData>,
    pub physics_constraints: Vec<PhysicsConstraintData>,
    pub skins: HashMap<String, SkinData>,
    pub default_skin: Option<String>,
    pub animations: HashMap<String, AnimationData>,
}

impl Default for SkeletonData {
    fn default() -> Self {
        Self {
            version: "3.8".into(),
            hash: None,
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
            fps: 30.0,
            bones: Vec::new(),
            slots: Vec::new(),
            physics_constraints: Vec::new(),
            skins: HashMap::new(),
            default_skin: None,
            animations: HashMap::new(),
        }
    }
}

impl SkeletonData {
    /// Return the classified Spine version enumeration.
    pub fn version_enum(&self) -> SpineVersion {
        SpineVersion::parse(&self.version)
    }

    /// Find bone index by name.
    pub fn find_bone_index(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|b| b.name == name)
    }

    /// Find slot index by name.
    pub fn find_slot_index(&self, name: &str) -> Option<usize> {
        self.slots.iter().position(|s| s.name == name)
    }

    /// Find physics constraint index by name (Spine 4.2+).
    pub fn find_physics_constraint_index(&self, name: &str) -> Option<usize> {
        self.physics_constraints.iter().position(|c| c.name == name)
    }

    /// Find an attachment in the given skin, falling back to default skin.
    pub fn find_attachment(
        &self,
        skin_name: Option<&str>,
        slot_index: usize,
        attachment_name: &str,
    ) -> Option<&Attachment> {
        if let Some(skin) = skin_name.and_then(|name| self.skins.get(name)) {
            if let Some(att) = skin
                .attachments
                .get(&(slot_index, attachment_name.to_string()))
            {
                return Some(att);
            }
        }
        if let Some(def_skin_name) = &self.default_skin {
            if let Some(skin) = self.skins.get(def_skin_name) {
                return skin
                    .attachments
                    .get(&(slot_index, attachment_name.to_string()));
            }
        }
        None
    }
}
