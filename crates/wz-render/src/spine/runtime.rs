//! Spine 2D skeletal animation runtime and pose evaluation engine.

use std::sync::Arc;

use super::data::{
    AnimationData, Attachment, BlendMode, MeshAttachment, MeshVertices, PhysicsConstraintData,
    PhysicsConstraintKey, RegionAttachment, SkeletonData, Timeline,
};
use crate::origin::QuadBounds;
use crate::vertex::SpriteVertex;

/// Bone instance holding runtime transform state.
#[derive(Debug, Clone, PartialEq)]
pub struct Bone {
    pub data_index: usize,
    pub name: String,
    pub parent_index: Option<usize>,
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub shear_x: f32,
    pub shear_y: f32,
    // 2D affine transformation matrix: [a, b; c, d] and translation [world_x, world_y]
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub world_x: f32,
    pub world_y: f32,
}

impl Bone {
    /// Create a bone initialized from its data blueprint.
    pub fn new(bone_data: &super::data::BoneData) -> Self {
        Self {
            data_index: bone_data.index,
            name: bone_data.name.clone(),
            parent_index: bone_data.parent_index,
            x: bone_data.x,
            y: bone_data.y,
            rotation: bone_data.rotation,
            scale_x: bone_data.scale_x,
            scale_y: bone_data.scale_y,
            shear_x: bone_data.shear_x,
            shear_y: bone_data.shear_y,
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            world_x: bone_data.x,
            world_y: bone_data.y,
        }
    }

    /// Update world transform matrix given an optional parent bone.
    pub fn update_world_transform(&mut self, parent: Option<&Bone>) {
        let rot_rad = self.rotation.to_radians();
        let cos = rot_rad.cos();
        let sin = rot_rad.sin();

        let la = cos * self.scale_x;
        let lb = -sin * self.scale_y;
        let lc = sin * self.scale_x;
        let ld = cos * self.scale_y;

        if let Some(p) = parent {
            self.world_x = p.a * self.x + p.b * self.y + p.world_x;
            self.world_y = p.c * self.x + p.d * self.y + p.world_y;
            self.a = p.a * la + p.b * lc;
            self.b = p.a * lb + p.b * ld;
            self.c = p.c * la + p.d * lc;
            self.d = p.c * lb + p.d * ld;
        } else {
            self.world_x = self.x;
            self.world_y = self.y;
            self.a = la;
            self.b = lb;
            self.c = lc;
            self.d = ld;
        }
    }

    /// Transform a 2D local coordinate [lx, ly] to world coordinates.
    pub fn local_to_world(&self, lx: f32, ly: f32) -> [f32; 2] {
        [
            self.a * lx + self.b * ly + self.world_x,
            self.c * lx + self.d * ly + self.world_y,
        ]
    }
}

/// Slot instance holding runtime attachment state and color tint.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    pub data_index: usize,
    pub name: String,
    pub bone_index: usize,
    pub color: [f32; 4],
    pub current_attachment_name: Option<String>,
    pub blend_mode: BlendMode,
}

impl Slot {
    pub fn new(slot_data: &super::data::SlotData) -> Self {
        Self {
            data_index: slot_data.index,
            name: slot_data.name.clone(),
            bone_index: slot_data.bone_index,
            color: slot_data.color,
            current_attachment_name: slot_data.attachment_name.clone(),
            blend_mode: slot_data.blend_mode,
        }
    }
}

/// Spine 4.2+ physics constraint runtime instance.
#[derive(Debug, Clone, PartialEq)]
pub struct PhysicsConstraint {
    pub data_index: usize,
    pub bone_index: usize,
    pub current_x: f32,
    pub current_y: f32,
    pub velocity_x: f32,
    pub velocity_y: f32,
    pub previous_parent_x: f32,
    pub previous_parent_y: f32,
    pub mix: f32,
    pub inertia: f32,
    pub strength: f32,
    pub damping: f32,
    pub mass: f32,
    pub wind: f32,
    pub gravity: f32,
}

