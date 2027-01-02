// wz-gui — 비동기 I/O 및 백그라운드 파싱.
//
// `docs/gui-architecture.md` §5: UI 스레드는 블로킹 I/O 를 하지 않는다.
// 워커 스레드가 결과를 채널로 보내고, UI 스레드는 `poll_load_result` 로
// 매 프레임 폴링한다.

use crate::state::{AppState, AvatarPartData, PetActionData, PetAnimationState};

fn apply_chair_metadata(state: &mut AppState, av: &wz_avatar::LoadedAvatar) {
    state.chair_type = av.chair_info.as_ref().and_then(|info| {
        info.custom_chair
            .as_ref()
            .map(|custom| match &custom.chair_type {
                wz_avatar::CustomChairType::ScaleAvatarChair => "ScaleAvatarChair".to_string(),
                wz_avatar::CustomChairType::Unsupported => "Unsupported".to_string(),
                wz_avatar::CustomChairType::Other(name) => name.clone(),
            })
    });
    state.chair_event_point = av
        .chair_info
        .as_ref()
        .and_then(|info| info.custom_chair.as_ref())
        .and_then(|custom| custom.event_point.as_ref())
        .map(|event| (event.index, event.point, event.term));
    state.chair_custom_fields = av
        .chair_info
        .as_ref()
        .and_then(|info| info.custom_chair.as_ref())
        .map(|custom| {
            custom
                .extra
                .iter()
                .take(64)
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        })
        .unwrap_or_default();
}

fn part_data(p: &wz_avatar::AvatarPart) -> AvatarPartData {
    AvatarPartData {
        slot: p.slot.clone(),
        width: p.width,
        height: p.height,
        rgba: p.rgba.clone(),
        position: (p.position.x, p.position.y),
        z_index: p.z_index,
    }
}

fn parse_potentials(input: &str) -> Vec<(i32, i32)> {
    input
        .split(',')
        .filter_map(|part| {
            let (code, level) = part.trim().split_once(':')?;
            Some((code.trim().parse().ok()?, level.trim().parse().ok()?))
        })
        .collect()
}

fn parse_equipment(input: &str) -> Vec<(String, i32)> {
    let mut equipment = Vec::new();
    for part in input.split(',') {
        let Some((slot, id)) = part.trim().split_once(':') else {
            continue;
        };
        if let Ok(id) = id.trim().parse::<i32>() {
            equipment.push((slot.trim().to_string(), id));
        }
    }
    equipment
}

fn load_action_frames(state: &mut AppState, data_root: &std::path::Path) {
    let (body_frames, delays) = wz_avatar::load_body_action_frames(
        data_root,
        state.avatar_body_skin,
        &state.body_action,
        16,
    );
    let equipment = parse_equipment(&state.avatar_equipment_input);
    let custom_origins = parse_custom_origins(&state.custom_origin_input);
    let mut item_frames = Vec::new();
    for (slot, item_id) in equipment {
        if matches!(slot.as_str(), "Chair" | "Taming" | "Effect") {
            continue;
        }
        // 장비 로드가 쓴 헤어·얼굴 믹스를 동작 프레임에도 건다.
        let mix = match slot.as_str() {
            "Hair" if state.hair_mix_enabled => {
                Some((state.hair_mix_color, state.hair_mix_opacity))
            }
            "Face" if state.face_mix_enabled => {
                Some((state.face_mix_color, state.face_mix_opacity))
            }
            _ => None,
        };
        let frames = wz_avatar::load_item_action_frames_mixed(
            data_root,
            &slot,
            item_id,
            &state.body_action,
            body_frames.len().max(1),
            &wz_avatar::ItemFrameStyle {
                mix,
                prism: state.avatar_part_prisms.get(&item_id),
                custom_origins: &custom_origins,
            },
        );
        if !frames.is_empty() {
            item_frames.push(frames);
        }
    }
    let count = body_frames
        .len()
        .max(item_frames.iter().map(|f| f.len()).max().unwrap_or(0));
    let mut combined = Vec::with_capacity(count);
    for i in 0..count {
        let mut frame = Vec::new();
        if !body_frames.is_empty() {
            frame.extend(body_frames[i % body_frames.len()].iter().cloned());
        }
        for frames in &item_frames {
            frame.extend(frames[i % frames.len()].iter().cloned());
        }
        combined.push(frame.into_iter().map(|p| part_data(&p)).collect());
    }
    state.action_frames = combined;
    state.action_delays = delays;
    state.body_frame_slots = state
        .action_frames
        .iter()
        .flat_map(|frame| frame.iter().map(|p| p.slot.clone()))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    state.action_frame = 0;
    state.action_last_time = 0.0;
    apply_action_frame(state);
}