impl PhysicsConstraint {
    pub fn new(data: &super::data::PhysicsConstraintData, bone: &Bone) -> Self {
        Self {
            data_index: data.index,
            bone_index: data.bone_index,
            current_x: bone.world_x,
            current_y: bone.world_y,
            velocity_x: 0.0,
            velocity_y: 0.0,
            previous_parent_x: 0.0,
            previous_parent_y: 0.0,
            mix: data.mix,
            inertia: data.inertia,
            strength: data.strength,
            damping: data.damping,
            mass: data.mass,
            wind: data.wind,
            gravity: data.gravity,
        }
    }

    pub fn reset(&mut self, bone: &Bone, parent: Option<&Bone>) {
        self.current_x = bone.world_x;
        self.current_y = bone.world_y;
        self.velocity_x = 0.0;
        self.velocity_y = 0.0;
        let parent_world = parent.map(|p| (p.world_x, p.world_y)).unwrap_or((0.0, 0.0));
        self.previous_parent_x = parent_world.0;
        self.previous_parent_y = parent_world.1;
    }

    /// Step physics simulation using Semi-implicit Euler integration.
    pub fn update(
        &mut self,
        bone: &mut Bone,
        parent: Option<&Bone>,
        data: &super::data::PhysicsConstraintData,
        dt: f32,
    ) {
        // Clamp dt to guarantee numerical stability [1/120s, 1/15s]
        let safe_dt = dt.clamp(0.00833, 0.06666);

        // 1. Parent displacement for inertia
        let parent_world = parent.map(|p| (p.world_x, p.world_y)).unwrap_or((0.0, 0.0));
        let parent_delta_x = parent_world.0 - self.previous_parent_x;
        let parent_delta_y = parent_world.1 - self.previous_parent_y;
        self.previous_parent_x = parent_world.0;
        self.previous_parent_y = parent_world.1;

        // 2. External forces (wind, gravity, and inertia resistance)
        let fx = self.wind - (parent_delta_x / safe_dt) * self.inertia;
        let fy = -self.gravity - (parent_delta_y / safe_dt) * self.inertia;

        // 3. Spring restoring force and damping
        let target_x = bone.world_x;
        let target_y = bone.world_y;
        let spring_x = (target_x - self.current_x) * self.strength * 100.0;
        let spring_y = (target_y - self.current_y) * self.strength * 100.0;
        let damp_x = -self.velocity_x * self.damping * 10.0;
        let damp_y = -self.velocity_y * self.damping * 10.0;

        let effective_mass = self.mass.max(0.001);
        let ax = (spring_x + damp_x + fx) / effective_mass;
        let ay = (spring_y + damp_y + fy) / effective_mass;

        // 4. Semi-implicit Euler integration with finite checking
        if ax.is_finite() && ay.is_finite() {
            self.velocity_x += ax * safe_dt;
            self.velocity_y += ay * safe_dt;
        }

        if self.velocity_x.is_finite() && self.velocity_y.is_finite() {
            self.current_x += self.velocity_x * safe_dt;
            self.current_y += self.velocity_y * safe_dt;
        } else {
            self.current_x = target_x;
            self.current_y = target_y;
            self.velocity_x = 0.0;
            self.velocity_y = 0.0;
        }

        // 5. Linear mix blending
        let final_mix = (data.mix * self.mix).clamp(0.0, 1.0);
        bone.world_x = target_x + (self.current_x - target_x) * final_mix;
        bone.world_y = target_y + (self.current_y - target_y) * final_mix;
    }
}

/// Active Spine Skeleton instance with animated bones, slots, and skinning logic.
#[derive(Debug, Clone)]
pub struct Skeleton {
    pub data: Arc<SkeletonData>,
    pub bones: Vec<Bone>,
    pub slots: Vec<Slot>,
    pub physics_constraints: Vec<PhysicsConstraint>,
    pub draw_order: Vec<usize>,
    pub current_skin_name: Option<String>,
    pub flip_x: bool,
    pub flip_y: bool,
}

impl Skeleton {
    /// Create a new Skeleton from parsed `SkeletonData`.
    pub fn new(data: Arc<SkeletonData>) -> Self {
        let bones: Vec<Bone> = data.bones.iter().map(Bone::new).collect();
        let slots = data.slots.iter().map(Slot::new).collect();
        let draw_order = (0..data.slots.len()).collect();
        let current_skin_name = data.default_skin.clone();

        let default_bone = Bone {
            data_index: 0,
            name: String::new(),
            parent_index: None,
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            shear_x: 0.0,
            shear_y: 0.0,
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            world_x: 0.0,
            world_y: 0.0,
        };

        let physics_constraints = data
            .physics_constraints
            .iter()
            .map(|d| {
                let bone = bones
                    .get(d.bone_index)
                    .or_else(|| bones.first())
                    .unwrap_or(&default_bone);
                PhysicsConstraint::new(d, bone)
            })
            .collect();

        let mut skeleton = Self {
            data,
            bones,
            slots,
            physics_constraints,
            draw_order,
            current_skin_name,
            flip_x: false,
            flip_y: false,
        };

        skeleton.update_world_transform();
        skeleton
    }

    /// Reset all bones, slots, and draw order to the setup pose.
    pub fn set_to_setup_pose(&mut self) {
        for (i, b_data) in self.data.bones.iter().enumerate() {
            if let Some(b) = self.bones.get_mut(i) {
                b.x = b_data.x;
                b.y = b_data.y;
                b.rotation = b_data.rotation;
                b.scale_x = b_data.scale_x;
                b.scale_y = b_data.scale_y;
                b.shear_x = b_data.shear_x;
                b.shear_y = b_data.shear_y;
            }
        }
        for (i, s_data) in self.data.slots.iter().enumerate() {
            if let Some(s) = self.slots.get_mut(i) {
                s.color = s_data.color;
                s.current_attachment_name = s_data.attachment_name.clone();
            }
        }
        self.draw_order = (0..self.slots.len()).collect();
        self.update_world_transform();
        self.reset_physics();
    }

    /// Reset physics constraint states back to bone target positions.
    pub fn reset_physics(&mut self) {
        for (i, c_data) in self.data.physics_constraints.iter().enumerate() {
            if let Some(c) = self.physics_constraints.get_mut(i) {
                let parent = self
                    .bones
                    .get(c_data.bone_index)
                    .and_then(|b| b.parent_index)
                    .and_then(|pi| self.bones.get(pi));
                if let Some(b) = self.bones.get(c_data.bone_index) {
                    c.reset(b, parent);
                }
            }
        }
    }

    /// Update world transform for all bones in hierarchical order.
    pub fn update_world_transform(&mut self) {
        let count = self.bones.len();
        for i in 0..count {
            let parent_idx = self.bones[i].parent_index;
            let (left, right) = self.bones.split_at_mut(i);
            let bone = &mut right[0];
            let parent =
                parent_idx.and_then(|p_idx| if p_idx < i { Some(&left[p_idx]) } else { None });
            bone.update_world_transform(parent);
        }
    }

    /// Update world transforms and apply Spine 4.2+ physics simulation.
    pub fn update_with_physics(&mut self, dt: f32) {
        // Step 1: Forward kinematics base world transforms
        self.update_world_transform();

        if self.physics_constraints.is_empty() {
            return;
        }

        // Step 2: Evaluate physics constraints in data order
        let data = Arc::clone(&self.data);
        for (i, constraint_data) in data.physics_constraints.iter().enumerate() {
            let b_idx = constraint_data.bone_index;
            if b_idx >= self.bones.len() {
                continue;
            }

            let p_idx = self.bones[b_idx].parent_index;
            let parent_snapshot = p_idx.and_then(|pi| self.bones.get(pi).cloned());

            if let Some(constraint) = self.physics_constraints.get_mut(i) {
                if let Some(bone) = self.bones.get_mut(b_idx) {
                    constraint.update(bone, parent_snapshot.as_ref(), constraint_data, dt);
                }
            }

            // Step 3: Forward propagate modified transform to descendant bones
            for child_idx in (b_idx + 1)..self.bones.len() {
                if let Some(pi) = self.bones[child_idx].parent_index {
                    if (pi == b_idx || (pi > b_idx && self.is_descendant(child_idx, b_idx)))
                        && pi < child_idx
                    {
                        let (left, right) = self.bones.split_at_mut(child_idx);
                        let child_bone = &mut right[0];
                        let parent = Some(&left[pi]);
                        child_bone.update_world_transform(parent);
                    }
                }
            }
        }
    }