/// 현재 action frame 의 body 파트를 교체한다.
pub fn apply_action_frame(state: &mut AppState) {
    if state.action_frames.is_empty() {
        return;
    }
    let idx = state.action_frame % state.action_frames.len();
    state
        .avatar_loaded_parts
        .retain(|part| !state.body_frame_slots.contains(&part.slot));
    state
        .avatar_loaded_parts
        .extend(state.action_frames[idx].iter().cloned());
}

/// body action 자동 재생 틱.
pub fn tick_action(state: &mut AppState, now: f64) -> bool {
    if !state.action_auto_play || state.action_frames.len() < 2 {
        return false;
    }
    let delay = state
        .action_delays
        .get(state.action_frame % state.action_delays.len().max(1))
        .copied()
        .unwrap_or(120)
        .max(20) as f64
        / 1000.0;
    if state.action_last_time <= 0.0 {
        state.action_last_time = now;
        return false;
    }
    if now - state.action_last_time < delay {
        return false;
    }
    state.action_last_time = now;
    state.action_frame = (state.action_frame + 1) % state.action_frames.len();
    apply_action_frame(state);
    true
}

// ── 파일 열기 ─────────────────────────────────────────────────────────

pub fn load_avatar_from_loader(state: &mut AppState) {
    let Some(data_root) = crate::async_io::canvas::find_data_root(None) else {
        state.avatar_status = "WZ_DATA_ROOT 를 설정하세요 (MapleStory Data 디렉터리)".into();
        return;
    };
    let char_wz = data_root.join("Character").join("Character.wz");
    match wz_avatar::load_from_character_wz_with_skin(&char_wz, state.avatar_body_skin) {
        Some(av) => {
            state.avatar_status = format!("로드: {} 파트", av.parts.len());
            state.avatar_loaded_parts = av.parts.iter().map(part_data).collect();
            if let Some(first) = av.parts.first() {
                state.avatar_image = Some((first.width, first.height, first.rgba.clone()));
            }
            state.effect_frames.clear();
            state.effect_delays.clear();
            state.effect_origins.clear();
            state.effect_origin = (0, 0);
            state.effect_last_time = 0.0;
            load_action_frames(state, &data_root);
            state.chair_frames.clear();
            state.chair_delays.clear();
            state.chair_frame = 0;
            state.chair_last_time = 0.0;
            state.chair_type = None;
            state.chair_event_point = None;
            state.chair_custom_fields.clear();
            state.pet_animations.clear();
            state.ring_frames.clear();
            state.ring_delays.clear();
            state.ring_frame = 0;
            state.ring_last_time = 0.0;
            state.chara_stats = None;
            render_loaded_avatar(state);
        }
        None => {
            state.avatar_status = "아바타 로드 실패".into();
        }
    }
}

// ── StringLinker 로드 ─────────────────────────────────────────────────