    fn is_descendant(&self, child_idx: usize, ancestor_idx: usize) -> bool {
        let mut curr = self.bones.get(child_idx).and_then(|b| b.parent_index);
        while let Some(pi) = curr {
            if pi == ancestor_idx {
                return true;
            }
            if pi >= child_idx {
                break;
            }
            curr = self.bones.get(pi).and_then(|b| b.parent_index);
        }
        false
    }

    /// Get current active attachment for a slot.
    pub fn get_attachment(&self, slot_idx: usize) -> Option<&Attachment> {
        let slot = self.slots.get(slot_idx)?;
        let att_name = slot.current_attachment_name.as_deref()?;
        self.data
            .find_attachment(self.current_skin_name.as_deref(), slot_idx, att_name)
    }

    /// Compute world vertices for a RegionAttachment quad.
    pub fn compute_region_vertices(
        &self,
        slot_idx: usize,
        region: &RegionAttachment,
    ) -> [SpriteVertex; 4] {
        let slot = &self.slots[slot_idx];
        let bone = &self.bones[slot.bone_index];

        // Combine slot color with attachment color
        let color = [
            slot.color[0] * region.color[0],
            slot.color[1] * region.color[1],
            slot.color[2] * region.color[2],
            slot.color[3] * region.color[3],
        ];

        let mut vertices = [SpriteVertex::new([0.0, 0.0], [0.0, 0.0], color); 4];

        for (i, v) in vertices.iter_mut().enumerate() {
            let lx = region.offset[i * 2];
            let ly = region.offset[i * 2 + 1];
            let mut pos = bone.local_to_world(lx, ly);
            if self.flip_x {
                pos[0] = -pos[0];
            }
            if self.flip_y {
                pos[1] = -pos[1];
            }
            *v = SpriteVertex::new(pos, region.uvs[i], color);
        }

        vertices
    }

    /// Compute world vertices and triangles for a MeshAttachment (static or weighted skinned).
    pub fn compute_mesh_vertices<'a>(
        &self,
        slot_idx: usize,
        mesh: &'a MeshAttachment,
    ) -> (Vec<SpriteVertex>, &'a [u32]) {
        let slot = &self.slots[slot_idx];
        let slot_bone = &self.bones[slot.bone_index];

        let color = [
            slot.color[0] * mesh.color[0],
            slot.color[1] * mesh.color[1],
            slot.color[2] * mesh.color[2],
            slot.color[3] * mesh.color[3],
        ];

        let vertex_count = mesh.uvs.len();
        let mut out_vertices = Vec::with_capacity(vertex_count);

        match &mesh.vertices {
            MeshVertices::Static(static_positions) => {
                for (i, &pos) in static_positions.iter().enumerate() {
                    let mut world_pos = slot_bone.local_to_world(pos[0], pos[1]);
                    if self.flip_x {
                        world_pos[0] = -world_pos[0];
                    }
                    if self.flip_y {
                        world_pos[1] = -world_pos[1];
                    }
                    let uv = mesh.uvs.get(i).copied().unwrap_or([0.0, 0.0]);
                    out_vertices.push(SpriteVertex::new(world_pos, uv, color));
                }
            }
            MeshVertices::Weighted(weighted_list) => {
                for (i, weights) in weighted_list.iter().enumerate() {
                    let mut wx = 0.0f32;
                    let mut wy = 0.0f32;

                    for w in weights {
                        if let Some(b) = self.bones.get(w.bone_index) {
                            let pt = b.local_to_world(w.local_pos[0], w.local_pos[1]);
                            wx += pt[0] * w.weight;
                            wy += pt[1] * w.weight;
                        }
                    }

                    if self.flip_x {
                        wx = -wx;
                    }
                    if self.flip_y {
                        wy = -wy;
                    }

                    let uv = mesh.uvs.get(i).copied().unwrap_or([0.0, 0.0]);
                    out_vertices.push(SpriteVertex::new([wx, wy], uv, color));
                }
            }
        }

        (out_vertices, &mesh.triangles)
    }

    /// Compute axis-aligned bounding box (AABB) of the current skeleton pose.
    pub fn compute_bounds(&self) -> QuadBounds {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;

        let mut has_points = false;

        for &slot_idx in &self.draw_order {
            if let Some(att) = self.get_attachment(slot_idx) {
                match att {
                    Attachment::Region(region) => {
                        let quad = self.compute_region_vertices(slot_idx, region);
                        for v in &quad {
                            min_x = min_x.min(v.position[0]);
                            min_y = min_y.min(v.position[1]);
                            max_x = max_x.max(v.position[0]);
                            max_y = max_y.max(v.position[1]);
                            has_points = true;
                        }
                    }
                    Attachment::Mesh(mesh) => {
                        let (verts, _) = self.compute_mesh_vertices(slot_idx, mesh);
                        for v in &verts {
                            min_x = min_x.min(v.position[0]);
                            min_y = min_y.min(v.position[1]);
                            max_x = max_x.max(v.position[0]);
                            max_y = max_y.max(v.position[1]);
                            has_points = true;
                        }
                    }
                    _ => {}
                }
            }
        }

        if !has_points {
            QuadBounds::new(0.0, 0.0, 1.0, 1.0)
        } else {
            QuadBounds::new(
                min_x,
                min_y,
                (max_x - min_x).max(1.0),
                (max_y - min_y).max(1.0),
            )
        }
    }
}

/// Controls timeline playback and pose interpolation onto a `Skeleton`.
#[derive(Debug, Clone)]
pub struct AnimationState {
    pub current_animation: Option<AnimationData>,
    pub time: f32,
    pub loop_animation: bool,
    pub time_scale: f32,
    pub is_playing: bool,
}

impl Default for AnimationState {
    fn default() -> Self {
        Self {
            current_animation: None,
            time: 0.0,
            loop_animation: true,
            time_scale: 1.0,
            is_playing: true,
        }
    }
}