pub fn load_avatar_with_equipment_input(state: &mut AppState) {
    let input = state.avatar_equipment_input.clone();
    if input.trim().is_empty() {
        state.avatar_status = "장비 ID를 입력하세요 (예: Cap:1000000,Coat:1040000)".into();
        return;
    }
    let data_root = match state.data_root.clone() {
        Some(r) => r,
        None => {
            state.avatar_status = "data_root 가 설정되지 않았습니다".into();
            return;
        }
    };
    state.avatar_root = Some(data_root.clone());
    // 파싱: "Slot:ID,Slot:ID" 형식
    let mut equipment: Vec<(String, i32)> = Vec::new();
    for part in input.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let mut split = part.split(':');
        let slot = split.next().unwrap_or("").trim().to_string();
        let id_str = split.next().unwrap_or("").trim();
        if slot.is_empty() || id_str.is_empty() {
            continue;
        }
        if let Ok(id) = id_str.parse::<i32>() {
            equipment.push((slot, id));
        }
    }
    if equipment.is_empty() {
        state.avatar_status = "유효한 장비 ID가 없습니다".into();
        return;
    }
    match wz_avatar::load_avatar_with_equipment_and_mix(
        &data_root,
        state.avatar_body_skin,
        &equipment,
        &wz_avatar::MixOptions {
            hair: state
                .hair_mix_enabled
                .then_some((state.hair_mix_color, state.hair_mix_opacity)),
            face: state
                .face_mix_enabled
                .then_some((state.face_mix_color, state.face_mix_opacity)),
            effect_frame: state.effect_frame,
            custom_origins: parse_custom_origins(&state.custom_origin_input),
            body_action: Some(state.body_action.clone()),
            prisms: state.avatar_part_prisms.clone(),
            body_frame: Some(state.body_frame),
            android_item: state.android_item.trim().parse::<i32>().ok(),
            chair: wz_avatar::ChairUserData {
                level: Some(state.chair_level),
                score: Some(state.chair_score),
                vote: Some(state.chair_vote),
                bgm: (!state.chair_bgm.is_empty()).then(|| state.chair_bgm.clone()),
                pop: Some(state.chair_pop),
                time_minutes: Some(state.chair_time),
                showcase_items: state
                    .chair_showcase_input
                    .split(',')
                    .filter_map(|v| v.trim().parse::<i32>().ok())
                    .collect(),
                pet_items: state
                    .chair_pet_input
                    .split(',')
                    .filter_map(|v| v.trim().parse::<i32>().ok())
                    .collect(),
                pet_equip_items: state
                    .chair_pet_equip_input
                    .split(',')
                    .filter_map(|v| v.trim().parse::<i32>().ok())
                    .collect(),
                name: (!state.chair_name.is_empty()).then(|| state.chair_name.clone()),
                job: (!state.chair_job.is_empty()).then(|| state.chair_job.clone()),
                gender: (!state.chair_gender.is_empty()).then(|| state.chair_gender.clone()),
                guild: (!state.chair_guild.is_empty()).then(|| state.chair_guild.clone()),
            },
        },
    ) {
        Some(av) => {
            state.chara_stats = Some(wz_avatar::compute_character_stats(
                &data_root,
                &equipment,
                &wz_avatar::StatOptions {
                    potentials: parse_potentials(&state.chara_potentials_input),
                    ..Default::default()
                },
            ));
            state.avatar_status = format!("장비 로드: {} 파트", av.parts.len());
            state.avatar_loaded_parts = av.parts.iter().map(part_data).collect();
            if let Some(first) = av.parts.first() {
                state.avatar_image = Some((first.width, first.height, first.rgba.clone()));
            }
            state.effect_frames = av
                .effect_frames
                .iter()
                .map(|p| (p.width, p.height, p.rgba.clone()))
                .collect();
            state.effect_delays = av.effect_delays.clone();
            state.effect_origins = av.effect_origins.iter().map(|p| (p.x, p.y)).collect();
            state.effect_origin = state
                .effect_origins
                .get(state.effect_frame)
                .copied()
                .unwrap_or((0, 0));
            state.effect_last_time = 0.0;
            state.chair_frames = av
                .chair_frames
                .iter()
                .map(|frame| frame.iter().map(part_data).collect())
                .collect();
            state.chair_delays = av.chair_delays.clone();
            state.chair_frame = 0;
            state.chair_last_time = 0.0;
            apply_chair_metadata(state, &av);
            state.pet_animations = av
                .pet_animations
                .iter()
                .map(|pet| PetAnimationState {
                    actions: pet
                        .actions
                        .iter()
                        .map(|(name, action)| {
                            (
                                name.clone(),
                                PetActionData {
                                    frames: action
                                        .frames
                                        .iter()
                                        .map(|frame| frame.iter().map(part_data).collect())
                                        .collect(),
                                    delay_ms: action.delay_ms,
                                },
                            )
                        })
                        .collect(),
                    weights: pet.weights.clone(),
                    gap_min: pet.gap_min,
                    gap_max: pet.gap_max,
                    action: pet.default_action.clone(),
                    frame: 0,
                    last_time: 0.0,
                    next_action: 0.0,
                    rng: 0x9E37_79B9_7F4A_7C15 ^ (pet.slot as u64 + 1),
                })
                .collect();
            state.ring_frames = av
                .ring_frames
                .iter()
                .map(|frame| frame.iter().map(part_data).collect())
                .collect();
            state.ring_delays = av.ring_delays.clone();
            state.ring_frame = 0;
            state.ring_last_time = 0.0;
            apply_pet_frames(state);
            load_action_frames(state, &data_root);
            apply_ring_frame(state);
            render_loaded_avatar(state);
        }
        None => {
            clear_avatar(state);
            state.avatar_status = "장비 로드 실패".into();
        }
    }
}

/// 다 벗긴 캐릭터를 치운다. 움직이던 그림이 남아 다시 나오지 않게 읽은 것도 함께 지운다.
pub fn clear_avatar(state: &mut AppState) {
    state.avatar_loaded_parts.clear();
    state.action_frames.clear();
    state.effect_frames.clear();
    state.chair_frames.clear();
    state.pet_animations.clear();
    state.ring_frames.clear();
    state.avatar_rendered = None;
    state.avatar_status.clear();
}