impl AnimationState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the active animation.
    pub fn set_animation(&mut self, anim: AnimationData, loop_animation: bool) {
        self.current_animation = Some(anim);
        self.time = 0.0;
        self.loop_animation = loop_animation;
        self.is_playing = true;
    }

    /// Advance time by `delta_seconds` and update playback position.
    pub fn update(&mut self, delta_seconds: f32) {
        if !self.is_playing {
            return;
        }

        let Some(ref anim) = self.current_animation else {
            return;
        };

        if anim.duration <= 0.0 {
            return;
        }

        self.time += delta_seconds * self.time_scale;

        if self.loop_animation {
            self.time %= anim.duration;
        } else if self.time >= anim.duration {
            self.time = anim.duration;
            self.is_playing = false;
        }
    }

    /// Apply the evaluated pose at the current timestamp onto the target `Skeleton`.
    pub fn apply(&self, skeleton: &mut Skeleton) {
        let Some(ref anim) = self.current_animation else {
            return;
        };

        let time = self.time;

        for timeline in &anim.timelines {
            match timeline {
                Timeline::Rotate { bone_index, keys } => {
                    if let Some(bone) = skeleton.bones.get_mut(*bone_index) {
                        if let Some(angle) =
                            interpolate_scalar(keys, time, |k| k.time, |k| k.angle, |k| &k.curve)
                        {
                            bone.rotation = angle;
                        }
                    }
                }
                Timeline::Translate { bone_index, keys } => {
                    if let Some(bone) = skeleton.bones.get_mut(*bone_index) {
                        if let Some((x, y)) =
                            interpolate_vec2(keys, time, |k| k.time, |k| (k.x, k.y), |k| &k.curve)
                        {
                            bone.x = x;
                            bone.y = y;
                        }
                    }
                }
                Timeline::Scale { bone_index, keys } => {
                    if let Some(bone) = skeleton.bones.get_mut(*bone_index) {
                        if let Some((x, y)) =
                            interpolate_vec2(keys, time, |k| k.time, |k| (k.x, k.y), |k| &k.curve)
                        {
                            bone.scale_x = x;
                            bone.scale_y = y;
                        }
                    }
                }
                Timeline::Shear { bone_index, keys } => {
                    if let Some(bone) = skeleton.bones.get_mut(*bone_index) {
                        if let Some((x, y)) =
                            interpolate_vec2(keys, time, |k| k.time, |k| (k.x, k.y), |k| &k.curve)
                        {
                            bone.shear_x = x;
                            bone.shear_y = y;
                        }
                    }
                }
                Timeline::Color { slot_index, keys } => {
                    if let Some(slot) = skeleton.slots.get_mut(*slot_index) {
                        if let Some(c) = interpolate_color(keys, time) {
                            slot.color = c;
                        }
                    }
                }
                Timeline::Attachment { slot_index, keys } => {
                    if let Some(slot) = skeleton.slots.get_mut(*slot_index) {
                        if let Some(k) = keys.iter().rev().find(|k| k.time <= time) {
                            slot.current_attachment_name = k.attachment_name.clone();
                        }
                    }
                }
                Timeline::DrawOrder { keys } => {
                    if let Some(k) = keys.iter().rev().find(|k| k.time <= time) {
                        skeleton.draw_order = (0..skeleton.slots.len()).collect();
                        if !skeleton.draw_order.is_empty() {
                            let max_idx = (skeleton.draw_order.len() as i32 - 1).max(0);
                            for &(s_idx, offset) in &k.offsets {
                                let current_pos =
                                    skeleton.draw_order.iter().position(|&x| x == s_idx);
                                if let Some(pos) = current_pos {
                                    let new_pos = (pos as i32 + offset).clamp(0, max_idx) as usize;
                                    let item = skeleton.draw_order.remove(pos);
                                    skeleton.draw_order.insert(new_pos, item);
                                }
                            }
                        }
                    }
                }
                Timeline::PhysicsConstraint {
                    constraint_index,
                    keys,
                } => {
                    if let Some(c) = skeleton.physics_constraints.get_mut(*constraint_index) {
                        if let Some(k) = interpolate_physics_constraint(keys, time) {
                            c.mix = k.mix;
                            c.inertia = k.inertia;
                            c.strength = k.strength;
                            c.damping = k.damping;
                            c.wind = k.wind;
                            c.gravity = k.gravity;
                        }
                    }
                }
                _ => {}
            }
        }

        skeleton.update_world_transform();
    }
}