pub fn render_loaded_avatar(state: &mut AppState) {
    if state.avatar_loaded_parts.is_empty() {
        state.avatar_status = "로드된 파트가 없습니다".into();
        return;
    }
    // 프리즘은 WZ 가 아니라 UI 가 공급한다 (C# `AvatarPart.PrismData` 와 동일).
    // 원본 파트는 보존하고, 렌더용 사본에만 색 변환을 적용한다.
    let prism = wz_avatar::PrismData {
        color_type: state.prism_color_type,
        hue: state.prism_hue,
        saturation: state.prism_saturation,
        brightness: state.prism_brightness,
        convert_pure_black: state.prism_convert_pure_black,
    };
    let apply_prism = state.prism_enabled && prism.is_valid();
    let parts: Vec<AvatarPartData> = state
        .avatar_loaded_parts
        .iter()
        .map(|p| {
            let mut rgba = p.rgba.clone();
            if apply_prism {
                wz_avatar::apply_prism_rgba8(&mut rgba, &prism, false);
            }
            AvatarPartData { rgba, ..p.clone() }
        })
        .collect();
    if let Some(first) = parts.first() {
        state.avatar_image = Some((first.width, first.height, first.rgba.clone()));
    }
    use wz_render::{
        atlas::AtlasShelfPacker, batch::SpriteBatch, camera::Camera2D, device::RenderContext,
    };
    let mut packer = AtlasShelfPacker::new(512, 512);
    let selected: Vec<usize> = if state.avatar_selected_slots.is_empty() {
        (0..parts.len()).collect()
    } else {
        state.avatar_selected_slots.iter().copied().collect()
    };
    let mut slots = Vec::new();
    for &i in &selected {
        if let Some(p) = parts.get(i) {
            if let Some(s) = packer.allocate_and_write(p.width, p.height, &p.rgba) {
                slots.push((p.clone(), s));
            }
        }
    }
    if slots.is_empty() {
        state.avatar_status = "선택된 파트가 없습니다".into();
        return;
    }

    // 파트의 최종 좌표를 합쳐 아바타를 중앙에 배치하고, 256x256 에 맞게 축소한다.
    let (rw, rh) = (256u32, 256u32);
    let effective_pos = |p: &AvatarPartData| -> (i32, i32) {
        if p.slot == "effect" {
            (-state.effect_origin.0, -state.effect_origin.1)
        } else {
            p.position
        }
    };
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    for (p, _) in &slots {
        let (x, y) = effective_pos(p);
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x + p.width as i32);
        max_y = max_y.max(y + p.height as i32);
    }
    let bbox_w = (max_x - min_x).max(1) as f32;
    let bbox_h = (max_y - min_y).max(1) as f32;
    let scale = (rw as f32 / bbox_w).min(rh as f32 / bbox_h).min(1.0);
    let off_x = (rw as f32 - bbox_w * scale) * 0.5 - min_x as f32 * scale;
    let off_y = (rh as f32 - bbox_h * scale) * 0.5 - min_y as f32 * scale;

    let mut rc = match RenderContext::new_headless() {
        Ok(r) => r,
        Err(e) => {
            state.avatar_status = format!("RC 실패: {e}");
            return;
        }
    };
    for page in packer.pages() {
        let _ = rc.create_texture(page.key, page.width, page.height, &page.pixels);
    }
    let mut batch = SpriteBatch::new();
    for (p, slot) in &slots {
        let (x, y) = effective_pos(p);
        batch.push_atlas_quad(
            slot.key,
            [
                off_x + x as f32 * scale,
                off_y + y as f32 * scale,
                p.width as f32 * scale,
                p.height as f32 * scale,
            ],
            p.z_index as f32,
            &slot.rect,
            (512, 512),
            [1.0, 1.0, 1.0, 1.0],
        );
    }
    batch.finish();
    let cam = Camera2D::new(rw as f32, rh as f32);
    let uniforms = cam.build_uniforms(0.0, 0.0);
    match rc.render_to_rgba(rw, rh, &batch, &uniforms, [0.08, 0.08, 0.12, 1.0]) {
        Ok(out) => {
            state.avatar_status = format!(
                "렌더 완료: {} 파트, {}x{}{}",
                slots.len(),
                rw,
                rh,
                if apply_prism { " (prism)" } else { "" }
            );
            state.avatar_rendered = Some((rw, rh, out));
        }
        Err(e) => {
            state.avatar_status = format!("렌더 실패: {e}");
        }
    }
}

/// `name:x,y;name2:x,y` 형식의 커스텀 오리진 입력을 파싱한다.
fn parse_custom_origins(input: &str) -> std::collections::BTreeMap<String, wz_avatar::Point> {
    let mut out = std::collections::BTreeMap::new();
    for part in input.split(';') {
        let Some((name, coords)) = part.split_once(':') else {
            continue;
        };
        let mut xy = coords.split(',');
        let (Some(x), Some(y)) = (xy.next(), xy.next()) else {
            continue;
        };
        if let (Ok(x), Ok(y)) = (x.trim().parse::<i32>(), y.trim().parse::<i32>()) {
            out.insert(name.trim().to_string(), wz_avatar::Point::new(x, y));
        }
    }
    out
}

fn next_pet_rand(seed: &mut u64) -> u64 {
    let mut x = *seed;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *seed = x;
    x
}

fn pet_gap_ms(pet: &mut PetAnimationState) -> u32 {
    let min = pet.gap_min.max(200);
    let max = pet.gap_max.max(min);
    if max > min {
        min + (next_pet_rand(&mut pet.rng) % (max - min + 1) as u64) as u32
    } else {
        min
    }
}

fn pick_pet_action(pet: &mut PetAnimationState) -> String {
    let total: i64 = pet.weights.iter().map(|(_, w)| (*w).max(0) as i64).sum();
    if total <= 0 {
        return pet.action.clone();
    }
    let mut pick = next_pet_rand(&mut pet.rng) % total as u64;
    for (name, weight) in &pet.weights {
        let weight = (*weight).max(0) as u64;
        if pick < weight {
            return name.clone();
        }
        pick -= weight;
    }
    pet.action.clone()
}

fn is_pet_slot(slot: &str) -> bool {
    slot.strip_prefix("pet")
        .and_then(|rest| rest.chars().next())
        .is_some_and(|c| c.is_ascii_digit())
}

/// 현재 펫 프레임을 아바타 파트 목록에 반영한다.
pub fn apply_pet_frames(state: &mut AppState) {
    let mut replacements = Vec::new();
    for pet in &state.pet_animations {
        let Some(action) = pet.actions.get(&pet.action) else {
            continue;
        };
        if action.frames.is_empty() {
            continue;
        }
        let idx = pet.frame % action.frames.len();
        replacements.extend(action.frames[idx].iter().cloned());
    }
    state
        .avatar_loaded_parts
        .retain(|part| !is_pet_slot(&part.slot));
    state.avatar_loaded_parts.extend(replacements);
}

/// 펫 애니메이션/랜덤 행동 틱. 변경됐으면 `true`.
pub fn tick_pets(state: &mut AppState, now: f64) -> bool {
    if !state.pet_auto_play || state.pet_animations.is_empty() {
        return false;
    }
    let mut changed = false;
    for pet in &mut state.pet_animations {
        if pet.action.is_empty() || !pet.actions.contains_key(&pet.action) {
            pet.action = pet.actions.keys().next().cloned().unwrap_or_default();
            pet.frame = 0;
        }
        if pet.next_action <= 0.0 {
            pet.next_action = now + pet_gap_ms(pet) as f64 / 1000.0;
            pet.last_time = now;
        }
        if let Some(action) = pet.actions.get(&pet.action) {
            if !action.frames.is_empty() {
                let delay = action.delay_ms.max(20) as f64 / 1000.0;
                if now - pet.last_time >= delay {
                    pet.last_time = now;
                    pet.frame = (pet.frame + 1) % action.frames.len();
                    changed = true;
                }
            }
        }
        if now >= pet.next_action {
            let next = pick_pet_action(pet);
            if pet.actions.contains_key(&next) && next != pet.action {
                pet.action = next;
                pet.frame = 0;
                pet.last_time = now;
                changed = true;
            }
            pet.next_action = now + pet_gap_ms(pet) as f64 / 1000.0;
        }
    }
    if changed {
        apply_pet_frames(state);
    }
    changed
}

pub fn apply_ring_frame(state: &mut AppState) {
    if state.ring_frames.is_empty() {
        return;
    }
    let idx = state.ring_frame % state.ring_frames.len();
    state
        .avatar_loaded_parts
        .retain(|part| !part.slot.starts_with("ring"));
    state
        .avatar_loaded_parts
        .extend(state.ring_frames[idx].iter().cloned());
}

pub fn tick_rings(state: &mut AppState, now: f64) -> bool {
    if !state.ring_auto_play || state.ring_frames.len() < 2 {
        return false;
    }
    let delay = state
        .ring_delays
        .get(state.ring_frame % state.ring_delays.len().max(1))
        .copied()
        .unwrap_or(120)
        .max(20) as f64
        / 1000.0;
    if state.ring_last_time <= 0.0 {
        state.ring_last_time = now;
        return false;
    }
    if now - state.ring_last_time < delay {
        return false;
    }
    state.ring_last_time = now;
    state.ring_frame = (state.ring_frame + 1) % state.ring_frames.len();
    apply_ring_frame(state);
    true
}

/// 체어 애니메이션 틱. 다음 프레임으로 넘어갔으면 `true`.
pub fn tick_chair(state: &mut AppState, now: f64) -> bool {
    if !state.chair_auto_play || state.chair_frames.is_empty() {
        return false;
    }
    let frame = state.chair_frame % state.chair_frames.len();
    let delay = state
        .chair_delays
        .get(frame)
        .copied()
        .unwrap_or(120)
        .max(20) as f64
        / 1000.0;
    if state.chair_last_time <= 0.0 {
        state.chair_last_time = now;
        return false;
    }
    if now - state.chair_last_time < delay {
        return false;
    }
    state.chair_last_time = now;
    state.chair_frame = (frame + 1) % state.chair_frames.len();
    apply_chair_frame(state);
    true
}