// Helpers for timeline keyframe interpolation
fn interpolate_scalar<K, FTime, FVal, FCurve>(
    keys: &[K],
    time: f32,
    get_time: FTime,
    get_val: FVal,
    get_curve: FCurve,
) -> Option<f32>
where
    FTime: Fn(&K) -> f32,
    FVal: Fn(&K) -> f32,
    FCurve: Fn(&K) -> &super::data::TimelineCurve,
{
    let first = keys.first()?;
    if time <= get_time(first) {
        return Some(get_val(first));
    }
    let last = keys.last()?;
    if time >= get_time(last) {
        return Some(get_val(last));
    }

    // Binary search for keyframe segment
    let idx = keys
        .partition_point(|k| get_time(k) <= time)
        .saturating_sub(1);
    let k0 = &keys[idx];
    let k1 = &keys[idx + 1];

    let t0 = get_time(k0);
    let t1 = get_time(k1);
    let v0 = get_val(k0);
    let v1 = get_val(k1);

    let progress = if (t1 - t0) > 0.0 {
        ((time - t0) / (t1 - t0)).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let curve = get_curve(k0);
    let factor = curve.interpolate(progress);

    Some(v0 + (v1 - v0) * factor)
}

fn interpolate_vec2<K, FTime, FVal, FCurve>(
    keys: &[K],
    time: f32,
    get_time: FTime,
    get_val: FVal,
    get_curve: FCurve,
) -> Option<(f32, f32)>
where
    FTime: Fn(&K) -> f32,
    FVal: Fn(&K) -> (f32, f32),
    FCurve: Fn(&K) -> &super::data::TimelineCurve,
{
    let first = keys.first()?;
    if time <= get_time(first) {
        return Some(get_val(first));
    }
    let last = keys.last()?;
    if time >= get_time(last) {
        return Some(get_val(last));
    }

    let idx = keys
        .partition_point(|k| get_time(k) <= time)
        .saturating_sub(1);
    let k0 = &keys[idx];
    let k1 = &keys[idx + 1];

    let t0 = get_time(k0);
    let t1 = get_time(k1);
    let (x0, y0) = get_val(k0);
    let (x1, y1) = get_val(k1);

    let progress = if (t1 - t0) > 0.0 {
        ((time - t0) / (t1 - t0)).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let curve = get_curve(k0);
    let (factor_x, factor_y) = curve.interpolate2(progress);

    Some((x0 + (x1 - x0) * factor_x, y0 + (y1 - y0) * factor_y))
}

fn interpolate_color(keys: &[super::data::ColorKey], time: f32) -> Option<[f32; 4]> {
    let first = keys.first()?;
    if time <= first.time {
        return Some(first.color);
    }
    let last = keys.last()?;
    if time >= last.time {
        return Some(last.color);
    }

    let idx = keys.partition_point(|k| k.time <= time).saturating_sub(1);
    let k0 = &keys[idx];
    let k1 = &keys[idx + 1];

    let progress = if (k1.time - k0.time) > 0.0 {
        ((time - k0.time) / (k1.time - k0.time)).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let factor = k0.curve.interpolate(progress);

    Some([
        k0.color[0] + (k1.color[0] - k0.color[0]) * factor,
        k0.color[1] + (k1.color[1] - k0.color[1]) * factor,
        k0.color[2] + (k1.color[2] - k0.color[2]) * factor,
        k0.color[3] + (k1.color[3] - k0.color[3]) * factor,
    ])
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct PhysicsKeyValues {
    mix: f32,
    inertia: f32,
    strength: f32,
    damping: f32,
    wind: f32,
    gravity: f32,
}

fn interpolate_physics_constraint(
    keys: &[super::data::PhysicsConstraintKey],
    time: f32,
) -> Option<PhysicsKeyValues> {
    let first = keys.first()?;
    if time <= first.time {
        return Some(PhysicsKeyValues {
            mix: first.mix,
            inertia: first.inertia,
            strength: first.strength,
            damping: first.damping,
            wind: first.wind,
            gravity: first.gravity,
        });
    }
    let last = keys.last()?;
    if time >= last.time {
        return Some(PhysicsKeyValues {
            mix: last.mix,
            inertia: last.inertia,
            strength: last.strength,
            damping: last.damping,
            wind: last.wind,
            gravity: last.gravity,
        });
    }

    let idx = keys.partition_point(|k| k.time <= time).saturating_sub(1);
    let k0 = &keys[idx];
    let k1 = &keys[idx + 1];

    let progress = if (k1.time - k0.time) > 0.0 {
        ((time - k0.time) / (k1.time - k0.time)).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let factor = k0.curve.interpolate(progress);

    Some(PhysicsKeyValues {
        mix: k0.mix + (k1.mix - k0.mix) * factor,
        inertia: k0.inertia + (k1.inertia - k0.inertia) * factor,
        strength: k0.strength + (k1.strength - k0.strength) * factor,
        damping: k0.damping + (k1.damping - k0.damping) * factor,
        wind: k0.wind + (k1.wind - k0.wind) * factor,
        gravity: k0.gravity + (k1.gravity - k0.gravity) * factor,
    })
}