/// 현재 `chair_frame` 의 rolling house 파츠를 아바타 파트 목록에 반영한다.
pub fn apply_chair_frame(state: &mut AppState) {
    if state.chair_frames.is_empty() {
        return;
    }
    let idx = state.chair_frame % state.chair_frames.len();
    state.avatar_loaded_parts.retain(|p| {
        !p.slot.starts_with("rolling_part")
            && p.slot != "android_effect"
            && p.slot != "score_effect"
            && p.slot != "chair_effect2"
            && p.slot != "chair_eff0"
            && p.slot != "chair_eff1"
    });
    state
        .avatar_loaded_parts
        .extend(state.chair_frames[idx].iter().cloned());
}

/// Effect 자동 재생 틱. 다음 프레임으로 넘어갔으면 `true`.
pub fn tick_effect(state: &mut AppState, now: f64) -> bool {
    if !state.effect_auto_play || state.effect_frames.is_empty() {
        return false;
    }
    let frame = state.effect_frame % state.effect_frames.len();
    let delay = state
        .effect_delays
        .get(frame)
        .copied()
        .unwrap_or(200)
        .max(20) as f64
        / 1000.0;
    if state.effect_last_time <= 0.0 {
        state.effect_last_time = now;
        return false;
    }
    if now - state.effect_last_time < delay {
        return false;
    }
    state.effect_last_time = now;
    state.effect_frame = (frame + 1) % state.effect_frames.len();
    apply_effect_frame(state);
    true
}

/// 현재 `effect_frame` 의 RGBA/origin 을 파트 목록에 반영한다.
///
/// 자동 재생 틱과 수동 프레임 슬라이더가 같은 경로를 쓴다.
pub fn apply_effect_frame(state: &mut AppState) {
    let Some((w, h, rgba)) = state
        .effect_frames
        .get(state.effect_frame % state.effect_frames.len().max(1))
        .cloned()
    else {
        return;
    };
    state.effect_origin = state
        .effect_origins
        .get(state.effect_frame % state.effect_origins.len().max(1))
        .copied()
        .unwrap_or((0, 0));
    let origin = state.effect_origin;
    if let Some(part) = state
        .avatar_loaded_parts
        .iter_mut()
        .find(|p| p.slot == "effect")
    {
        part.width = w;
        part.height = h;
        part.rgba = rgba;
        part.position = (-origin.0, -origin.1);
    } else {
        state.avatar_loaded_parts.push(AvatarPartData {
            slot: "effect".into(),
            width: w,
            height: h,
            rgba,
            position: (-origin.0, -origin.1),
            z_index: 0,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_flip_chair_smoke() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let Some(av) =
            wz_avatar::load_avatar_with_equipment(&root, 2000, &[("Chair".to_string(), 3019313)])
        else {
            return;
        };
        let mut state = AppState {
            avatar_loaded_parts: av
                .parts
                .iter()
                .map(|p| AvatarPartData {
                    slot: p.slot.clone(),
                    width: p.width,
                    height: p.height,
                    rgba: p.rgba.clone(),
                    position: (p.position.x, p.position.y),
                    z_index: p.z_index,
                })
                .collect(),
            ..Default::default()
        };
        render_loaded_avatar(&mut state);
        if state.avatar_status.contains("RC 실패") {
            return; // GPU 가 없는 환경은 skip
        }
        assert!(
            state.avatar_rendered.is_some(),
            "render failed: {}",
            state.avatar_status
        );
    }

    #[test]
    fn render_rolling_house_chair_smoke() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let Some(av) =
            wz_avatar::load_avatar_with_equipment(&root, 2000, &[("Chair".to_string(), 3018010)])
        else {
            return;
        };
        assert!(
            av.parts.iter().any(|p| p.slot.starts_with("rolling_part")),
            "rolling house parts missing"
        );
        let mut state = AppState {
            avatar_loaded_parts: av.parts.iter().map(part_data).collect(),
            chair_frames: av
                .chair_frames
                .iter()
                .map(|frame| frame.iter().map(part_data).collect())
                .collect(),
            chair_delays: av.chair_delays.clone(),
            ..Default::default()
        };
        assert!(
            state.chair_frames.len() > 1,
            "expected multiple rolling house frames"
        );
        render_loaded_avatar(&mut state);
        if state.avatar_status.contains("RC 실패") {
            return;
        }
        assert!(
            state.avatar_rendered.is_some(),
            "render failed: {}",
            state.avatar_status
        );

        // 두 번째 프레임으로 교체해도 렌더가 유지되어야 한다.
        state.chair_frame = 1;
        apply_chair_frame(&mut state);
        render_loaded_avatar(&mut state);
        assert!(
            state.avatar_rendered.is_some(),
            "frame render failed: {}",
            state.avatar_status
        );
    }

    #[test]
    fn extracts_event_point_chair_metadata() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let Some(av) =
            wz_avatar::load_avatar_with_equipment(&root, 2000, &[("Chair".to_string(), 3018093)])
        else {
            return;
        };
        let mut state = AppState::default();
        apply_chair_metadata(&mut state, &av);
        assert_eq!(state.chair_type.as_deref(), Some("eventPointChair"));
        assert_eq!(state.chair_event_point, Some((1, 3, 10000)));
        assert!(state
            .chair_custom_fields
            .iter()
            .any(|(k, v)| k == "eventPointChair/index" && v == "1"));
    }

    #[test]
    fn render_android_chair_smoke() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let Some(av) =
            wz_avatar::load_avatar_with_equipment(&root, 2000, &[("Chair".to_string(), 3018020)])
        else {
            return;
        };
        assert!(av.chair_frames.len() > 1, "android chair frames missing");
        let mut state = AppState {
            avatar_loaded_parts: av.parts.iter().map(part_data).collect(),
            chair_frames: av
                .chair_frames
                .iter()
                .map(|frame| frame.iter().map(part_data).collect())
                .collect(),
            chair_delays: av.chair_delays.clone(),
            ..Default::default()
        };
        render_loaded_avatar(&mut state);
        if state.avatar_status.contains("RC 실패") {
            return;
        }
        assert!(
            state.avatar_rendered.is_some(),
            "render failed: {}",
            state.avatar_status
        );
    }

    #[test]
    fn apply_chair_frame_replaces_rolling_parts() {
        let body = AvatarPartData {
            slot: "body".into(),
            width: 1,
            height: 1,
            rgba: vec![1, 2, 3, 4],
            position: (0, 0),
            z_index: 0,
        };
        let rolling = |n: u8| AvatarPartData {
            slot: "rolling_part0".into(),
            width: 1,
            height: 1,
            rgba: vec![n, n, n, 255],
            position: (0, 0),
            z_index: 0,
        };
        let android = |n: u8| AvatarPartData {
            slot: "android_effect".into(),
            width: 1,
            height: 1,
            rgba: vec![n, n, n, 255],
            position: (0, 0),
            z_index: 0,
        };
        let effect = |n: u8| AvatarPartData {
            slot: "chair_effect2".into(),
            width: 1,
            height: 1,
            rgba: vec![n, n, n, 255],
            position: (0, 0),
            z_index: 0,
        };
        let mut state = AppState {
            avatar_loaded_parts: vec![body.clone(), rolling(1), android(1), effect(1)],
            chair_frames: vec![
                vec![rolling(1), android(1), effect(1)],
                vec![rolling(2), android(2), effect(2)],
            ],
            chair_frame: 1,
            ..Default::default()
        };
        apply_chair_frame(&mut state);
        assert_eq!(state.avatar_loaded_parts.len(), 4);
        assert!(state.avatar_loaded_parts.iter().any(|p| p.slot == "body"));
        let part = state
            .avatar_loaded_parts
            .iter()
            .find(|p| p.slot == "rolling_part0")
            .expect("rolling part");
        assert_eq!(part.rgba, vec![2, 2, 2, 255]);
        let android_part = state
            .avatar_loaded_parts
            .iter()
            .find(|p| p.slot == "android_effect")
            .expect("android part");
        assert_eq!(android_part.rgba, vec![2, 2, 2, 255]);
        let effect_part = state
            .avatar_loaded_parts
            .iter()
            .find(|p| p.slot == "chair_effect2")
            .expect("chair effect part");
        assert_eq!(effect_part.rgba, vec![2, 2, 2, 255]);
    }

    #[test]
    fn tick_chair_advances_after_delay() {
        let mut state = AppState {
            chair_frames: vec![vec![], vec![]],
            chair_delays: vec![100, 100],
            chair_auto_play: true,
            chair_last_time: 10.0,
            ..Default::default()
        };
        assert!(!tick_chair(&mut state, 10.05));
        assert_eq!(state.chair_frame, 0);
        assert!(tick_chair(&mut state, 10.2));
        assert_eq!(state.chair_frame, 1);
    }

    fn pet_part(color: u8) -> AvatarPartData {
        AvatarPartData {
            slot: "pet0_body".into(),
            width: 1,
            height: 1,
            rgba: vec![color, color, color, 255],
            position: (0, 0),
            z_index: 1,
        }
    }

    fn pet_action(color: u8, frames: usize, delay_ms: u32) -> PetActionData {
        PetActionData {
            frames: (0..frames).map(|_| vec![pet_part(color)]).collect(),
            delay_ms,
        }
    }

    fn body_part(color: u8) -> AvatarPartData {
        AvatarPartData {
            slot: "body".into(),
            width: 1,
            height: 1,
            rgba: vec![color, color, color, 255],
            position: (0, 0),
            z_index: 0,
        }
    }

    #[test]
    fn apply_action_frame_replaces_body_only() {
        let head = AvatarPartData {
            slot: "head".into(),
            width: 1,
            height: 1,
            rgba: vec![9, 9, 9, 255],
            position: (0, 0),
            z_index: 0,
        };
        let mut state = AppState {
            avatar_loaded_parts: vec![body_part(1), head],
            action_frames: vec![vec![body_part(1)], vec![body_part(2)]],
            body_frame_slots: vec!["body".into()],
            action_frame: 1,
            ..Default::default()
        };
        apply_action_frame(&mut state);
        assert_eq!(state.avatar_loaded_parts.len(), 2);
        assert!(state.avatar_loaded_parts.iter().any(|p| p.slot == "head"));
        let body = state
            .avatar_loaded_parts
            .iter()
            .find(|p| p.slot == "body")
            .expect("body");
        assert_eq!(body.rgba, vec![2, 2, 2, 255]);
    }

    #[test]
    fn ring_frame_replaces_ring_parts_and_ticks() {
        let part = |n: u8| AvatarPartData {
            slot: "ring1_0".into(),
            width: 1,
            height: 1,
            rgba: vec![n, n, n, 255],
            position: (0, 0),
            z_index: 0,
        };
        let mut state = AppState {
            avatar_loaded_parts: vec![part(1)],
            ring_frames: vec![vec![part(1)], vec![part(2)]],
            ring_delays: vec![120, 120],
            ring_frame: 1,
            ring_auto_play: true,
            ring_last_time: 0.0,
            ..Default::default()
        };
        apply_ring_frame(&mut state);
        assert_eq!(state.avatar_loaded_parts[0].rgba, vec![2, 2, 2, 255]);
        assert!(!tick_rings(&mut state, 0.1));
        assert!(tick_rings(&mut state, 0.3));
        assert_eq!(state.ring_frame, 0);
    }

    #[test]
    fn tick_action_advances_frame() {
        let mut state = AppState {
            action_frames: vec![vec![body_part(1)], vec![body_part(2)]],
            body_frame_slots: vec!["body".into()],
            action_auto_play: true,
            action_last_time: 0.0,
            ..Default::default()
        };
        assert!(!tick_action(&mut state, 0.1));
        assert!(tick_action(&mut state, 0.25));
        assert_eq!(state.action_frame, 1);
    }

    #[test]
    fn apply_pet_frames_replaces_only_pet_parts() {
        let body = AvatarPartData {
            slot: "body".into(),
            width: 1,
            height: 1,
            rgba: vec![9, 9, 9, 255],
            position: (0, 0),
            z_index: 0,
        };
        let mut state = AppState {
            avatar_loaded_parts: vec![body, pet_part(1)],
            pet_animations: vec![PetAnimationState {
                actions: std::collections::BTreeMap::from([(
                    "stand0".to_string(),
                    pet_action(2, 1, 20),
                )]),
                action: "stand0".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        apply_pet_frames(&mut state);
        assert!(state.avatar_loaded_parts.iter().any(|p| p.slot == "body"));
        let pet = state
            .avatar_loaded_parts
            .iter()
            .find(|p| p.slot == "pet0_body")
            .expect("pet part");
        assert_eq!(pet.rgba, vec![2, 2, 2, 255]);
    }

    #[test]
    fn tick_pets_advances_frame_and_switches_action() {
        let mut state = AppState {
            pet_animations: vec![PetAnimationState {
                actions: std::collections::BTreeMap::from([
                    ("stand0".to_string(), pet_action(1, 2, 20)),
                    ("chat".to_string(), pet_action(2, 1, 20)),
                ]),
                weights: vec![("chat".into(), 1)],
                gap_min: 200,
                gap_max: 200,
                action: "stand0".into(),
                frame: 0,
                last_time: 0.0,
                next_action: 0.0,
                rng: 1,
            }],
            pet_auto_play: true,
            ..Default::default()
        };
        assert!(!tick_pets(&mut state, 0.1));
        assert!(tick_pets(&mut state, 0.15));
        assert_eq!(state.pet_animations[0].frame, 1);
        assert!(tick_pets(&mut state, 0.31));
        assert_eq!(state.pet_animations[0].action, "chat");
    }

    #[test]
    fn apply_effect_frame_updates_origin_and_part() {
        let mut state = AppState {
            effect_frames: vec![(2, 2, vec![1; 16]), (3, 3, vec![2; 36])],
            effect_origins: vec![(5, 6), (-7, 8)],
            effect_frame: 1,
            ..Default::default()
        };

        apply_effect_frame(&mut state);

        assert_eq!(state.effect_origin, (-7, 8));
        let part = state
            .avatar_loaded_parts
            .iter()
            .find(|p| p.slot == "effect")
            .expect("effect part");
        assert_eq!((part.width, part.height), (3, 3));
        assert_eq!(part.rgba.len(), 36);
        assert_eq!(part.position, (7, -8));
    }
}
