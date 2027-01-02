// wz-gui — wz-render ↔ egui 브릿지.
//
// `docs/gui-architecture.md` §7: wgpu 타입이 panels/ 로 새지 않게 이 파일에 격리한다.

use crate::state::AppState;
use std::collections::HashMap;
use wz_render::atlas::AtlasShelfPacker;
use wz_render::batch::SpriteBatch;
use wz_render::{GpuKey, SpotLight};

fn argb_components(packed: u32) -> [f32; 4] {
    let b = (packed & 0xFF) as f32 / 255.0;
    let g = ((packed >> 8) & 0xFF) as f32 / 255.0;
    let r = ((packed >> 16) & 0xFF) as f32 / 255.0;
    let a = ((packed >> 24) & 0xFF) as f32 / 255.0;
    [r, g, b, a]
}

// 텍스처 열쇠 대역. 종류마다 1억(`BAND_SIZE`)씩 떼어 두어, 한 맵에 몹·리액터·포탈이 많아도 서로 겹치지
// 않는다. 아틀라스 페이지는 0, 배경(back)은 2 다. 대역 안 자리의 한도(프레임 1024 장 등)는 열쇠를 만드는
// 함수마다 적어 두고 디버그 빌드에서 확인한다. 한도를 넘으면 두 그림이 한 열쇠를 나눠 써 다른 그림이
// 그려진다.
/// 배경 이미지(`map_back_image`) 한 장.
const BACK_KEY: GpuKey = GpuKey(2);
const BACKGROUND_BAND: u32 = 100_000_000;
const REACTOR_BAND: u32 = 200_000_000;
const LIFE_BAND: u32 = 300_000_000;
const PORTAL_BAND: u32 = 400_000_000;
const SKILL_BAND: u32 = 500_000_000;
const ILLUMINANT_BAND: u32 = 600_000_000;
const WATER_BAND: u32 = 700_000_000;
/// 앞면 물이 쓰는 장면 캡처. 프레임마다 덮어쓴다.
const WATER_SCENE_KEY: GpuKey = GpuKey(800_000_000);
const PARTICLE_BAND: u32 = 900_000_000;
const LAYER_BAND: u32 = 1_000_000_000;
const BAND_SIZE: usize = 100_000_000;
/// 한 애니메이션의 프레임 수 한도.
const MAX_FRAMES: usize = 1024;

/// `band` 대역의 `offset` 자리. 자리가 대역을 넘으면 다음 종류의 열쇠와 겹친다.
fn band_key(band: u32, offset: usize) -> GpuKey {
    debug_assert!(
        offset < BAND_SIZE,
        "텍스처 열쇠가 대역을 넘는다: {band} + {offset}"
    );
    GpuKey(band + offset as u32)
}

/// 빛(`side` 0·1)마다 프레임 2048 장까지.
fn illuminant_key(view: usize, side: usize, frame: usize) -> GpuKey {
    debug_assert!(
        side < 2 && frame < 2048,
        "빛 열쇠 한도: side {side}, frame {frame}"
    );
    band_key(ILLUMINANT_BAND, view * 4096 + side * 2048 + frame)
}

fn skill_key(frame: usize) -> GpuKey {
    band_key(SKILL_BAND, frame)
}

/// 배경마다 프레임 `MAX_FRAMES` 장까지.
fn background_key(view: usize, frame: usize) -> GpuKey {
    debug_assert!(frame < MAX_FRAMES, "배경 프레임 한도: {frame}");
    band_key(BACKGROUND_BAND, view * MAX_FRAMES + frame)
}

fn particle_key(view: usize) -> GpuKey {
    band_key(PARTICLE_BAND, view)
}

fn draw_illuminants(batch: &mut SpriteBatch, state: &AppState) {
    for (i, view) in state.map_illuminants.iter().enumerate() {
        for (side, (x, y, animation)) in [
            (
                view.start.0 + view.size / 2,
                view.start.1 - view.size / 2,
                &view.start_anim,
            ),
            (
                view.end.0 + view.size / 2,
                view.end.1 - view.size / 2,
                &view.end_anim,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let frame_index = animation.frame_at(state.map_illuminant_time);
            let Some(frame) = animation.frames.get(frame_index) else {
                continue;
            };
            batch.push_quad(
                illuminant_key(i, side, frame_index),
                [
                    (x - frame.origin.0) as f32,
                    (y - frame.origin.1) as f32,
                    frame.width as f32,
                    frame.height as f32,
                ],
                3.0,
                [0.0, 0.0, 1.0, 1.0],
                [1.0, 1.0, 1.0, 1.0],
            );
        }
    }
}

fn draw_skill(batch: &mut SpriteBatch, state: &AppState) {
    let Some(skill) = &state.skill_view else {
        return;
    };
    let Some(frame) = skill.frame_at(state.skill_time) else {
        return;
    };
    let index = skill
        .frames
        .iter()
        .position(|f| std::ptr::eq(f, frame))
        .unwrap_or(0);
    let x = (skill.x - frame.origin.0) as f32;
    let y = (skill.y - frame.origin.1) as f32;
    let uv = if skill.flip {
        [1.0, 0.0, 0.0, 1.0]
    } else {
        [0.0, 0.0, 1.0, 1.0]
    };
    batch.push_quad(
        skill_key(index),
        [x, y, frame.width as f32, frame.height as f32],
        200.0 + skill.id as f32 * 0.000001,
        uv,
        [1.0, 1.0, 1.0, 1.0],
    );
}

/// 포탈마다 프레임 `MAX_FRAMES` 장까지.
fn portal_key(view: usize, frame: usize) -> GpuKey {
    debug_assert!(frame < MAX_FRAMES, "포탈 프레임 한도: {frame}");
    band_key(PORTAL_BAND, view * MAX_FRAMES + frame)
}

fn draw_portals(batch: &mut SpriteBatch, state: &AppState) {
    for (i, portal) in state.map_portals.iter().enumerate() {
        if portal.portal_type < 0 {
            continue;
        }
        let Some(frame) = portal.frame_at(state.map_portal_time) else {
            continue;
        };
        let frame_index = portal.animation.frame_at(state.map_portal_time);
        let x = (portal.x - frame.origin.0) as f32;
        let y = (portal.y - frame.origin.1) as f32;
        batch.push_quad(
            portal_key(i, frame_index),
            [x, y, frame.width as f32, frame.height as f32],
            5.0 + portal.id as f32 * 0.000001,
            [0.0, 0.0, 1.0, 1.0],
            [1.0, 1.0, 1.0, 1.0],
        );
    }
}

/// 몹·NPC 텍스처 열쇠. `slot` 은 `LifeView::draw_slot` 의 애니메이션 번호다(서기·걷기·맞기 등).
/// 몹·NPC 마다 동작(`slot`) 64 개, 동작마다 프레임 `MAX_FRAMES` 장까지. 한 맵에 1525 마리까지.
fn life_key(view: usize, slot: usize, frame: usize) -> GpuKey {
    debug_assert!(
        slot < 64 && frame < MAX_FRAMES,
        "몹 열쇠 한도: slot {slot}, frame {frame}"
    );
    band_key(LIFE_BAND, view * 65_536 + slot * MAX_FRAMES + frame)
}

/// 몹·NPC 마다, 그림을 올려 둔 몹의 번호. 같은 몹(같은 `npc`·`id`)은 그림이 같으므로 숨지 않은 첫
/// 마리의 그림을 함께 쓴다. 숨은 몹은 `None`.
fn life_texture_owners(state: &AppState) -> Vec<Option<usize>> {
    let mut first = HashMap::new();
    state
        .map_lifes
        .iter()
        .enumerate()
        .map(|(i, life)| (!life.hidden).then(|| *first.entry((life.npc, life.id)).or_insert(i)))
        .collect()
}

fn draw_lifes(batch: &mut SpriteBatch, state: &AppState) {
    let owners = life_texture_owners(state);
    for (i, life) in state.map_lifes.iter().enumerate() {
        let Some(owner) = owners[i] else {
            continue;
        };
        // 그리는 애니메이션(서기·걷기·맞기·죽기·쫓기·날기·공격)의 열쇠로 그린다. 예전에는 서기 그림만
        // 올리고 걷기 프레임 번호로 열쇠를 만들어, 다른 상태에서는 그림이 틀리거나 사라졌다.
        let Some((slot, frame_index)) = life.draw_slot(state.map_life_time) else {
            continue;
        };
        let Some(frame) = life
            .animation_at(slot)
            .and_then(|a| a.frames.get(frame_index))
        else {
            continue;
        };
        let x = life.position_x - frame.origin.0 as f32;
        let y = life.position_y - frame.origin.1 as f32;
        let uv = if life.flip {
            [1.0, 0.0, 0.0, 1.0]
        } else {
            [0.0, 0.0, 1.0, 1.0]
        };
        batch.push_quad(
            life_key(owner, slot, frame_index),
            [x, y, frame.width as f32, frame.height as f32],
            10.0 + life.index as f32 * 0.001,
            uv,
            [1.0, 1.0, 1.0, 1.0],
        );
    }
}

/// 맵 타일·오브젝트 레이어 텍스처 키.
fn layer_key(i: usize) -> GpuKey {
    band_key(LAYER_BAND, i)
}

/// 리액터마다 단계(`stage`) 32 개, 단계마다 프레임 `MAX_FRAMES` 장까지(맞았을 때 그림은 뒤쪽 절반).
fn reactor_key(view: usize, stage: usize, hit: bool, frame: usize) -> GpuKey {
    debug_assert!(
        stage < 32 && frame < MAX_FRAMES,
        "리액터 열쇠 한도: stage {stage}, frame {frame}"
    );
    let hit = if hit { 32_768 } else { 0 };
    band_key(
        REACTOR_BAND,
        view * 65_536 + hit + stage * MAX_FRAMES + frame,
    )
}

fn draw_reactors(batch: &mut SpriteBatch, state: &AppState) {
    for (i, view) in state.map_reactor_images.iter().enumerate() {
        let Some(draw) = view.draw_at(state.map_reactor_time) else {
            continue;
        };
        let animation = draw.animation;
        let frame_index = animation.frame_at(if draw.hit {
            (state.map_reactor_time - view.hit_started).max(0.0) * 1000.0
        } else {
            state.map_reactor_time * 1000.0
        });
        let stage_index = if draw.hit {
            view.hits
                .keys()
                .position(|k| Some(*k) == view.hit_stage)
                .unwrap_or(0)
        } else {
            view.stages
                .keys()
                .position(|k| *k == view.stage)
                .unwrap_or(0)
        };
        let frame = draw.frame;
        let x = (view.x - frame.origin.0) as f32;
        let y = (view.y - frame.origin.1) as f32;
        let uv = if view.flip {
            [1.0, 0.0, 0.0, 1.0]
        } else {
            [0.0, 0.0, 1.0, 1.0]
        };
        batch.push_quad(
            reactor_key(i, stage_index, draw.hit, frame_index),
            [x, y, frame.width as f32, frame.height as f32],
            view.index as f32 * 0.001,
            uv,
            [1.0, 1.0, 1.0, 1.0],
        );
    }
}

/// 물마다 프레임 1024 장, 프레임마다 그림 64 장까지. 대역 끝(`WATER_SCENE_KEY` 앞)까지 1525 개.
fn water_key(view: usize, frame: usize, texture: usize) -> GpuKey {
    debug_assert!(
        frame < MAX_FRAMES && texture < 64,
        "물 열쇠 한도: frame {frame}, texture {texture}"
    );
    band_key(WATER_BAND, view * 65_536 + frame * 64 + texture)
}

fn draw_water_layers(batch: &mut SpriteBatch, state: &AppState, front: bool) {
    let center = [state.camera.center.x, state.camera.center.y];
    for (i, water) in state.map_waters.iter().enumerate() {
        if water.background.front != front {
            continue;
        }
        let Some(frame) = water.frame_at(state.map_water_time) else {
            continue;
        };
        let Some((w, h, _)) = frame.textures.first() else {
            continue;
        };
        let frame_index = if water.frames.len() > 1 {
            water
                .frames
                .iter()
                .position(|f| std::ptr::eq(f, frame))
                .unwrap_or(0)
        } else {
            0
        };
        let pos = crate::background::background_position(
            &water.background,
            [*w as i32, *h as i32],
            center,
            state.map_water_time,
        );
        let tint = water.tint(state.map_water_time);
        let uv = if water.background.flip {
            [1.0, 0.0, 0.0, 1.0]
        } else {
            [0.0, 0.0, 1.0, 1.0]
        };
        batch.push_quad(
            water_key(i, frame_index, 0),
            [pos[0], pos[1], *w as f32, *h as f32],
            if front { 999.0 } else { -999.0 },
            uv,
            tint,
        );
    }
}

fn draw_background_layers(batch: &mut SpriteBatch, state: &AppState, front: bool) {
    let center = [state.camera.center.x, state.camera.center.y];
    let viewport = [state.viewport_size.0 as f32, state.viewport_size.1 as f32];
    let time = state.map_background_time;
    let viewport_i = [state.viewport_size.0 as i32, state.viewport_size.1 as i32];
    for (i, layer) in state.map_background_images.iter().enumerate() {
        let kind = if layer.front {
            wz_db::patch_visibility::RenderObjectType::Front
        } else {
            wz_db::patch_visibility::RenderObjectType::Back
        };
        if layer.front != front
            || layer.frames.is_empty()
            || !state.patch_visibility.is_visible(kind)
            || !crate::background::is_back_visible(layer, 0, viewport_i)
        {
            continue;
        }
        let frame = layer.frame_at(time);
        let Some((fw, fh, _)) = layer.frames.get(frame) else {
            continue;
        };
        let sprite = layer.sprite_size(frame);
        let position = crate::background::background_position(layer, sprite, center, time);
        let (cx, cy) = crate::background::effective_tile_size(layer);
        let camera_rect = crate::background::camera_world_rect(center, viewport, state.camera.zoom);
        let (l, t, r, b) = crate::background::tile_range(layer, position, camera_rect, sprite);
        let uv = if layer.flip {
            [1.0, 0.0, 0.0, 1.0]
        } else {
            [0.0, 0.0, 1.0, 1.0]
        };
        let color = [1.0, 1.0, 1.0, layer.alpha as f32 / 255.0];
        let key = background_key(i, frame);
        let z = if front { 1000.0 } else { -1000.0 + i as f32 };
        for ty in t..b {
            for tx in l..r {
                let x = position[0] + tx as f32 * cx as f32;
                let y = position[1] + ty as f32 * cy as f32;
                batch.push_quad(key, [x, y, *fw as f32, *fh as f32], z, uv, color);
            }
        }
    }
}

#[allow(clippy::chunks_exact_to_as_chunks)]
fn blend_water(dst: &mut [u8], src: &[u8]) {
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        let a = s[3] as u32;
        if a == 0 {
            continue;
        }
        let inv = 255 - a;
        for c in 0..3 {
            d[c] = ((s[c] as u32 * a + d[c] as u32 * inv) / 255) as u8;
        }
        d[3] = 255;
    }
}

/// 물 셰이더에 넘길 그림 열쇠. 뒷면 물 셰이더는 그림을 읽지 않으므로 그대로 둔다. 앞면 물은 첫 그림,
/// 둘째 그림, 장면 캡처(`WATER_SCENE_KEY`)를 읽는다. 첫 그림이 없으면(올리지 못한 그림) `None` 으로 그
/// 물을 건너뛰고, 둘째 그림이 없으면 첫 그림을 대신 쓴다.
fn water_pass_keys(
    kind: crate::water::WaterKind,
    keys: Vec<GpuKey>,
    has: impl Fn(GpuKey) -> bool,
) -> Option<Vec<GpuKey>> {
    match kind {
        crate::water::WaterKind::Back => Some(keys),
        crate::water::WaterKind::Front => {
            let first = keys.first().copied().filter(|key| has(*key))?;
            let second = keys
                .get(1)
                .copied()
                .filter(|key| has(*key))
                .unwrap_or(first);
            Some(vec![first, second, WATER_SCENE_KEY])
        }
    }
}

fn apply_water_shaders(
    rc: &mut wz_render::RenderContext,
    rgba: &mut [u8],
    width: u32,
    height: u32,
    state: &AppState,
    uniforms: &wz_render::SpriteUniformsGpu,
) -> Result<(), String> {
    let center = [state.camera.center.x, state.camera.center.y];
    let mut back: Option<Vec<u8>> = None;
    let mut front: Option<Vec<u8>> = None;
    let mut scene_uploaded = false;
    for (i, water) in state.map_waters.iter().enumerate() {
        let Some(frame) = water.frame_at(state.map_water_time) else {
            continue;
        };
        let Some((w, h, _)) = frame.textures.first() else {
            continue;
        };
        let frame_index = if water.frames.len() > 1 {
            water
                .frames
                .iter()
                .position(|f| std::ptr::eq(f, frame))
                .unwrap_or(0)
        } else {
            0
        };
        let sprite = water
            .background
            .frames
            .first()
            .map(|(w, h, _)| [*w as i32, *h as i32])
            .unwrap_or([0, 0]);
        let pos = crate::background::background_position(
            &water.background,
            sprite,
            center,
            state.map_water_time,
        );
        let keys: Vec<wz_render::GpuKey> = (0..frame.textures.len())
            .map(|t| water_key(i, frame_index, t))
            .collect();
        // 올리지 못한 물 그림은 그 셰이더가 읽을 때만 물을 건너뛰게 한다.
        let Some(keys) = water_pass_keys(water.kind, keys, |key| rc.has_texture(key)) else {
            continue;
        };
        let time = state.map_water_time as f32 / 1000.0;
        let (kind, bytes) = match water.kind {
            crate::water::WaterKind::Back => {
                let params = water.back_params.clone().unwrap_or_default();
                (
                    wz_render::shader::MaplePixelShader::WaterBack,
                    params.to_bytes(),
                )
            }
            crate::water::WaterKind::Front => {
                // 원본 waterFront 의 bg_tex 는 현재 장면 캡처를 사용한다. 앞면 물은 모두 같은 장면 캡처를 쓰므로 열쇠 하나를 프레임마다 그 자리에 덮어쓴다.
                // 캡처를 올리지 못하면(크기가 틀린 경우) 앞면 물만 건너뛴다.
                if !scene_uploaded {
                    if rc
                        .write_texture(WATER_SCENE_KEY, width, height, rgba)
                        .is_err()
                    {
                        continue;
                    }
                    scene_uploaded = true;
                }
                let mut params = water.front_params.clone().unwrap_or_default();
                params.vp = uniforms.vp;
                params.vp_inv = uniforms.vp_inv;
                params.resolution_time = [width as f32, height as f32, time, 0.02];
                (
                    wz_render::shader::MaplePixelShader::WaterFront,
                    params.to_bytes(),
                )
            }
        };
        // 뒷면 물 셰이더는 그림을 읽지 않는다. 앞면 물에 쓰는 그림은 위에서 확인했다. 여기서 나는
        // 실패는 장치 문제로 보고 돌려보낸다.
        let water_pixels = rc.render_water_to_rgba(
            width,
            height,
            kind,
            &bytes,
            &keys,
            [pos[0], pos[1], *w as f32, *h as f32],
            uniforms,
        )?;
        match water.kind {
            crate::water::WaterKind::Back => match &mut back {
                Some(existing) => blend_water(existing, &water_pixels),
                None => back = Some(water_pixels),
            },
            crate::water::WaterKind::Front => match &mut front {
                Some(existing) => blend_water(existing, &water_pixels),
                None => front = Some(water_pixels),
            },
        }
    }
    // 앞면 물이 없으면 장면 캡처(화면 크기 텍스처 한 장)를 들고 있지 않는다.
    if !scene_uploaded {
        rc.remove_texture(WATER_SCENE_KEY);
    }
    let composed = crate::compose::compose(rgba, back.as_deref(), front.as_deref());
    rgba.copy_from_slice(&composed);
    Ok(())
}

/// 맵을 그리는 렌더 장치와, 지금 올라 있는 그림의 바뀜 확인 값.
struct ViewportGpu {
    rc: wz_render::RenderContext,
    /// 묶음(`TextureGroup`)마다, 올려 둔 그림이 어느 상태의 몇 번째 그림인지(`viewport_owner`,
    /// 그 묶음의 세대 번호).
    assets: [Option<(u64, u64)>; 2],
    /// 묶음마다, 올려 둔 텍스처의 크기와 픽셀로 만든 값(`texture_signature`).
    uploaded: [HashMap<GpuKey, u64>; 2],
    /// 흰 점 하나만 든 아틀라스 페이지. 장치를 만들 때 한 번 올린다.
    atlas_key: GpuKey,
    atlas_uv: [f32; 4],
}

impl ViewportGpu {
    fn new() -> Option<Self> {
        let mut rc = wz_render::RenderContext::new_headless().ok()?;
        let mut packer = AtlasShelfPacker::new(64, 64);
        let slot = packer.allocate_and_write(1, 1, &[255, 255, 255, 255])?;
        for page in packer.pages() {
            rc.create_texture(page.key, page.width, page.height, &page.pixels)
                .ok()?;
        }
        Some(Self {
            rc,
            assets: [None, None],
            uploaded: [HashMap::new(), HashMap::new()],
            atlas_key: slot.key,
            atlas_uv: slot.rect.uv(64, 64),
        })
    }
}

/// 크기와 픽셀로 만든 텍스처 값. 같으면 다시 올리지 않는다.
fn texture_signature(width: u32, height: u32, pixels: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    width.hash(&mut hasher);
    height.hash(&mut hasher);
    pixels.hash(&mut hasher);
    hasher.finish()
}

/// 올려 둔 텍스처(`uploaded`)와 지금 상태의 그림을 견줘, 새로 올릴 열쇠와 버릴 열쇠, 그 뒤의 목록을
/// 돌려준다. 그림이 바뀐 것만 올리므로, 스킬 미리보기 하나만 바뀌면 맵 그림은 다시 올리지 않는다.
fn texture_changes(
    uploaded: &HashMap<GpuKey, u64>,
    state: &AppState,
    group: TextureGroup,
) -> (Vec<GpuKey>, Vec<GpuKey>, HashMap<GpuKey, u64>) {
    let mut next = HashMap::new();
    let mut upload = Vec::new();
    for_each_group_texture(state, group, |key, width, height, pixels| {
        let signature = texture_signature(width, height, pixels);
        if uploaded.get(&key) != Some(&signature) {
            upload.push(key);
        }
        let earlier = next.insert(key, signature);
        // 한 열쇠에 그림이 둘이면 나중 것만 남아 다른 그림이 그려진다(열쇠 대역을 넘친 경우).
        debug_assert!(earlier.is_none(), "텍스처 열쇠가 겹친다: {key:?}");
    });
    let removed = uploaded
        .keys()
        .filter(|key| !next.contains_key(key))
        .copied()
        .collect();
    (upload, removed, next)
}

/// `render_viewport_pixels` 의 결과.
enum ViewportPixels {
    /// 그린 픽셀과, 이번에 새로 올린 텍스처 수(시험이 다시 올리지 않는지 볼 때 읽는다).
    Rendered {
        rgba: Vec<u8>,
        #[cfg_attr(not(test), allow(dead_code))]
        uploads: usize,
    },
    /// 렌더 장치를 만들 수 없다(그래픽 드라이버가 없는 환경 등).
    NoDevice,
    /// 읽어 오기가 실패해 장치를 버렸다. 다음에 새로 만든다.
    DeviceDropped,
}

static VIEWPORT_GPU: std::sync::Mutex<Option<ViewportGpu>> = std::sync::Mutex::new(None);

/// 맵을 그릴 때 올리는 그림(텍스처)을 묶음 모두에서 하나씩 `visit` 에 넘긴다(시험용). 올리는 쪽은
/// 묶음마다 `for_each_group_texture` 를 쓴다.
#[cfg(test)]
fn for_each_viewport_texture(state: &AppState, mut visit: impl FnMut(GpuKey, u32, u32, &[u8])) {
    for group in TextureGroup::ALL {
        for_each_group_texture(state, group, &mut visit);
    }
}

/// 그림 묶음. 묶음마다 따로 바뀜을 살펴, 스킬 미리보기가 바뀌어도 맵 그림은 다시 보지 않는다.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TextureGroup {
    /// 맵을 열 때 함께 바뀌는 그림(`AppState::invalidate_viewport_assets`).
    Map,
    /// 인스펙터의 스킬 미리보기(`AppState::invalidate_viewport_skill`).
    Skill,
}

impl TextureGroup {
    const ALL: [TextureGroup; 2] = [TextureGroup::Map, TextureGroup::Skill];

    fn index(self) -> usize {
        self as usize
    }

    /// 이 묶음을 마지막으로 바꾼 세대 번호.
    fn generation(self, state: &AppState) -> u64 {
        match self {
            TextureGroup::Map => state.viewport_assets_generation,
            TextureGroup::Skill => state.viewport_skill_generation,
        }
    }
}

/// `group` 묶음의 그림(텍스처)을 하나씩 `visit` 에 넘긴다. 그림은 묶음의 세대 번호가 바뀔 때만 살펴
/// 올리므로, 그림 버퍼는 제자리에서 고치지 않고 갈아 끼운 뒤 `AppState::invalidate_viewport_assets`
/// (스킬은 `invalidate_viewport_skill`)를 부른다. 새 그림 종류를 그리기에 더하면 여기에도 더한다(없는
/// 열쇠는 오류 없이 안 그려진다).
fn for_each_group_texture(
    state: &AppState,
    group: TextureGroup,
    mut visit: impl FnMut(GpuKey, u32, u32, &[u8]),
) {
    if group == TextureGroup::Skill {
        if let Some(skill) = &state.skill_view {
            for (f, frame) in skill.frames.iter().enumerate() {
                visit(skill_key(f), frame.width, frame.height, &frame.rgba);
            }
        }
        return;
    }
    if let Some((bw, bh, bpx)) = &state.map_back_image {
        visit(BACK_KEY, *bw, *bh, bpx);
    }
    for (i, layer) in state.map_layer_images.iter().enumerate() {
        visit(layer_key(i), layer.width, layer.height, &layer.rgba);
    }
    for (i, view) in state.map_reactor_images.iter().enumerate() {
        for (si, (_, animation)) in view.stages.iter().enumerate() {
            for (f, frame) in animation.frames.iter().enumerate() {
                visit(
                    reactor_key(i, si, false, f),
                    frame.width,
                    frame.height,
                    &frame.rgba,
                );
            }
        }
        for (si, (_, animation)) in view.hits.iter().enumerate() {
            for (f, frame) in animation.frames.iter().enumerate() {
                visit(
                    reactor_key(i, si, true, f),
                    frame.width,
                    frame.height,
                    &frame.rgba,
                );
            }
        }
    }
    for (i, layer) in state.map_background_images.iter().enumerate() {
        for (f, (fw, fh, fpx)) in layer.frames.iter().enumerate() {
            visit(background_key(i, f), *fw, *fh, fpx);
        }
    }
    for (i, water) in state.map_waters.iter().enumerate() {
        for (f, frame) in water.frames.iter().enumerate() {
            for (t, (w, h, rgba)) in frame.textures.iter().enumerate() {
                visit(water_key(i, f, t), *w, *h, rgba);
            }
        }
    }
    // 숨은 몹·NPC 는 그리지 않으므로 올리지 않고(`hidden` 은 맵을 읽을 때 정해진다), 같은 몹 여러
    // 마리는 첫 마리의 그림만 올린다(`life_texture_owners`).
    let owners = life_texture_owners(state);
    for (i, life) in state
        .map_lifes
        .iter()
        .enumerate()
        .filter(|(i, _)| owners[*i] == Some(*i))
    {
        for (slot, animation) in life.animations() {
            for (f, frame) in animation.frames.iter().enumerate() {
                visit(life_key(i, slot, f), frame.width, frame.height, &frame.rgba);
            }
        }
    }
    for (i, portal) in state.map_portals.iter().enumerate() {
        for (f, frame) in portal.animation.frames.iter().enumerate() {
            visit(portal_key(i, f), frame.width, frame.height, &frame.rgba);
        }
    }
    for (i, view) in state.map_illuminants.iter().enumerate() {
        for (f, frame) in view.start_anim.frames.iter().enumerate() {
            visit(
                illuminant_key(i, 0, f),
                frame.width,
                frame.height,
                &frame.rgba,
            );
        }
        for (f, frame) in view.end_anim.frames.iter().enumerate() {
            visit(
                illuminant_key(i, 1, f),
                frame.width,
                frame.height,
                &frame.rgba,
            );
        }
    }
    for (i, layer) in state.map_particle_layers.iter().enumerate() {
        let (pw, ph, ppx) = &layer.texture;
        visit(particle_key(i), *pw, *ph, ppx);
    }
}

/// 맵 데이터가 바뀌었을 때만 레이어 쿼드를 재구축한다 (캐시).
fn refresh_cached_layers(state: &mut AppState) {
    if state.viewport_map_dirty {
        state.viewport_map_dirty = false;
        state.viewport_cached_layers.clear();
        state.viewport_cached_has_back = false;
        if state.map_back_image.is_some()
            || !state.map_layer_images.is_empty()
            || !state.map_background_images.is_empty()
        {
            state.viewport_cached_has_back = state.map_back_image.is_some();
            // back (non-front): z = -1000
            if state.map_back_image.is_some() && state.map_background_images.is_empty() {
                state
                    .viewport_cached_layers
                    .push((BACK_KEY, [0.0, 0.0, 0.0, 0.0], -1000.0));
            }
            // 오브젝트·타일: 이미 `layer_order` 순서다. z 는 -500 부터 그 순서대로 조금씩 올린다.
            for (i, layer) in state.map_layer_images.iter().enumerate() {
                state.viewport_cached_layers.push((
                    layer_key(i),
                    [
                        layer.x as f32,
                        layer.y as f32,
                        layer.width as f32,
                        layer.height as f32,
                    ],
                    -500.0 + i as f32 * 1e-3,
                ));
            }
        }
    }
}

/// 지금 상태의 맵을 그릴 스프라이트 묶음. `viewport_cached_layers` 는 미리 만들어 둔다. 텍스처는
/// `for_each_group_texture` 가 묶음마다 올린 것과 아틀라스(`atlas_key`)만 쓴다.
fn viewport_batch(state: &AppState, atlas_key: GpuKey, atlas_uv: [f32; 4]) -> SpriteBatch {
    let mut batch = SpriteBatch::new();
    if !state.viewport_cached_layers.is_empty()
        || state.viewport_cached_has_back
        || !state.map_background_images.is_empty()
        || !state.map_waters.is_empty()
        || !state.map_reactor_images.is_empty()
        || !state.map_lifes.is_empty()
        || !state.map_portals.is_empty()
        || state.skill_view.is_some()
        || !state.map_illuminants.is_empty()
    {
        draw_water_layers(&mut batch, state, false);
        draw_background_layers(&mut batch, state, false);
        // 캐시된 레이어는 `refresh_cached_layers` 가 z 가 커지는 순서(배경 -1000, 그다음 레이어
        // 순서)로 만들어 두므로 그대로 넣는다.
        for (key, rect, z) in &state.viewport_cached_layers {
            if *key == BACK_KEY {
                if let Some((bw, bh, _)) = &state.map_back_image {
                    batch.push_quad(
                        *key,
                        [0.0, 0.0, *bw as f32, *bh as f32],
                        *z,
                        [0.0, 0.0, 1.0, 1.0],
                        [1.0, 1.0, 1.0, 1.0],
                    );
                }
            } else {
                batch.push_quad(*key, *rect, *z, [0.0, 0.0, 1.0, 1.0], [1.0, 1.0, 1.0, 1.0]);
            }
        }
    } else if state.map_back_image.is_none()
        && state.map_layer_images.is_empty()
        && state.map_reactor_images.is_empty()
        && state.map_background_images.is_empty()
        && state.map_waters.is_empty()
    {
        // 그리드 폴백
        for gx in -2..=2i32 {
            for gy in -2..=2i32 {
                let color = [
                    0.3 + (gx as f32 + 2.0) * 0.12,
                    0.3 + (gy as f32 + 2.0) * 0.12,
                    0.6,
                    1.0,
                ];
                let x = gx as f32 * 40.0 - 20.0;
                let y = gy as f32 * 40.0 - 20.0;
                batch.push_quad(atlas_key, [x, y, 36.0, 36.0], 0.0, atlas_uv, color);
            }
        }
        draw_background_layers(&mut batch, state, true);
        draw_water_layers(&mut batch, state, true);
    }
    draw_lifes(&mut batch, state);
    draw_portals(&mut batch, state);
    draw_illuminants(&mut batch, state);
    draw_skill(&mut batch, state);
    draw_reactors(&mut batch, state);
    // map particles: 원본 ParticleSystem.Draw 와 같은 계산.
    // 시뮬레이션 상태가 준비되면 실제 적분 결과를, 아니면 기존 정적
    // 샘플링으로 폴백한다.
    if !state.map_particle_layers.is_empty() {
        let center = [state.camera.center.x, state.camera.center.y];
        let time = state.map_particle_time;
        let use_sim = state.map_particle_sims.len() == state.map_particle_layers.len();
        for (i, layer) in state.map_particle_layers.iter().enumerate() {
            let blend = crate::particles::blend_mode(&layer.desc);
            let z = 100.0 + layer.z as f32;
            let sprites = if use_sim {
                state.map_particle_sims[i].sprites(layer, center)
            } else {
                crate::particles::sample_layer(layer, time, center)
            };
            for sprite in sprites {
                crate::particles::append_sprite(&mut batch, particle_key(i), &sprite, z, blend);
            }
        }
    }
    // map light: 원본 LightRenderer.DrawSpotLight 와 동일한 가산 메시.
    if let Some(light) = state.current_map.as_ref().and_then(|m| m.light.as_ref()) {
        for l in &light.lights {
            SpotLight {
                pos: [l.x as f32, l.y as f32],
                inner_radius: l.inner_radius as f32,
                outer_radius: l.outer_radius as f32,
                inner_angle: l.inner_angle as f32,
                outer_angle: l.outer_angle as f32,
                color: argb_components(l.color),
            }
            .append(&mut batch, atlas_key, 2000.0);
        }
    }
    batch.finish();
    batch
}

/// 지금 상태의 맵을 `viewport_size` 크기로 그려 RGBA 픽셀을 돌려준다.
fn render_viewport_pixels(state: &mut AppState) -> ViewportPixels {
    let (w, h) = state.viewport_size;
    // 렌더 장치는 프로세스에 하나만 만들어 계속 쓰고, 맵 그림은 바뀌었을 때만 다시 올린다. 예전에는
    // 그릴 때마다 장치를 새로 만들고 맵의 그림을 모두 다시 올려서, 오브젝트가 많은 맵은 한 프레임에
    // 1~2초씩 걸렸다(Windows 확인). 장치를 잠가 두고 쓰므로 여러 스레드(병렬 시험)가 동시에 소프트웨어
    // 렌더 장치를 만들거나 쓰지 않는다.
    let mut device = match VIEWPORT_GPU.lock() {
        Ok(device) => device,
        // 다른 스레드가 그리다 패닉했으면 장치가 어떤 상태인지 모르므로 버리고 새로 만든다.
        Err(poisoned) => {
            let mut device = poisoned.into_inner();
            *device = None;
            VIEWPORT_GPU.clear_poison();
            device
        }
    };
    if device.is_none() {
        let Some(gpu) = ViewportGpu::new() else {
            return ViewportPixels::NoDevice;
        };
        *device = Some(gpu);
    }
    let Some(gpu) = device.as_mut() else {
        return ViewportPixels::NoDevice;
    };
    let mut uploads = 0;
    for group in TextureGroup::ALL {
        let g = group.index();
        let assets = (state.viewport_owner, group.generation(state));
        if gpu.assets[g] == Some(assets) {
            continue;
        }
        let (upload, removed, mut next) = texture_changes(&gpu.uploaded[g], state, group);
        for key in removed {
            gpu.rc.remove_texture(key);
        }
        let mut failed = Vec::new();
        if !upload.is_empty() {
            let upload: std::collections::HashSet<GpuKey> = upload.into_iter().collect();
            for_each_group_texture(state, group, |key, width, height, pixels| {
                if upload.contains(&key) {
                    match gpu.rc.create_texture(key, width, height, pixels) {
                        Ok(()) => uploads += 1,
                        Err(_) => failed.push(key),
                    }
                }
            });
        }
        // 올리지 못한 그림(크기가 틀린 그림 등)은 목록에서 빼, 그림이 다시 바뀔 때 또 시도한다. 같은
        // 열쇠에 남은 예전 그림(이전 맵의 것)도 버려, 엉뚱한 그림 대신 아무것도 그리지 않는다.
        for key in failed {
            next.remove(&key);
            gpu.rc.remove_texture(key);
        }
        gpu.uploaded[g] = next;
        gpu.assets[g] = Some(assets);
        // 맵 그림이 바뀌면 레이어 쿼드도 다시 만든다. 타일·오브젝트는 맵을 연 뒤 워커에서 늦게 온다.
        if group == TextureGroup::Map {
            state.viewport_map_dirty = true;
        }
    }
    let (atlas_key, atlas_uv) = (gpu.atlas_key, gpu.atlas_uv);
    let rc = &mut gpu.rc;

    refresh_cached_layers(state);

    let batch = viewport_batch(state, atlas_key, atlas_uv);

    let uniforms = state.camera.build_uniforms(0.0, 0.0);
    let clear = if state.map_waters.is_empty() {
        [0.08, 0.08, 0.12, 1.0]
    } else {
        [0.08, 0.08, 0.12, 0.0]
    };
    let result = rc
        .render_to_rgba(w, h, &batch, &uniforms, clear)
        .and_then(|mut rgba| {
            apply_water_shaders(rc, &mut rgba, w, h, state, &uniforms)?;
            Ok(rgba)
        });
    #[cfg(test)]
    let result = if std::mem::take(&mut state.viewport_fail_next_readback) {
        Err("시험이 실패시킨 읽어 오기".to_owned())
    } else {
        result
    };
    match result {
        Ok(rgba) => ViewportPixels::Rendered { rgba, uploads },
        Err(_) => {
            // 그리기나 읽어 오기(물 그리기 포함)가 실패하면 장치를 잃었을 수 있다(드라이버 재시작 등).
            // 장치를 버려, 다음에 새로 만들고 그림을 다시 올리게 한다. 다시 그리기는 부르는 쪽이
            // 요청한다.
            *device = None;
            ViewportPixels::DeviceDropped
        }
    }
}

pub fn render_viewport(ui: &mut egui::Ui, state: &mut AppState) {
    // 렌더 장치 복구를 기다리는 동안에는 애니메이션이 다음 프레임을 부르지 않는다. 그려도 그림이
    // 바뀌지 않으므로, 기다림이 끝날 때의 다시 그리기(`request_repaint_after`)만 둔다.
    let parked = {
        let now = ui.input(|i| i.time);
        state.viewport_retry_at.is_some_and(|at| now < at)
    };
    let repaint = |ui: &egui::Ui| {
        if !parked {
            ui.ctx().request_repaint();
        }
    };
    let animated_background = state
        .map_background_images
        .iter()
        .any(|l| l.frames.len() > 1 || l.tile_mode != 0);
    if animated_background {
        let now = ui.input(|i| i.time);
        if state.map_background_last > 0.0 {
            state.map_background_time += (now - state.map_background_last).clamp(0.0, 0.1);
        }
        state.map_background_last = now;
        state.viewport_dirty = true;
        repaint(ui);
    }
    if let Some(skill) = &state.skill_view {
        if skill.frames.len() > 1 {
            let now = ui.input(|i| i.time);
            if state.skill_last > 0.0 {
                state.skill_time += (now - state.skill_last).clamp(0.0, 0.1);
            }
            state.skill_last = now;
            state.viewport_dirty = true;
            repaint(ui);
        }
    }
    let water_animating = state
        .map_waters
        .iter()
        .any(|w| w.frames.len() > 1 || w.kind == crate::water::WaterKind::Front);
    if water_animating {
        let now = ui.input(|i| i.time);
        if state.map_water_last > 0.0 {
            state.map_water_time += (now - state.map_water_last).clamp(0.0, 0.1);
        }
        state.map_water_last = now;
        state.viewport_dirty = true;
        repaint(ui);
    }
    let life_animating = state.map_lifes.iter().any(|l| {
        l.state != crate::life::LifeState::Alive
            || l.animation.frames.len() > 1
            || l.walk.frames.len() > 1
            || l.hit.frames.len() > 1
            || l.die.frames.len() > 1
            || (!l.npc && !l.hidden && l.rx1 > l.rx0)
    });
    if life_animating {
        let now = ui.input(|i| i.time);
        let dt = if state.map_life_last > 0.0 {
            (now - state.map_life_last).clamp(0.0, 0.1)
        } else {
            0.0
        };
        state.map_life_time += dt;
        state.map_life_last = now;
        // 발판 표는 빌려 쓴다. 무거운 맵에서 프레임마다 표 전체를 복제하면 그만큼 느려진다.
        let no_footholds = std::collections::HashMap::new();
        let footholds = state
            .current_map
            .as_ref()
            .map_or(&no_footholds, |m| &m.footholds_by_id);
        let target = [state.camera.center.x, state.camera.center.y];
        for life in &mut state.map_lifes {
            life.tick(dt, state.map_life_time, footholds, target);
        }
        state.viewport_dirty = true;
        repaint(ui);
    }
    let illuminant_animating = state
        .map_illuminants
        .iter()
        .any(|v| v.start_anim.frames.len() > 1 || v.end_anim.frames.len() > 1);
    if illuminant_animating {
        let now = ui.input(|i| i.time);
        if state.map_illuminant_last > 0.0 {
            state.map_illuminant_time += (now - state.map_illuminant_last).clamp(0.0, 0.1);
        }
        state.map_illuminant_last = now;
        state.viewport_dirty = true;
        repaint(ui);
    }
    let portal_animating = state
        .map_portals
        .iter()
        .any(|p| p.animation.frames.len() > 1);
    if portal_animating {
        let now = ui.input(|i| i.time);
        if state.map_portal_last > 0.0 {
            state.map_portal_time += (now - state.map_portal_last).clamp(0.0, 0.1);
        }
        state.map_portal_last = now;
        state.viewport_dirty = true;
        repaint(ui);
    }
    let reactor_animating = state.map_reactor_images.iter().any(|v| {
        v.hit_stage.is_some()
            || v.stages.values().any(|a| a.frames.len() > 1)
            || v.hits.values().any(|a| a.frames.len() > 1)
    });
    if reactor_animating {
        let now = ui.input(|i| i.time);
        if state.map_reactor_last > 0.0 {
            state.map_reactor_time += (now - state.map_reactor_last).clamp(0.0, 0.1);
        }
        state.map_reactor_last = now;
        for view in &mut state.map_reactor_images {
            view.tick(state.map_reactor_time);
        }
        state.viewport_dirty = true;
        repaint(ui);
    }
    if !state.map_particle_layers.is_empty() {
        let now = ui.input(|i| i.time);
        let mut dt = 0.0;
        if state.map_particle_last > 0.0 {
            dt = (now - state.map_particle_last).clamp(0.0, 0.1);
            state.map_particle_time += dt;
        }
        state.map_particle_last = now;
        // 원본 `ParticleSystem.Update(elapsed)` 를 프레임마다 전진시킨다.
        if state.map_particle_sims.len() != state.map_particle_layers.len() {
            let sims = state
                .map_particle_layers
                .iter()
                .enumerate()
                .map(|(i, layer)| {
                    crate::particles::MapParticleSim::new(layer, crate::particles::sim_seed(i))
                })
                .collect();
            state.map_particle_sims = sims;
        }
        for sim in &mut state.map_particle_sims {
            sim.update(dt);
        }
        state.viewport_dirty = true;
        repaint(ui);
    }
    // 원본 키보드 카메라 이동 (방향키/WASD, Ctrl 부스트, 관성 감쇠). 다른 위젯이 같은 키를 쓰는
    // 동안에는 그 키로 카메라를 움직이지 않는다(#251·#252·#253 리뷰).
    // - 글자 입력칸(DragValue 편집 포함)에 포커스가 있으면 WASD 도 방향키도 쓰지 않는다.
    // - 다른 위젯(Tab 으로 고른 슬라이더·버튼 등)에 포커스가 있으면 방향키만 양보한다. WASD 를 쓰는
    //   위젯은 글자 입력칸뿐이다.
    // - Alt+←/→ 는 트리 기록 이동이라 쓰지 않는다. Alt+↑/↓ 와 Alt+WASD 는 그대로 움직인다.
    // - 다른 위젯이 쓰는 동안 눌려 있던 키는 그 누름이 끝날 때까지 쓰지 않는다. 누르기 시작한 때가
    //   아니라 한 번이라도 겹치면 그렇다. Alt+→ 에서 Alt 를 먼저 떼거나, 키를 누른 채 입력칸 밖을
    //   클릭하거나, → 로 움직이는 중에 Alt 를 톡 쳐도 같은 누름으로는 맵이 움직이지 않는다.
    // - 새로 누르면(반복 입력이 아닌 누름) 다시 쓴다. 한 프레임 안에 떼고 다시 누르면 프레임 끝의
    //   `key_down` 만으로는 뗀 것이 보이지 않으므로, 그 프레임의 누름 이벤트로 가린다(Windows 확인).
    // - 한 프레임 안에 누르고 뗀 짧은 탭도 그 프레임에는 누른 것으로 본다. 프레임이 느리면 짧은 탭이
    //   한 프레임에 들어온다.
    // - ←/→ 는 그 프레임의 키·수정자 이벤트를 차례로 본다(`replay_alt_key`). Alt 와 함께 누르거나,
    //   누른 채 Alt 가 눌리면(한 프레임 안에 Alt 를 톡 쳐도) 잠그고, 그 뒤 Alt 없는 새 누름만 푼다.
    //   입력칸 포커스는 이벤트에 실리지 않으므로, 같은 프레임 안에서 포커스가 풀린 D 탭은 프레임 끝
    //   상태로만 가린다(프레임 단위의 한계).
    // 포커스는 입력칸·DragValue 클릭과 Tab 으로 생기고, 그 위젯 밖을 클릭하면 풀린다. 뷰포트 자신은
    // 포커스를 받지 않는다(아래 `allocate_response`). 이미 생긴 관성은 막지 않고 그대로 줄어든다.
    {
        let typing = ui.ctx().text_edit_focused();
        let widget_focused = ui.ctx().egui_wants_keyboard_input();
        let last_down = state.camera_keys_down_last;
        let held_before = state.camera_key_held_elsewhere;
        // Alt 와 함께 쓰는 키(←/→)는 (이벤트를 차례로 본 뒤의 잠금, 깨끗한 새 누름) 을, 나머지는 새 누름만
        // 본다.
        let (down, replayed, alt, boost) = ui.input(|i| {
            let mut k = 0;
            let replayed = PAN_KEYS.map(|key| {
                let index = k;
                k += 1;
                if alt_owns(key) {
                    let (held, fresh) =
                        replay_alt_key(&i.events, key, held_before[index], last_down[index]);
                    (Some(held), fresh)
                } else {
                    let fresh = i.events.iter().any(|event| {
                        matches!(
                            event,
                            egui::Event::Key { key: k, pressed: true, repeat: false, .. } if *k == key
                        )
                    });
                    (None, fresh)
                }
            });
            (
                PAN_KEYS.map(|key| i.key_down(key)),
                replayed,
                i.modifiers.alt,
                i.modifiers.ctrl,
            )
        });
        state.camera_keys_down_last = down;
        let held = &mut state.camera_key_held_elsewhere;
        let mut pressed = [false; 8];
        for k in 0..PAN_KEYS.len() {
            let taken = match PAN_KEYS[k] {
                egui::Key::A | egui::Key::D | egui::Key::W | egui::Key::S => typing,
                key if alt_owns(key) => widget_focused || alt,
                _ => widget_focused,
            };
            let (latched, fresh) = replayed[k];
            if !down[k] {
                held[k] = false;
            } else if taken {
                held[k] = true;
            } else if let Some(latched) = latched {
                held[k] = latched;
            } else if fresh {
                held[k] = false;
            }
            // 한 프레임 안에 누르고 뗀 짧은 탭도 그 프레임에는 누른 것으로 본다.
            // 끝난 깨끗한 탭은 그 뒤 같은 프레임에 Alt+→ 로 잠겨도 그 프레임에는 움직인다.
            pressed[k] = !taken && ((!held[k] && down[k]) || fresh);
        }
        let [a, d, w, s, left, right, up, down] = pressed;
        let mut dir = glam::Vec2::ZERO;
        if a || left {
            dir.x -= 1.0;
        }
        if d || right {
            dir.x += 1.0;
        }
        if w || up {
            dir.y -= 1.0;
        }
        if s || down {
            dir.y += 1.0;
        }
        crate::camera_input::step(
            &mut state.camera_key_velocity,
            &mut state.camera.center,
            dir,
            boost,
            state.camera.zoom,
        );
        if dir != glam::Vec2::ZERO || state.camera_key_velocity != glam::Vec2::ZERO {
            state.viewport_dirty = true;
            repaint(ui);
        }
    }
    // 클릭·끌기만 받는다. 포커스를 받으면(Tab 정지점) 위의 키보드 이동이 자기 포커스에 막힌다.
    let resp = ui.allocate_response(
        egui::vec2(state.viewport_size.0 as f32, state.viewport_size.1 as f32),
        egui::Sense::CLICK | egui::Sense::DRAG,
    );
    if resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            if let Some(last) = state.viewport_last_pos {
                let dx = pos.x - last.x;
                let dy = pos.y - last.y;
                state.camera.center.x -= dx / state.camera.zoom;
                state.camera.center.y -= dy / state.camera.zoom;
                state.viewport_dirty = true;
            }
            state.viewport_last_pos = Some(pos);
            state.viewport_dragging = true;
        }
    } else {
        state.viewport_dragging = false;
        state.viewport_last_pos = None;
    }
    if resp.hovered() {
        // 휠은 확대·축소에 쓴다. 다 읽은 뒤 비워 두어, 뷰포트를 감싼 패널 스크롤(#195)이 같은 휠로
        // 함께 움직이지 않게 한다(egui 의 ScrollArea 는 내용을 그린 뒤 이 값을 읽는다).
        let scroll = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta).y);
        if scroll != 0.0 {
            let factor = if scroll > 0.0 { 1.1 } else { 1.0 / 1.1 };
            state.camera.zoom = (state.camera.zoom * factor).clamp(0.1, 10.0);
            state.viewport_dirty = true;
        }
    }

    // 렌더 결과가 없으면 맵이 보이지 않으므로 클릭으로 몹을 때리지 않는다(#251 리뷰).
    if resp.clicked() && state.viewport_texture.is_some() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let local = glam::Vec2::new(pos.x - resp.rect.min.x, pos.y - resp.rect.min.y);
            let world = state.camera.screen_to_world(local);
            let mut hit = false;
            let mut sound = None;
            // 몹 클릭 피격/사망이 리액터보다 우선한다.
            for life in state.map_lifes.iter_mut().rev() {
                if life.npc || life.hidden || life.state != crate::life::LifeState::Alive {
                    continue;
                }
                let Some(frame) = life.draw_frame(state.map_life_time) else {
                    continue;
                };
                let x = life.position_x - frame.origin.0 as f32;
                let y = life.position_y - frame.origin.1 as f32;
                if world.x >= x
                    && world.x <= x + frame.width as f32
                    && world.y >= y
                    && world.y <= y + frame.height as f32
                {
                    life.hit(state.map_life_time);
                    hit = true;
                    break;
                }
            }
            if !hit {
                for view in state.map_reactor_images.iter_mut().rev() {
                    let Some(draw) = view.draw_at(state.map_reactor_time) else {
                        continue;
                    };
                    let frame = draw.frame;
                    let x = (view.x - frame.origin.0) as f32;
                    let y = (view.y - frame.origin.1) as f32;
                    if world.x >= x
                        && world.x <= x + frame.width as f32
                        && world.y >= y
                        && world.y <= y + frame.height as f32
                    {
                        sound = view.click(state.map_reactor_time);
                        hit = true;
                        break;
                    }
                }
            }
            if hit {
                if let Some((id, stage)) = sound {
                    crate::sound_player::play_reactor_sound(state, id, stage);
                }
                state.viewport_dirty = true;
            }
        }
    }
    let now = ui.input(|i| i.time);
    let waiting = state.viewport_retry_at.is_some_and(|at| now < at);
    // egui 는 패스마다 예약된 다시 그리기를 지우므로, 기다리는 동안 다른 일로 프레임이 돌면 남은 시간을
    // 다시 건다. 그러지 않으면 기다림이 끝나도 다음 입력이 올 때까지 다시 시도하지 않는다.
    if let Some(at) = state.viewport_retry_at.filter(|_| waiting) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64((at - now).max(0.0)));
    }
    if state.viewport_dirty && !waiting {
        state.viewport_dirty = false;
        state.viewport_retry_at = None;
        match render_viewport_pixels(state) {
            ViewportPixels::Rendered { rgba, .. } => {
                state.viewport_recovering = false;
                state.viewport_retries = 0;
                let (w, h) = state.viewport_size;
                let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                state.viewport_texture = Some(ui.ctx().load_texture(
                    "viewport",
                    ci,
                    egui::TextureOptions::LINEAR,
                ));
            }
            // 애니메이션이 없는 맵은 스스로 다음 프레임을 부르지 않으므로, 장치를 버렸거나 만들지 못했으면
            // 한 번 다시 그리기를 요청한다.
            ViewportPixels::DeviceDropped | ViewportPixels::NoDevice
                if !state.viewport_recovering =>
            {
                state.viewport_recovering = true;
                state.viewport_dirty = true;
                ui.ctx().request_repaint();
            }
            // 장치를 만들었는데 다시 그리기가 또 실패하면 `VIEWPORT_RETRY_SECONDS` 동안 장치를 다시
            // 만들지 않는다(움직이는 맵도 그동안은 마지막 그림을 보인다). `VIEWPORT_RETRIES` 번까지만
            // 그렇게 다시 해 본다.
            ViewportPixels::DeviceDropped if state.viewport_retries < VIEWPORT_RETRIES => {
                state.viewport_retries += 1;
                state.viewport_retry_at = Some(now + VIEWPORT_RETRY_SECONDS);
                state.viewport_dirty = true;
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(
                        VIEWPORT_RETRY_SECONDS,
                    ));
            }
            ViewportPixels::DeviceDropped | ViewportPixels::NoDevice => {
                // 그 뒤에는 `VIEWPORT_PARK_SECONDS` 마다 한 번만 다시 해 본다(드라이버 재시작·원격 접속
                // 재연결처럼 잠깐의 실패가 지나간 경우). 맵이나 스킬 그림이 바뀌면 바로 다시 한다.
                state.viewport_retry_at = Some(now + VIEWPORT_PARK_SECONDS);
                state.viewport_dirty = true;
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(
                        VIEWPORT_PARK_SECONDS,
                    ));
            }
        }
    }

    if let Some(tex) = &state.viewport_texture {
        // 휠·끌기·클릭·덧그림이 모두 `resp.rect` 기준이므로 그림도 그 자리에 그린다(#195).
        // `ui.add` 는 입력 영역 아래에 자리를 새로 잡는다.
        egui::Image::new(tex).paint_at(ui, resp.rect);
    } else {
        // 위젯(라벨)을 두면 그 라벨이 `resp` 위에서 휠·끌기·클릭을 가져가므로 글자만 그린다(#251 리뷰).
        ui.painter_at(resp.rect).text(
            resp.rect.center(),
            egui::Align2::CENTER_CENTER,
            VIEWPORT_WAITING,
            egui::FontId::proportional(12.0),
            ui.style().visuals.text_color(),
        );
    }

    // 라이프 이름 (원본과 같이 NPC/몹 머리 위에 표시)
    if state.viewport_texture.is_some() {
        let painter = ui.painter_at(resp.rect);
        let rect = resp.rect;
        // 패널 스크롤로 뷰포트 일부가 가려지면 실제로 보이는 곳은 `rect` 보다 작다.
        let visible = painter.clip_rect();
        for life in &state.map_lifes {
            if life.hidden || life.hide_name {
                continue;
            }
            let Some(name) = &life.name else {
                continue;
            };
            if let Some(frame) = life.draw_frame(state.map_life_time) {
                // `draw_lifes` 가 그리는 몸의 자리(월드). 배치 점(`x`, `y`)이 아니라 지금 위치를 쓴다.
                let min = glam::Vec2::new(
                    life.position_x - frame.origin.0 as f32,
                    life.position_y - frame.origin.1 as f32,
                );
                let size = glam::Vec2::new(frame.width as f32, frame.height as f32);
                let to_screen = |world: glam::Vec2| {
                    let s = state.camera.world_to_screen(world);
                    egui::pos2(rect.min.x + s.x, rect.min.y + s.y)
                };
                let body = egui::Rect::from_two_pos(to_screen(min), to_screen(min + size));
                // 몸이 조금이라도 보이면 이름 전체를 뷰포트 안에 둔다. 맨 위에 선 몹의 이름이
                // 잘리지 않게 아래로 민다(#251 리뷰). 몸이 안 보이면 이름도 그리지 않는다.
                if body.intersects(visible) {
                    paint_label_inside(
                        &painter,
                        visible,
                        to_screen(glam::Vec2::new(min.x + size.x * 0.5, min.y)),
                        egui::Align2::CENTER_BOTTOM,
                        name,
                        11.0,
                        egui::Color32::from_rgb(255, 235, 120),
                    );
                }
            }
        }
    }

    // 맵 오브젝트 툴팁 (ToolTip/<n> + String/ToolTipHelp.img). 맵이 보일 때만(#251 리뷰).
    if resp.hovered() && state.viewport_texture.is_some() {
        if let Some(pointer) = resp.hover_pos() {
            let local = glam::Vec2::new(pointer.x - resp.rect.min.x, pointer.y - resp.rect.min.y);
            let world = state.camera.screen_to_world(local);
            for tip in &state.map_tooltips {
                if world.x >= tip.x1 as f32
                    && world.x <= tip.x2 as f32
                    && world.y >= tip.y1 as f32
                    && world.y <= tip.y2 as f32
                {
                    if let Some(title) = &tip.title {
                        let text = match &tip.desc {
                            Some(desc) if !desc.is_empty() => format!("{title}\n{desc}"),
                            _ => title.clone(),
                        };
                        let painter = ui.painter();
                        painter.rect_filled(
                            egui::Rect::from_min_size(
                                pointer + egui::vec2(12.0, 12.0),
                                egui::vec2(240.0, 34.0),
                            ),
                            4.0,
                            egui::Color32::from_black_alpha(220),
                        );
                        painter.text(
                            pointer + egui::vec2(18.0, 16.0),
                            egui::Align2::LEFT_TOP,
                            text,
                            egui::FontId::proportional(12.0),
                            egui::Color32::WHITE,
                        );
                    }
                    break;
                }
            }
        }
    }

    // 발판 선분
    let lines = state.current_map.as_ref().filter(|_| state.map_lines);
    if let Some(m) = lines {
        let painter = ui.painter_at(resp.rect);
        let rect = resp.rect;
        for fh in &m.footholds {
            let s1 = state
                .camera
                .world_to_screen(glam::Vec2::new(fh.x1 as f32, fh.y1 as f32));
            let s2 = state
                .camera
                .world_to_screen(glam::Vec2::new(fh.x2 as f32, fh.y2 as f32));
            let p1 = egui::pos2(rect.min.x + s1.x, rect.min.y + s1.y);
            let p2 = egui::pos2(rect.min.x + s2.x, rect.min.y + s2.y);
            painter.line_segment([p1, p2], egui::Stroke::new(1.5, egui::Color32::GREEN));
        }
    }

    // 스카이웨일/조명 클러스터 경로 (원본 편집 오버레이)
    if let Some(m) = lines {
        let painter = ui.painter_at(resp.rect);
        let rect = resp.rect;
        let to_screen = |x: f32, y: f32| {
            let s = state.camera.world_to_screen(glam::Vec2::new(x, y));
            egui::pos2(rect.min.x + s.x, rect.min.y + s.y)
        };
        let visible = painter.clip_rect();
        for whale in &m.sky_whales {
            // 이름은 웨일 하나에 한 번 단다. 가운데 선이 보이면 그 보이는 구간의 끝에, 가운데 선이
            // 화면 밖이면 옆 선 중 더 길게 보이는 선의 끝에 단다(#251·#252 리뷰).
            let mut middle_end = None;
            let mut side_end: Option<(f32, egui::Pos2)> = None;
            for (i, dx) in path_offsets(whale.width).into_iter().enumerate() {
                let a = to_screen(whale.start.0 as f32 + dx, whale.start.1 as f32);
                let b = to_screen(whale.end.0 as f32 + dx, whale.end.1 as f32);
                painter.line_segment([a, b], egui::Stroke::new(1.0, egui::Color32::CYAN));
                let Some((from, to)) = clip_segment(a, b, visible) else {
                    continue;
                };
                if i == 0 {
                    middle_end = Some(to);
                } else if side_end.is_none_or(|(best, _)| from.distance(to) > best) {
                    side_end = Some((from.distance(to), to));
                }
            }
            if let Some(end) = middle_end.or(side_end.map(|(_, end)| end)) {
                paint_label_inside(
                    &painter,
                    visible,
                    end,
                    egui::Align2::LEFT_BOTTOM,
                    &whale.name,
                    9.0,
                    egui::Color32::CYAN,
                );
            }
        }
        for cluster in &m.illuminant_clusters {
            for dx in path_offsets(cluster.size) {
                let a = to_screen(cluster.start.0 as f32 + dx, cluster.start.1 as f32);
                let b = to_screen(cluster.end.0 as f32 + dx, cluster.end.1 as f32);
                painter.line_segment(
                    [a, b],
                    egui::Stroke::new(1.0, egui::Color32::from_rgb(255, 220, 120)),
                );
            }
            let a = to_screen(cluster.start.0 as f32, cluster.start.1 as f32);
            let b = to_screen(cluster.end.0 as f32, cluster.end.1 as f32);
            painter.circle_filled(a, 3.0, egui::Color32::YELLOW);
            painter.circle_filled(b, 3.0, egui::Color32::YELLOW);
        }
    }
}

/// 뷰포트 아래의 개수와 카메라 값.
pub fn viewport_notes(ui: &mut egui::Ui, state: &AppState) {
    if let Some(m) = &state.current_map {
        ui.label(format!(
            "발판 {}개, 배경 {}개, 타일 {}개, 오브젝트 {}개, 리액터 {}개, 파티클 {}개, 광원 {}개 표시",
            m.footholds.len(),
            state.map_background_images.len(),
            state.map_layer_images.iter().filter(|l| l.tile).count(),
            state.map_layer_images.iter().filter(|l| !l.tile).count(),
            state.map_reactor_images.len(),
            state.map_particle_layers.len(),
            m.light.as_ref().map(|l| l.lights.len()).unwrap_or(0)
        ));
    }
    ui.label(format!(
        "카메라: pos=({:.1},{:.1}) zoom={:.2}  (드래그=팬, 휠=줌)",
        state.camera.center.x, state.camera.center.y, state.camera.zoom
    ));
}

/// 경로 오버레이의 세 선(가운데, 왼쪽, 오른쪽)의 x 오프셋. 원본처럼 폭의 절반만큼 벌린다.
/// 가운데 선이 첫째다. 폭은 WZ 값이므로 i32 부정 대신 f32 로 계산한다.
fn path_offsets(width: i32) -> [f32; 3] {
    let half = (width / 2) as f32;
    [0.0, -half, half]
}

/// Alt 와 함께 누르면 다른 일(트리 기록 이동)에 쓰는 키.
fn alt_owns(key: egui::Key) -> bool {
    matches!(key, egui::Key::ArrowLeft | egui::Key::ArrowRight)
}

/// `key` 의 이번 프레임 키·수정자 이벤트를 차례로 본다. `held`·`down` 은 지난 프레임 끝의 잠금과
/// 키 눌림이다. Alt 상태는 이벤트마다 실려 오므로 이벤트에서 읽는다. 키가 눌린 동안 Alt 가 한 번이라도
/// 눌려 있으면(Alt 와 함께 누른 경우 포함) 잠그고, 그 뒤 Alt 없는 새 누름이 오면 푼다. 돌려주는 값은
/// (이벤트를 다 본 뒤의 잠금, 깨끗한 누름이 있었는지) 다. 깨끗한 누름은 Alt 없이 눌러 Alt 와 겹치지
/// 않고 뗐거나(뗄 때도 Alt 가 없어야 한다) 프레임 끝까지 그렇게 이어진 누름이다.
fn replay_alt_key(
    events: &[egui::Event],
    key: egui::Key,
    mut held: bool,
    mut down: bool,
) -> (bool, bool) {
    // `fresh`: Alt 와 겹치지 않은 채 끝난(또는 프레임 끝까지 이어진) 깨끗한 누름이 있었는지.
    // `clean`: 지금 이어지는 누름이 깨끗하게 시작해 아직 Alt 와 겹치지 않았는지.
    let mut fresh = false;
    let mut clean = false;
    let mut alt;
    for event in events {
        match event {
            egui::Event::ModifiersChanged(modifiers) => alt = modifiers.alt,
            egui::Event::Key {
                key: k,
                pressed,
                repeat,
                modifiers,
                ..
            } => {
                alt = modifiers.alt;
                if *k == key {
                    if !*pressed {
                        // 뗄 때 Alt 가 눌려 있었으면(그 전에 수정자 이벤트가 없어도) 겹친 누름이다.
                        fresh |= clean && !alt;
                        clean = false;
                        down = false;
                        continue;
                    }
                    down = true;
                    if !*repeat && !alt {
                        held = false;
                        clean = true;
                        continue;
                    }
                }
            }
            _ => continue,
        }
        if alt && down {
            held = true;
            clean = false;
        }
    }
    (held, fresh || clean)
}

/// 키보드 팬 키. 순서대로 A·D·W·S·←·→·↑·↓ 이고 `camera_key_held_elsewhere` 가 같은 순서를 쓴다.
const PAN_KEYS: [egui::Key; 8] = [
    egui::Key::A,
    egui::Key::D,
    egui::Key::W,
    egui::Key::S,
    egui::Key::ArrowLeft,
    egui::Key::ArrowRight,
    egui::Key::ArrowUp,
    egui::Key::ArrowDown,
];

/// 렌더 장치 복구가 실패한 뒤 다시 시도하기까지 기다리는 시간(초).
const VIEWPORT_RETRY_SECONDS: f64 = 2.0;
/// 복구가 실패한 뒤 시간을 두고 다시 시도하는 횟수.
const VIEWPORT_RETRIES: u32 = 3;
/// 그 횟수를 다 쓰거나 장치를 만들 수 없을 때 다음 시도까지 기다리는 시간(초).
const VIEWPORT_PARK_SECONDS: f64 = 30.0;

/// 렌더 결과가 아직 없을 때 뷰포트 가운데에 그리는 글자.
const VIEWPORT_WAITING: &str = "(뷰포트 렌더링 대기)";

/// `text` 를 `anchor` 에 `align` 으로 놓되, 글자 전체가 `rect` 안에 들어오게 민다. 글자가
/// `rect` 보다 크면 왼쪽 위를 맞춘다.
fn paint_label_inside(
    painter: &egui::Painter,
    rect: egui::Rect,
    anchor: egui::Pos2,
    align: egui::Align2,
    text: &str,
    size: f32,
    color: egui::Color32,
) {
    let galley = painter.layout_no_wrap(text.to_owned(), egui::FontId::proportional(size), color);
    let placed = align.anchor_size(anchor, galley.size());
    let min = egui::pos2(
        placed
            .min
            .x
            .clamp(rect.min.x, (rect.max.x - placed.width()).max(rect.min.x)),
        placed
            .min
            .y
            .clamp(rect.min.y, (rect.max.y - placed.height()).max(rect.min.y)),
    );
    painter.galley(min, galley, color);
}

/// 선분 `a`–`b` 중 `rect` 안에 드는 구간(Liang–Barsky). 겹치지 않으면 `None`.
fn clip_segment(
    a: egui::Pos2,
    b: egui::Pos2,
    rect: egui::Rect,
) -> Option<(egui::Pos2, egui::Pos2)> {
    let d = b - a;
    let (mut t0, mut t1) = (0.0_f32, 1.0_f32);
    for (p, q) in [
        (-d.x, a.x - rect.min.x),
        (d.x, rect.max.x - a.x),
        (-d.y, a.y - rect.min.y),
        (d.y, rect.max.y - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
            continue;
        }
        let t = q / p;
        if p < 0.0 {
            t0 = t0.max(t);
        } else {
            t1 = t1.min(t);
        }
        if t0 > t1 {
            return None;
        }
    }
    Some((a + d * t0, a + d * t1))
}

#[cfg(test)]
mod viewport_input_tests {
    use super::*;

    /// 패널 스크롤 안에 뷰포트를 두고, 화면에 보이는 맵 그림 한가운데에 포인터를 올린 채
    /// `events` 를 보낸다.
    fn input_on_the_picture(
        setup: impl Fn(&mut AppState),
        events: impl Fn(egui::Pos2) -> Vec<Vec<egui::Event>>,
    ) -> Outcome {
        let _serial = super::viewport_render_tests::render_lock();
        let ctx = egui::Context::default();
        let mut state = AppState::default();
        let size = state.viewport_size;
        let texture = ctx.load_texture(
            "viewport",
            egui::ColorImage::filled([size.0 as usize, size.1 as usize], egui::Color32::GRAY),
            egui::TextureOptions::LINEAR,
        );
        let id = texture.id();
        state.viewport_texture = Some(texture);
        state.viewport_dirty = false;
        setup(&mut state);

        let mut offset = 0.0;
        let mut texts = Vec::new();
        let mut shapes = Vec::new();
        let mut picture = egui::Rect::NOTHING;
        let mut frame = |state: &mut AppState, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 1400.0),
                )),
                events,
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let scroll = egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.allocate_space(egui::vec2(300.0, 100.0));
                            render_viewport(ui, state);
                            ui.allocate_space(egui::vec2(300.0, 3000.0));
                        });
                    offset = scroll.state.unclamped_offset().y;
                });
            });
            // 맵 그림이 놓인 자리. 렌더 결과가 없으면 뷰포트 가운데에 대기 글자가 있으므로, 그 글자를
            // 가운데로 하는 뷰포트 크기의 사각형으로 본다.
            let size = state.viewport_size;
            picture = out
                .shapes
                .iter()
                .find(|s| s.shape.texture_id() == id)
                .map(|s| s.shape.visual_bounding_rect())
                .or_else(|| {
                    out.shapes
                        .iter()
                        .find(|s| {
                            matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == VIEWPORT_WAITING)
                        })
                        .map(|s| {
                            egui::Rect::from_center_size(
                                s.shape.visual_bounding_rect().center(),
                                egui::vec2(size.0 as f32, size.1 as f32),
                            )
                        })
                })
                .unwrap_or(egui::Rect::NOTHING);
            texts = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            shapes.clone_from(&out.shapes);
            out.drop_without_applying_deltas();
            (offset, picture, texts.clone(), shapes.clone())
        };

        let (_, picture, _, _) = frame(&mut state, Vec::new());
        // 그림을 못 찾으면 가운데가 NaN 이 되어 "맵이 축소되지 않았다" 같은 엉뚱한 실패로 보인다.
        assert!(
            picture.is_positive(),
            "뷰포트 그림을 찾지 못했다: {picture:?}"
        );
        let center = picture.center();
        for _ in 0..2 {
            frame(&mut state, vec![egui::Event::PointerMoved(center)]);
        }
        for batch in events(center) {
            frame(&mut state, batch);
        }
        // 휠 값은 여러 프레임에 나눠 온다. 다 올 때까지 돌린다.
        let (mut offset, mut texts, mut shapes) = (0.0, Vec::new(), Vec::new());
        let mut last_picture = picture;
        for _ in 0..30 {
            (offset, last_picture, texts, shapes) = frame(&mut state, Vec::new());
        }
        Outcome {
            panel_offset: offset,
            texts,
            picture: last_picture,
            shapes,
            state,
        }
    }

    struct Outcome {
        panel_offset: f32,
        /// 마지막 프레임에 그려진 글자들.
        texts: Vec<String>,
        /// 마지막 프레임에 맵 그림이 놓인 자리.
        picture: egui::Rect,
        /// 마지막 프레임의 모든 도형.
        shapes: Vec<egui::epaint::ClippedShape>,
        state: AppState,
    }

    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn wheel_on_the_picture_zooms_the_map_and_keeps_the_panel_still() {
        let before = input_on_the_picture(|_| {}, |_| Vec::new());
        let after = input_on_the_picture(
            |_| {},
            |_| {
                vec![vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -120.0),
                    modifiers: egui::Modifiers::NONE,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                }]]
            },
        );
        assert_eq!(after.panel_offset, 0.0, "패널이 같이 스크롤됐다");
        assert!(
            after.state.camera.zoom < before.state.camera.zoom,
            "맵이 축소되지 않았다: {}",
            after.state.camera.zoom
        );
    }

    #[test]
    fn dragging_the_picture_pans_the_map() {
        let before = input_on_the_picture(|_| {}, |_| Vec::new());
        let after = input_on_the_picture(
            |_| {},
            |start| {
                let end = start + egui::vec2(60.0, 0.0);
                vec![
                    vec![button(start, true)],
                    vec![egui::Event::PointerMoved(start + egui::vec2(30.0, 0.0))],
                    vec![egui::Event::PointerMoved(end)],
                    vec![button(end, false)],
                ]
            },
        );
        assert!(
            after.state.camera.center.x < before.state.camera.center.x,
            "카메라가 움직이지 않았다: {:?}",
            after.state.camera.center
        );
    }

    #[test]
    fn clicking_a_mob_on_the_picture_hits_it() {
        let after = input_on_the_picture(
            |state| {
                let frame = crate::life::LifeFrame {
                    width: 40,
                    height: 40,
                    rgba: vec![255; 40 * 40 * 4],
                    origin: (20, 20),
                };
                state.map_lifes = vec![crate::life::LifeView {
                    hp: 100,
                    position_x: state.camera.center.x,
                    position_y: state.camera.center.y,
                    animation: crate::life::LifeAnimation {
                        frames: vec![frame],
                        delays: vec![100],
                    },
                    ..Default::default()
                }];
            },
            |at| vec![vec![button(at, true)], vec![button(at, false)]],
        );
        assert!(after.state.map_lifes[0].hp < 100, "몹이 맞지 않았다");
    }

    #[test]
    fn hovering_the_picture_shows_the_map_tooltip() {
        let after = input_on_the_picture(
            |state| {
                let center = state.camera.center;
                state.map_tooltips = vec![crate::state::MapTooltipView {
                    x1: center.x as i32 - 20,
                    y1: center.y as i32 - 20,
                    x2: center.x as i32 + 20,
                    y2: center.y as i32 + 20,
                    title: Some("마을 안내".to_owned()),
                    desc: None,
                }];
            },
            |_| Vec::new(),
        );
        assert!(
            after.texts.iter().any(|t| t == "마을 안내"),
            "툴팁이 없다: {:?}",
            after.texts
        );
    }

    #[test]
    fn map_overlays_stay_inside_the_picture() {
        let after = input_on_the_picture(
            |state| {
                let (x, y) = (state.camera.center.x as i32, state.camera.center.y as i32);
                state.current_map = Some(wz_db::map::MapData {
                    footholds: vec![wz_db::map::Foothold {
                        x1: x - 10_000,
                        y1: y,
                        x2: x + 10_000,
                        y2: y,
                        ..Default::default()
                    }],
                    sky_whales: vec![wz_db::map::SkyWhale {
                        name: "고래".to_owned(),
                        start: (x - 10_000, y),
                        end: (x + 10_000, y),
                        ..Default::default()
                    }],
                    illuminant_clusters: vec![wz_db::map::IlluminantCluster {
                        start: (x - 10_000, y),
                        end: (x + 10_000, y),
                        ..Default::default()
                    }],
                    ..Default::default()
                });
                state.map_lifes = vec![crate::life::LifeView {
                    name: Some("주민".to_owned()),
                    position_x: state.camera.center.x,
                    position_y: state.camera.center.y,
                    x,
                    y,
                    animation: crate::life::LifeAnimation {
                        frames: vec![crate::life::LifeFrame {
                            width: 40,
                            height: 40,
                            rgba: vec![255; 40 * 40 * 4],
                            origin: (20, 20),
                        }],
                        delays: vec![100],
                    },
                    ..Default::default()
                }];
            },
            |_| Vec::new(),
        );
        let allowed = after.picture.expand(0.5);
        let mut kinds = std::collections::BTreeSet::new();
        for clipped in &after.shapes {
            let kind = match &clipped.shape {
                egui::Shape::LineSegment { stroke, .. } if stroke.color == egui::Color32::GREEN => {
                    "발판"
                }
                egui::Shape::LineSegment { stroke, .. } if stroke.color == egui::Color32::CYAN => {
                    "스카이웨일"
                }
                egui::Shape::LineSegment { stroke, .. }
                    if stroke.color == egui::Color32::from_rgb(255, 220, 120) =>
                {
                    "광원 경로"
                }
                egui::Shape::Circle(c) if c.fill == egui::Color32::YELLOW => "광원",
                egui::Shape::Text(t) if t.galley.text() == "주민" => "이름",
                egui::Shape::Text(t) if t.galley.text() == "고래" => "스카이웨일 이름",
                _ => continue,
            };
            kinds.insert(kind);
            assert!(
                allowed.contains_rect(clipped.clip_rect),
                "{kind} 덧그림이 그림 밖까지 그려진다: clip={:?} 그림={:?}",
                clipped.clip_rect,
                after.picture
            );
            // 너무 좁게 잘리면(가장자리 덧그림이 사라지면) 안 된다: 잘리는 영역이 그림 전체다.
            assert!(
                clipped.clip_rect.contains_rect(after.picture.shrink(0.5)),
                "{kind} 덧그림이 그림보다 좁게 잘린다: clip={:?} 그림={:?}",
                clipped.clip_rect,
                after.picture
            );
        }
        assert_eq!(kinds.len(), 6, "덧그림이 빠졌다: {kinds:?}");
    }

    /// 렌더 결과가 없어 대기 글자가 떠 있어도 휠은 맵을 확대·축소하고 패널은 움직이지 않는다.
    /// 글자는 위젯이 아니라 그림이라 입력을 가져가지 않는다(#251 리뷰).
    #[test]
    fn waiting_label_leaves_the_wheel_to_the_map() {
        let no_texture = |state: &mut AppState| {
            state.viewport_texture = None;
            state.viewport_dirty = false;
        };
        let before = input_on_the_picture(no_texture, |_| Vec::new());
        let after = input_on_the_picture(no_texture, |_| {
            vec![vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -120.0),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
            }]]
        });
        assert_eq!(after.panel_offset, 0.0, "패널이 같이 스크롤됐다");
        assert!(
            after.state.camera.zoom < before.state.camera.zoom,
            "대기 글자 위 휠로 맵이 축소되지 않았다: {}",
            after.state.camera.zoom
        );
    }

    /// 렌더 결과가 없으면 맵이 보이지 않으므로, 그 자리를 눌러도 몹이 맞지 않는다(#251 리뷰).
    #[test]
    fn waiting_state_ignores_clicks_on_the_hidden_map() {
        let after = input_on_the_picture(
            |state| {
                state.viewport_texture = None;
                state.viewport_dirty = false;
                state.map_lifes = vec![crate::life::LifeView {
                    hp: 100,
                    position_x: state.camera.center.x,
                    position_y: state.camera.center.y,
                    animation: crate::life::LifeAnimation {
                        frames: vec![crate::life::LifeFrame {
                            width: 40,
                            height: 40,
                            rgba: vec![255; 40 * 40 * 4],
                            origin: (20, 20),
                        }],
                        delays: vec![100],
                    },
                    ..Default::default()
                }];
            },
            |at| vec![vec![button(at, true)], vec![button(at, false)]],
        );
        assert_eq!(after.state.map_lifes[0].hp, 100, "보이지 않는 몹이 맞았다");
        assert_eq!(
            after.state.map_lifes[0].state,
            crate::life::LifeState::Alive,
            "보이지 않는 몹이 맞았다"
        );
    }

    /// 렌더 결과가 없으면 툴팁도 띄우지 않는다(#251 리뷰). 같은 자리에서 맵이 보이면 툴팁이
    /// 뜬다(대조군).
    #[test]
    fn waiting_state_shows_no_map_tooltip() {
        let hover = |waiting: bool| {
            input_on_the_picture(
                move |state| {
                    if waiting {
                        state.viewport_texture = None;
                        state.viewport_dirty = false;
                    }
                    let center = state.camera.center;
                    state.map_tooltips = vec![crate::state::MapTooltipView {
                        x1: center.x as i32 - 20,
                        y1: center.y as i32 - 20,
                        x2: center.x as i32 + 20,
                        y2: center.y as i32 + 20,
                        title: Some("마을 안내".to_owned()),
                        desc: None,
                    }];
                },
                |_| Vec::new(),
            )
        };
        let shown = hover(false);
        assert!(
            shown.texts.iter().any(|t| t == "마을 안내"),
            "맵이 보이는데 툴팁이 없다: {:?}",
            shown.texts
        );
        let waiting = hover(true);
        assert!(
            !waiting.texts.iter().any(|t| t == "마을 안내"),
            "보이지 않는 맵에 툴팁이 떴다: {:?}",
            waiting.texts
        );
    }

    /// 그림 밖 패널 위에서 휠을 굴리면 패널이 스크롤된다. 그래서 뷰포트 위쪽이 가려지면, 머리가 그
    /// 위로 나간 몹의 이름은 가려진 곳이 아니라 보이는 곳의 맨 위에 선다(#251 리뷰).
    #[test]
    fn names_stay_in_the_visible_part_when_the_panel_is_scrolled() {
        let after = input_on_the_picture(
            |state| {
                let center = state.camera.center;
                // 키 400 의 몸: 발은 가운데보다 100 아래, 머리는 그림 위로 나간다.
                let feet_y = center.y + 100.0 / state.camera.zoom;
                state.map_lifes = vec![crate::life::LifeView {
                    name: Some("키다리".to_owned()),
                    x: center.x as i32,
                    y: feet_y as i32,
                    position_x: center.x,
                    position_y: feet_y,
                    animation: crate::life::LifeAnimation {
                        frames: vec![crate::life::LifeFrame {
                            width: 40,
                            height: 400,
                            rgba: vec![255; 40 * 400 * 4],
                            origin: (20, 400),
                        }],
                        delays: vec![100],
                    },
                    ..Default::default()
                }];
            },
            |at| {
                // 그림 아래 패널 빈칸으로 포인터를 옮겨 휠을 굴린다.
                let below = at + egui::vec2(0.0, 300.0);
                vec![
                    vec![egui::Event::PointerMoved(below)],
                    vec![egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -200.0),
                        modifiers: egui::Modifiers::NONE,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                    }],
                ]
            },
        );
        assert!(
            after.panel_offset > 0.0,
            "그림 밖 휠로 패널이 스크롤되지 않았다"
        );
        let (rect, clip) = after
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text() == "키다리" => {
                    Some((c.shape.visual_bounding_rect(), c.clip_rect))
                }
                _ => None,
            })
            .expect("키다리 이름이 없다");
        assert!(
            clip.top() > after.picture.top() + 1.0,
            "뷰포트 위쪽이 가려지지 않았다: 클립={clip:?} 그림={:?}",
            after.picture
        );
        assert!(
            clip.expand(0.5).contains_rect(rect),
            "이름이 가려진 곳에 있다: 글자={rect:?} 보이는 곳={clip:?}"
        );
    }

    /// 가운데 선만 화면 밖이고 옆 선이 보이는 세로 경로에도 이름이 하나 있다(#251 리뷰).
    #[test]
    fn whale_name_follows_a_visible_side_line() {
        let after = input_on_the_picture(
            |state| {
                let center = state.camera.center;
                let half_w = state.viewport_size.0 as f32 / 2.0 / state.camera.zoom;
                let half_h = state.viewport_size.1 as f32 / 2.0 / state.camera.zoom;
                // 가운데 선은 왼쪽 가장자리 10 밖, 오른쪽 선(+30)은 20 안쪽.
                let x = (center.x - half_w - 10.0) as i32;
                state.current_map = Some(wz_db::map::MapData {
                    sky_whales: vec![wz_db::map::SkyWhale {
                        name: "옆고래".to_owned(),
                        start: (x, (center.y - half_h / 2.0) as i32),
                        end: (x, (center.y + half_h / 2.0) as i32),
                        width: 60,
                        ..Default::default()
                    }],
                    ..Default::default()
                });
            },
            |_| Vec::new(),
        );
        let names: Vec<egui::Rect> = after
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text() == "옆고래" => {
                    Some(c.shape.visual_bounding_rect())
                }
                _ => None,
            })
            .collect();
        assert_eq!(names.len(), 1, "옆고래 이름이 하나여야 한다: {names:?}");
        assert!(
            after.picture.expand(0.5).contains_rect(names[0]),
            "옆고래 이름이 그림 밖이다: {:?}",
            names[0]
        );
        // 이름은 보이는 오른쪽 선(왼쪽 가장자리에서 20 안쪽) 옆에 선다.
        let side_x = after.picture.left() + 20.0 * after.state.camera.zoom;
        assert!(
            (names[0].left() - side_x).abs() < 3.0,
            "옆고래 이름이 보이는 옆 선 옆에 있지 않다: 글자={:?} 옆 선 x={side_x}",
            names[0]
        );
    }

    /// 가운데 선이 보이면 이름은 옆 선이 더 길게 보여도 가운데 선 끝에 선다(#252 리뷰).
    #[test]
    fn whale_name_stays_on_the_visible_middle_line() {
        let after = input_on_the_picture(
            |state| {
                let center = state.camera.center;
                // 왼쪽 멀리서 가운데까지 오는 가로 경로. 오른쪽 선(+30)은 가운데 선보다 30 더 보인다.
                state.current_map = Some(wz_db::map::MapData {
                    sky_whales: vec![wz_db::map::SkyWhale {
                        name: "가운데고래".to_owned(),
                        start: (center.x as i32 - 10_000, center.y as i32),
                        end: (center.x as i32, center.y as i32),
                        width: 60,
                        ..Default::default()
                    }],
                    ..Default::default()
                });
            },
            |_| Vec::new(),
        );
        let name = after
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text() == "가운데고래" => {
                    Some(c.shape.visual_bounding_rect())
                }
                _ => None,
            })
            .expect("가운데고래 이름이 없다");
        let middle_end = after.picture.center().x;
        assert!(
            (name.left() - middle_end).abs() < 3.0,
            "이름이 가운데 선 끝에 있지 않다: 글자={name:?} 가운데 선 끝 x={middle_end}"
        );
    }

    /// 키보드 팬 시험에서 포커스를 줄 위젯.
    #[derive(Clone, Copy)]
    enum Focus {
        None,
        Text,
        Button,
        Slider,
    }

    /// 키를 누르기 전에 하는 일.
    #[derive(Clone, Copy)]
    enum Before {
        Nothing,
        /// 맵 그림 가운데를 한 번 클릭한다.
        ClickMap,
        /// Tab 을 한 번 누른다.
        Tab,
    }

    /// 키를 누른 채 하는 일.
    #[derive(Clone, Copy)]
    enum After {
        Nothing,
        /// 키는 그대로 누른 채 수정자(Alt 등)만 뗀다.
        ReleaseModifiers,
        /// 키는 그대로 누른 채 맵 그림 가운데를 한 번 클릭한다.
        ClickMap,
        /// 수정자를 떼고, 다음 프레임에 키를 떼고, 그다음 프레임에 다시 누른다.
        ReleaseModifiersThenRepress,
        /// 수정자를 떼고, 다음 프레임 안에서 키를 떼자마자 다시 누른다(실제 창의 0~5ms 재입력).
        ReleaseModifiersThenRepressInOneFrame,
        /// 키를 누르지 않고, 키를 누르는 프레임 안에서 누르고 바로 뗀다(짧은 탭).
        TapInOneFrame,
        /// 키를 누르는 프레임 안에서 수정자와 함께 누르고, 키를 떼고, 수정자도 뗀다.
        TapThenReleaseModifiersInOneFrame,
        /// 수정자와 함께 누른 키를 쥔 채, 한 프레임 안에서 키를 떼고 수정자와 함께 다시 누른 뒤
        /// 수정자만 뗀다.
        RepressWithModifiersThenReleaseThemInOneFrame,
        /// 키를 누르는 프레임 안에서 수정자와 함께 누르고, 키는 쥔 채 수정자만 뗀다.
        PressThenReleaseModifiersInOneFrame,
        /// 키를 누르는 프레임 안에서 수정자 없이 톡 친 뒤, 수정자와 함께 다시 누르고 수정자만 뗀다.
        TapThenPressWithModifiersInOneFrame,
        /// 수정자 없이 쥔 키를 그대로 둔 채, 한 프레임 안에서 Alt 를 눌렀다 뗀다.
        TapAltWhileHeldInOneFrame,
        /// 쥔 키를 뗀다.
        ReleaseKey,
        /// 키를 누르는 프레임 안에서 수정자 없이 누르고, Alt 를 누르고, 키를 떼고, Alt 를 뗀다.
        PressThenAltThenReleaseBothInOneFrame,
    }

    struct Pan {
        /// 카메라가 움직인 거리.
        moved: f32,
        /// 카메라가 움직인 방향과 거리(월드).
        delta: glam::Vec2,
        /// 마지막 프레임의 관성 속도.
        velocity: glam::Vec2,
        /// 슬라이더 값(처음 5.0).
        slider: f32,
    }

    fn key_event(key: egui::Key, pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }
    }

    /// 입력칸·버튼·슬라이더를 뷰포트와 같은 화면에 두고(`widgets` 가 거짓이면 뷰포트만),
    /// 첫 프레임에 `focus` 위젯에 포커스를 준다. 다음 프레임들에서 `before` 를 하고, 그다음
    /// 프레임에 `key` 를 수정자와 함께 눌러 둔 채 `after` 를 하며 `frames` 프레임까지 돌린다.
    /// `velocity` 는 처음 관성이다.
    fn pan_with_key(
        widgets: bool,
        focus: Focus,
        before: Before,
        key: Option<(egui::Key, egui::Modifiers)>,
        after: After,
        velocity: glam::Vec2,
        frames: usize,
    ) -> Pan {
        let _serial = super::viewport_render_tests::render_lock();
        let ctx = egui::Context::default();
        // 렌더를 시도하지 않게 해 둔다. 렌더러가 없는 환경에서는 렌더가 실패해 그 프레임에 대기
        // 글자를 그리지 않으므로, 맵 가운데를 찾을 수 없다.
        let mut state = AppState {
            camera_key_velocity: velocity,
            viewport_dirty: false,
            ..Default::default()
        };
        let start = state.camera.center;
        let mut text = String::new();
        let mut slider = 5.0_f32;
        let mut map_center = egui::Pos2::ZERO;
        // 0: 포커스 요청, 1·2: `before`, 3: 키 누르기, 5·6: `after`. 포커스 요청은 다음 프레임에
        // 적용된다. 키를 누르고 `after` 뒤에도 몇 프레임은 돌아야 팬을 볼 수 있다.
        const KEY_FRAME: usize = 3;
        const AFTER_FRAME: usize = KEY_FRAME + 2;
        assert!(
            key.is_none() || frames > AFTER_FRAME + 3,
            "키를 누른 뒤 돌릴 프레임이 모자란다: {frames}"
        );
        let click = |map_center: egui::Pos2, pressed: bool| {
            assert_ne!(map_center, egui::Pos2::ZERO, "맵 가운데를 찾지 못했다");
            egui::Event::PointerButton {
                pos: map_center,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }
        };
        for frame in 0..frames {
            let events = match (frame, before, key, after) {
                (
                    AFTER_FRAME,
                    _,
                    Some(_),
                    After::ReleaseModifiers
                    | After::ReleaseModifiersThenRepress
                    | After::ReleaseModifiersThenRepressInOneFrame,
                ) => vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
                (f, _, Some((key, _)), After::ReleaseModifiersThenRepress)
                    if f == AFTER_FRAME + 1 =>
                {
                    vec![key_event(key, false, egui::Modifiers::NONE)]
                }
                (f, _, Some((key, _)), After::ReleaseModifiersThenRepress)
                    if f == AFTER_FRAME + 2 =>
                {
                    vec![key_event(key, true, egui::Modifiers::NONE)]
                }
                (f, _, Some((key, _)), After::ReleaseModifiersThenRepressInOneFrame)
                    if f == AFTER_FRAME + 1 =>
                {
                    vec![
                        key_event(key, false, egui::Modifiers::NONE),
                        key_event(key, true, egui::Modifiers::NONE),
                    ]
                }
                (AFTER_FRAME, _, Some(_), After::ClickMap) => vec![
                    egui::Event::PointerMoved(map_center),
                    click(map_center, true),
                ],
                (f, _, Some(_), After::ClickMap) if f == AFTER_FRAME + 1 => {
                    vec![click(map_center, false)]
                }
                (1, Before::ClickMap, _, _) => vec![
                    egui::Event::PointerMoved(map_center),
                    click(map_center, true),
                ],
                (2, Before::ClickMap, _, _) => vec![click(map_center, false)],
                (1, Before::Tab, _, _) => {
                    vec![key_event(egui::Key::Tab, true, egui::Modifiers::NONE)]
                }
                (2, Before::Tab, _, _) => {
                    vec![key_event(egui::Key::Tab, false, egui::Modifiers::NONE)]
                }
                (
                    KEY_FRAME,
                    _,
                    Some((key, modifiers)),
                    After::TapThenReleaseModifiersInOneFrame,
                ) => {
                    vec![
                        egui::Event::ModifiersChanged(modifiers),
                        key_event(key, true, modifiers),
                        key_event(key, false, modifiers),
                        egui::Event::ModifiersChanged(egui::Modifiers::NONE),
                    ]
                }
                (
                    AFTER_FRAME,
                    _,
                    Some((key, modifiers)),
                    After::RepressWithModifiersThenReleaseThemInOneFrame,
                ) => {
                    vec![
                        key_event(key, false, modifiers),
                        key_event(key, true, modifiers),
                        egui::Event::ModifiersChanged(egui::Modifiers::NONE),
                    ]
                }
                (
                    KEY_FRAME,
                    _,
                    Some((key, modifiers)),
                    After::PressThenReleaseModifiersInOneFrame,
                ) => vec![
                    egui::Event::ModifiersChanged(modifiers),
                    key_event(key, true, modifiers),
                    egui::Event::ModifiersChanged(egui::Modifiers::NONE),
                ],
                (
                    KEY_FRAME,
                    _,
                    Some((key, modifiers)),
                    After::TapThenPressWithModifiersInOneFrame,
                ) => vec![
                    key_event(key, true, egui::Modifiers::NONE),
                    key_event(key, false, egui::Modifiers::NONE),
                    egui::Event::ModifiersChanged(modifiers),
                    key_event(key, true, modifiers),
                    egui::Event::ModifiersChanged(egui::Modifiers::NONE),
                ],
                (AFTER_FRAME, _, Some(_), After::TapAltWhileHeldInOneFrame) => vec![
                    egui::Event::ModifiersChanged(egui::Modifiers::ALT),
                    egui::Event::ModifiersChanged(egui::Modifiers::NONE),
                ],
                (KEY_FRAME, _, Some((key, _)), After::PressThenAltThenReleaseBothInOneFrame) => {
                    vec![
                        key_event(key, true, egui::Modifiers::NONE),
                        egui::Event::ModifiersChanged(egui::Modifiers::ALT),
                        key_event(key, false, egui::Modifiers::ALT),
                        egui::Event::ModifiersChanged(egui::Modifiers::NONE),
                    ]
                }
                (AFTER_FRAME, _, Some((key, _)), After::ReleaseKey) => {
                    vec![key_event(key, false, egui::Modifiers::NONE)]
                }
                (KEY_FRAME, _, Some((key, modifiers)), After::TapInOneFrame) => vec![
                    egui::Event::ModifiersChanged(modifiers),
                    key_event(key, true, modifiers),
                    key_event(key, false, modifiers),
                ],
                // 실제 창처럼 수정자 상태를 먼저 알리고 키를 누른다.
                (KEY_FRAME, _, Some((key, modifiers)), _) => vec![
                    egui::Event::ModifiersChanged(modifiers),
                    key_event(key, true, modifiers),
                ],
                _ => Vec::new(),
            };
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 1400.0),
                )),
                events,
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    if widgets {
                        let edit = ui.add(egui::TextEdit::singleline(&mut text));
                        let button = ui.button("버튼");
                        let rail = ui.add(egui::Slider::new(&mut slider, 0.0..=10.0));
                        if frame == 0 {
                            match focus {
                                Focus::None => {}
                                Focus::Text => edit.request_focus(),
                                Focus::Button => button.request_focus(),
                                Focus::Slider => rail.request_focus(),
                            }
                        }
                    }
                    render_viewport(ui, &mut state);
                });
            });
            // 렌더 결과가 없으므로 뷰포트 가운데에 대기 글자가 있다. 그 자리가 맵 가운데다.
            if let Some(center) = out.shapes.iter().find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text() == VIEWPORT_WAITING => {
                    Some(c.shape.visual_bounding_rect().center())
                }
                _ => None,
            }) {
                map_center = center;
            }
            out.drop_without_applying_deltas();
        }
        Pan {
            moved: (state.camera.center - start).length(),
            delta: state.camera.center - start,
            velocity: state.camera_key_velocity,
            slider,
        }
    }

    /// 위젯이 있는 화면에서, 처음 관성 없이 12 프레임.
    fn pan(focus: Focus, before: Before, key: egui::Key, modifiers: egui::Modifiers) -> Pan {
        pan_then(focus, before, key, modifiers, After::Nothing)
    }

    fn pan_then(
        focus: Focus,
        before: Before,
        key: egui::Key,
        modifiers: egui::Modifiers,
        after: After,
    ) -> Pan {
        pan_with_key(
            true,
            focus,
            before,
            Some((key, modifiers)),
            after,
            glam::Vec2::ZERO,
            12,
        )
    }

    const NO_MODS: egui::Modifiers = egui::Modifiers::NONE;

    /// 입력칸에 포커스가 있는 동안 WASD·방향키는 맵 카메라를 움직이지 않는다. 포커스가 없으면 같은
    /// 키로 카메라가 움직인다(대조군).
    #[test]
    fn text_field_focus_keeps_wasd_and_arrows_off_the_map() {
        for key in [egui::Key::D, egui::Key::ArrowRight] {
            assert!(
                pan(Focus::None, Before::Nothing, key, NO_MODS).moved > 0.0,
                "포커스 없이 {key:?} 로 카메라가 움직이지 않았다"
            );
            assert_eq!(
                pan(Focus::Text, Before::Nothing, key, NO_MODS).moved,
                0.0,
                "입력칸에 포커스가 있는데 {key:?} 로 카메라가 움직였다"
            );
        }
    }

    /// 입력칸 밖(맵)을 클릭하면 입력칸 포커스가 풀려 다시 키보드로 움직인다.
    #[test]
    fn clicking_the_map_gives_the_keys_back() {
        let pan = pan(Focus::Text, Before::ClickMap, egui::Key::D, NO_MODS);
        assert!(
            pan.moved > 0.0,
            "맵을 클릭한 뒤에도 D 로 카메라가 움직이지 않았다"
        );
    }

    /// 포커스된 슬라이더(실제로는 Tab 으로 고른다. 여기서는 `request_focus`)를 방향키로 움직이면
    /// 슬라이더만 움직이고 맵은 그대로다(#252 리뷰).
    #[test]
    fn arrow_keys_on_a_focused_slider_do_not_pan_the_map() {
        let pan = pan(
            Focus::Slider,
            Before::Nothing,
            egui::Key::ArrowRight,
            NO_MODS,
        );
        assert!(
            pan.slider > 5.0,
            "슬라이더가 → 를 받지 못했다: {}",
            pan.slider
        );
        assert_eq!(pan.moved, 0.0, "슬라이더를 움직이는데 카메라도 움직였다");
    }

    /// 버튼처럼 글자를 받지 않는 위젯에 포커스가 있으면 방향키만 양보하고 WASD 로는 움직인다
    /// (#253 리뷰).
    #[test]
    fn a_focused_button_leaves_wasd_to_the_map() {
        assert!(
            pan(Focus::Button, Before::Nothing, egui::Key::D, NO_MODS).moved > 0.0,
            "버튼에 포커스가 있다고 D 로 카메라가 움직이지 않았다"
        );
        assert_eq!(
            pan(
                Focus::Button,
                Before::Nothing,
                egui::Key::ArrowRight,
                NO_MODS
            )
            .moved,
            0.0,
            "포커스된 버튼이 있는데 → 로 카메라가 움직였다"
        );
    }

    /// 뷰포트는 Tab 정지점이 아니다. 뷰포트만 있는 화면에서 Tab 을 눌러도 방향키로 움직인다
    /// (#253 리뷰: 뷰포트가 포커스를 받으면 자기 포커스에 키보드 이동이 막혔다).
    #[test]
    fn tab_does_not_focus_the_viewport() {
        let alone = pan_with_key(
            false,
            Focus::None,
            Before::Tab,
            Some((egui::Key::ArrowRight, NO_MODS)),
            After::Nothing,
            glam::Vec2::ZERO,
            12,
        );
        assert!(alone.moved > 0.0, "Tab 뒤에 → 로 카메라가 움직이지 않았다");
        // 대조군: 위젯이 있으면 같은 Tab 이 첫 입력칸에 포커스를 주어 → 가 막힌다. Tab 이 이
        // 하네스에서 실제로 포커스를 옮긴다는 것을 보인다.
        let tabbed = pan(Focus::None, Before::Tab, egui::Key::ArrowRight, NO_MODS);
        assert_eq!(tabbed.moved, 0.0, "Tab 으로 입력칸에 포커스가 가지 않았다");
    }

    /// Alt+←/→ 는 트리 기록 이동이라 맵을 움직이지 않는다(#252 리뷰). Alt+↑ 와 Alt+D 는 그대로
    /// 움직인다(대조군, #253 리뷰).
    #[test]
    fn alt_arrows_for_tree_history_do_not_pan_the_map() {
        for key in [egui::Key::ArrowLeft, egui::Key::ArrowRight] {
            let pan = pan(Focus::None, Before::Nothing, key, egui::Modifiers::ALT);
            assert_eq!(pan.moved, 0.0, "Alt+{key:?} 로 카메라가 움직였다");
        }
        for key in [egui::Key::ArrowUp, egui::Key::D] {
            let pan = pan(Focus::None, Before::Nothing, key, egui::Modifiers::ALT);
            assert!(pan.moved > 0.0, "Alt+{key:?} 로 카메라가 움직이지 않았다");
        }
    }

    /// 포커스가 입력칸으로 넘어가기 전에 생긴 관성은 막지 않고 원래대로 줄어들어 멈춘다(의도).
    #[test]
    fn inertia_from_before_the_focus_change_decays_and_stops() {
        let pan = pan_with_key(
            true,
            Focus::Text,
            Before::Nothing,
            None,
            After::Nothing,
            glam::vec2(10.0, 0.0),
            80,
        );
        assert!(pan.moved > 0.0, "관성으로 움직이지 않았다");
        assert_eq!(pan.velocity, glam::Vec2::ZERO, "관성이 멈추지 않았다");
    }

    /// 여덟 키가 각자 맞는 방향으로 움직인다(화면 위가 월드 y 감소, #253 리뷰).
    #[test]
    fn each_pan_key_moves_its_own_way() {
        use egui::Key;
        for (key, way) in [
            (Key::A, glam::vec2(-1.0, 0.0)),
            (Key::D, glam::vec2(1.0, 0.0)),
            (Key::W, glam::vec2(0.0, -1.0)),
            (Key::S, glam::vec2(0.0, 1.0)),
            (Key::ArrowLeft, glam::vec2(-1.0, 0.0)),
            (Key::ArrowRight, glam::vec2(1.0, 0.0)),
            (Key::ArrowUp, glam::vec2(0.0, -1.0)),
            (Key::ArrowDown, glam::vec2(0.0, 1.0)),
        ] {
            let delta = pan(Focus::None, Before::Nothing, key, NO_MODS).delta;
            assert!(
                delta.length() > 0.0 && delta.normalize().dot(way) > 0.99,
                "{key:?} 가 {way:?} 쪽으로 움직이지 않았다: {delta:?}"
            );
        }
    }

    /// Alt+→ 에서 Alt 를 먼저 떼도, 아직 눌린 → 로 맵이 움직이지 않는다(#253 리뷰).
    #[test]
    fn releasing_alt_first_does_not_pan_with_the_same_press() {
        let pan = pan_then(
            Focus::None,
            Before::Nothing,
            egui::Key::ArrowRight,
            egui::Modifiers::ALT,
            After::ReleaseModifiers,
        );
        assert_eq!(pan.moved, 0.0, "Alt 를 먼저 뗐더니 → 로 카메라가 움직였다");
    }

    /// Alt+→ 뒤에 Alt 를 떼고 → 를 뗐다가 다시 누르면, 새 누름이라 맵이 움직인다. 떼고 다시 누르는
    /// 사이가 한 프레임 안이어도 그렇다(Windows 에서 0~5ms 재입력이 무시됐다).
    #[test]
    fn pressing_the_key_again_after_alt_pans_the_map() {
        for after in [
            After::ReleaseModifiersThenRepress,
            After::ReleaseModifiersThenRepressInOneFrame,
        ] {
            let pan = pan_then(
                Focus::None,
                Before::Nothing,
                egui::Key::ArrowRight,
                egui::Modifiers::ALT,
                after,
            );
            assert!(
                pan.delta.x > 0.0,
                "Alt 를 떼고 → 를 다시 눌렀는데 움직이지 않았다"
            );
        }
    }

    /// 한 프레임 안에 누르고 뗀 짧은 탭도 맵을 움직인다. 입력칸에 포커스가 있으면 움직이지 않는다.
    #[test]
    fn a_tap_inside_one_frame_pans_unless_typing() {
        let tap = pan_then(
            Focus::None,
            Before::Nothing,
            egui::Key::D,
            NO_MODS,
            After::TapInOneFrame,
        );
        assert!(tap.delta.x > 0.0, "짧은 탭으로 맵이 움직이지 않았다");
        let typing = pan_then(
            Focus::Text,
            Before::Nothing,
            egui::Key::D,
            NO_MODS,
            After::TapInOneFrame,
        );
        assert_eq!(typing.moved, 0.0, "입력칸에서 친 D 로 맵이 움직였다");
    }

    /// Alt 와 겹친 →누름은 한 프레임 안에서 Alt 를 떼도 맵을 움직이지 않는다. Alt+→ 를 톡 친 경우와,
    /// 쥐고 있던 → 를 Alt 와 함께 다시 누르고 Alt 를 뗀 경우다.
    #[test]
    fn an_arrow_pressed_with_alt_does_not_pan_within_one_frame() {
        for after in [
            After::TapThenReleaseModifiersInOneFrame,
            After::RepressWithModifiersThenReleaseThemInOneFrame,
        ] {
            let pan = pan_then(
                Focus::None,
                Before::Nothing,
                egui::Key::ArrowRight,
                egui::Modifiers::ALT,
                after,
            );
            assert_eq!(pan.moved, 0.0, "Alt 와 함께 누른 → 로 맵이 움직였다");
        }
    }

    /// 한 프레임 안의 순서도 본다. Alt+→ 를 누르고 Alt 만 떼거나, → 를 톡 친 뒤 Alt+→ 를 누르고 Alt 를
    /// 떼거나, 쥔 → 위로 Alt 를 톡 쳐도 그 → 누름으로는 더 움직이지 않는다.
    #[test]
    fn alt_overlaps_inside_one_frame_stop_the_arrow() {
        let pan = |modifiers, after| {
            pan_then(
                Focus::None,
                Before::Nothing,
                egui::Key::ArrowRight,
                modifiers,
                after,
            )
        };
        let pressed = pan(
            egui::Modifiers::ALT,
            After::PressThenReleaseModifiersInOneFrame,
        );
        assert_eq!(pressed.moved, 0.0, "Alt+→ 에서 Alt 만 뗐는데 움직였다");
        let tap = pan(NO_MODS, After::TapInOneFrame);
        assert!(tap.moved > 0.0, "Alt 없이 친 → 탭으로 움직이지 않았다");
        let tap_then_alt = pan(
            egui::Modifiers::ALT,
            After::TapThenPressWithModifiersInOneFrame,
        );
        assert_eq!(
            tap_then_alt.moved, tap.moved,
            "톡 친 탭은 그만큼만 움직이고, 뒤이은 Alt+→ 누름으로는 움직이지 않아야 한다"
        );
        let overlapped_tap = pan(NO_MODS, After::PressThenAltThenReleaseBothInOneFrame);
        assert_eq!(
            overlapped_tap.moved, 0.0,
            "한 프레임 안에 Alt 와 겹친 → 탭으로 움직였다"
        );
        let released = pan(NO_MODS, After::ReleaseKey);
        let alt_tapped = pan(NO_MODS, After::TapAltWhileHeldInOneFrame);
        assert!(released.moved > 0.0);
        assert_eq!(
            alt_tapped.moved, released.moved,
            "쥔 → 위로 Alt 를 톡 쳤는데 뗀 것보다 더 움직였다"
        );
    }

    /// 입력칸에서 D 를 누른 채 맵을 클릭해 포커스가 풀려도, 같은 누름으로는 움직이지 않는다.
    #[test]
    fn a_key_held_while_typing_does_not_pan_after_the_click() {
        let pan = pan_then(
            Focus::Text,
            Before::Nothing,
            egui::Key::D,
            NO_MODS,
            After::ClickMap,
        );
        assert_eq!(
            pan.moved, 0.0,
            "입력칸에서 누른 D 로 클릭 뒤 카메라가 움직였다"
        );
    }

    /// 머리가 뷰포트 위로 나간 몹의 이름과, 끝이 뷰포트 밖인 스카이웨일의 이름도 뷰포트 안에 다 보인다.
    #[test]
    fn names_at_the_edge_stay_inside_the_picture() {
        let after = input_on_the_picture(
            |state| {
                let center = state.camera.center;
                let (half_w, half_h) = (
                    state.viewport_size.0 as f32 / 2.0 / state.camera.zoom,
                    state.viewport_size.1 as f32 / 2.0 / state.camera.zoom,
                );
                // 발은 위 가장자리에서 10px 아래, 머리(높이 40)는 30px 위로 나간다.
                let feet_y = (center.y - half_h + 10.0 / state.camera.zoom) as i32;
                state.map_lifes = vec![crate::life::LifeView {
                    name: Some("꼭대기".to_owned()),
                    x: center.x as i32,
                    y: feet_y,
                    position_x: center.x,
                    position_y: feet_y as f32,
                    animation: crate::life::LifeAnimation {
                        frames: vec![crate::life::LifeFrame {
                            width: 40,
                            height: 40,
                            rgba: vec![255; 40 * 40 * 4],
                            origin: (20, 40),
                        }],
                        delays: vec![100],
                    },
                    ..Default::default()
                }];
                let (x, y) = (center.x as i32, center.y as i32);
                state.current_map = Some(wz_db::map::MapData {
                    sky_whales: vec![wz_db::map::SkyWhale {
                        name: "먼고래".to_owned(),
                        start: (x, y),
                        end: (x + (half_w * 4.0) as i32, y),
                        // 실제 데이터의 폭. 선은 셋이지만 이름은 하나여야 한다.
                        width: 60,
                        ..Default::default()
                    }],
                    ..Default::default()
                });
            },
            |_| Vec::new(),
        );
        let inside = after.picture.expand(0.5);
        for name in ["꼭대기", "먼고래"] {
            let rects: Vec<egui::Rect> = after
                .shapes
                .iter()
                .filter_map(|c| match &c.shape {
                    egui::Shape::Text(t) if t.galley.text() == name => {
                        Some(c.shape.visual_bounding_rect())
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(
                rects.len(),
                1,
                "{name} 이름이 한 번만 그려져야 한다: {rects:?}"
            );
            let rect = rects[0];
            assert!(
                inside.contains_rect(rect),
                "{name} 이름이 뷰포트 밖으로 나가 잘린다: 글자={rect:?} 그림={:?}",
                after.picture
            );
            // 그냥 안에만 있으면 안 되고, 잘린 자리(맨 위, 오른쪽 끝)에 붙어 있어야 한다. 도형의
            // 경계는 글자 획이라 줄 높이의 여백만큼 안쪽에 있다.
            match name {
                "꼭대기" => assert!(
                    rect.top() - after.picture.top() <= 4.0,
                    "꼭대기 이름이 위 가장자리에 붙지 않았다: 글자={rect:?} 그림={:?}",
                    after.picture
                ),
                _ => assert!(
                    after.picture.right() - rect.right() <= 4.0,
                    "먼고래 이름이 보이는 경로 끝에 있지 않다: 글자={rect:?} 그림={:?}",
                    after.picture
                ),
            }
        }
    }

    /// 이름은 지금 그려지는 몸을 따른다. 배치 점이 뷰포트 밖이어도 몸이 걸쳐 있으면 이름을 그리고,
    /// 몸이 다 나갔으면 그리지 않는다(#251 리뷰).
    #[test]
    fn names_follow_the_drawn_body() {
        let after = input_on_the_picture(
            |state| {
                let center = state.camera.center;
                let zoom = state.camera.zoom;
                let half_w = state.viewport_size.0 as f32 / 2.0 / zoom;
                let life =
                    |name: &str, spawn_x: f32, body_x: f32, origin_x: i32| crate::life::LifeView {
                        name: Some(name.to_owned()),
                        x: spawn_x as i32,
                        y: center.y as i32,
                        position_x: body_x,
                        position_y: center.y,
                        animation: crate::life::LifeAnimation {
                            frames: vec![crate::life::LifeFrame {
                                width: 40,
                                height: 40,
                                rgba: vec![255; 40 * 40 * 4],
                                origin: (origin_x, 40),
                            }],
                            delays: vec![100],
                        },
                        ..Default::default()
                    };
                // 왼쪽 가장자리 밖 5px 에 선 몹: 몸(폭 40)의 15px 는 보인다.
                let edge = center.x - half_w - 5.0 / zoom;
                state.map_lifes = vec![
                    life("걸친", edge, edge, 20),
                    life("걸어온", center.x + half_w * 5.0, center.x, 20),
                    life("나간", center.x, center.x - half_w - 100.0, 20),
                    // origin 이 왼쪽 끝인 프레임: 몸은 배치 점 오른쪽으로 40 만큼 그려진다.
                    life("왼쪽기준", center.x, center.x, 0),
                ];
            },
            |_| Vec::new(),
        );
        let drawn = |name: &str| {
            after.shapes.iter().find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text() == name => {
                    Some(c.shape.visual_bounding_rect())
                }
                _ => None,
            })
        };
        let inside = after.picture.expand(0.5);
        let edge = drawn("걸친").expect("몸이 걸친 몹의 이름이 없다");
        assert!(inside.contains_rect(edge), "이름이 잘린다: {edge:?}");
        let walked = drawn("걸어온").expect("걸어 들어온 몹의 이름이 없다");
        assert!(
            (walked.center().x - after.picture.center().x).abs() < 2.0,
            "이름이 몸 위에 있지 않다: {walked:?}"
        );
        assert!(drawn("나간").is_none(), "몸이 안 보이는데 이름이 있다");
        let left = drawn("왼쪽기준").expect("왼쪽기준 몹의 이름이 없다");
        let body_center = after.picture.center().x + 20.0 * after.state.camera.zoom;
        assert!(
            (left.center().x - body_center).abs() < 2.0,
            "이름이 몸 가운데가 아니다: 글자={left:?} 몸 가운데 x={body_center}"
        );
    }

    #[test]
    fn segments_are_clipped_to_the_rect() {
        let rect = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(10.0, 10.0));
        let (a, b) = clip_segment(egui::pos2(5.0, 5.0), egui::pos2(25.0, 5.0), rect).unwrap();
        assert_eq!((a, b), (egui::pos2(5.0, 5.0), egui::pos2(10.0, 5.0)));
        let (a, b) = clip_segment(egui::pos2(-10.0, 5.0), egui::pos2(20.0, 5.0), rect).unwrap();
        assert_eq!((a, b), (egui::pos2(0.0, 5.0), egui::pos2(10.0, 5.0)));
        assert!(clip_segment(egui::pos2(-5.0, -5.0), egui::pos2(-1.0, 20.0), rect).is_none());
        assert!(clip_segment(egui::pos2(20.0, 5.0), egui::pos2(30.0, 5.0), rect).is_none());
    }
}

#[cfg(test)]
pub(crate) use viewport_render_tests::render_lock;

#[cfg(test)]
mod viewport_render_tests {
    use super::*;

    /// 기본 카메라(가운데 256,256, 512×512)가 보는 곳 안에 놓는다. 카메라를 오른쪽으로 120
    /// 옮겨도 일부가 보인다. 배경(`back`)은 월드 (0,0) 부터 64×64 다.
    fn layer(rgba: [u8; 4]) -> crate::state::MapLayerImage {
        crate::state::MapLayerImage {
            tile: false,
            x: 156,
            y: 156,
            width: 200,
            height: 200,
            rgba: rgba.repeat(200 * 200),
        }
    }

    fn back() -> Option<(u32, u32, Vec<u8>)> {
        Some((64, 64, [20, 120, 40, 255].repeat(64 * 64)))
    }

    /// 렌더 장치는 프로세스에 하나라, 그리는 시험이 서로 끼어들면 올린 그림이 바뀌어 결과가 흔들린다.
    /// 그리는 시험은 이 잠금을 잡고 차례로 돈다.
    pub(crate) fn render_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// 렌더 장치가 없는 곳(그래픽 드라이버 없는 Linux CI)에서는 `None`.
    fn pixels(state: &mut AppState) -> Option<Vec<u8>> {
        match render_viewport_pixels(state) {
            ViewportPixels::Rendered { rgba, .. } => Some(rgba),
            ViewportPixels::NoDevice => {
                eprintln!("렌더 장치가 없어 그림 비교를 건너뛴다");
                None
            }
            ViewportPixels::DeviceDropped => {
                panic!("읽어 오기를 실패시키지 않았는데 장치를 버렸다")
            }
        }
    }

    /// 장치를 한 번 버리게 한 뒤 새 장치로 그린다.
    fn fresh(setup: impl Fn(&mut AppState)) -> Option<Vec<u8>> {
        let mut state = AppState::default();
        setup(&mut state);
        state.viewport_fail_next_readback = true;
        match render_viewport_pixels(&mut state) {
            ViewportPixels::NoDevice => return None,
            ViewportPixels::DeviceDropped => {}
            ViewportPixels::Rendered { .. } => panic!("읽어 오기를 실패시켰는데 그렸다"),
        }
        pixels(&mut state)
    }

    #[test]
    fn the_kept_device_draws_what_a_fresh_one_draws() {
        let _serial = render_lock();
        let setup = |state: &mut AppState| {
            state.map_back_image = back();
            state.map_layer_images = vec![layer([200, 30, 30, 255])];
        };
        let mut state = AppState::default();
        setup(&mut state);
        let Some(first) = pixels(&mut state) else {
            return;
        };
        state.camera.center.x += 120.0;
        let moved = pixels(&mut state).unwrap();
        assert_ne!(first, moved, "카메라를 옮겼는데 그림이 같다");
        let expected = fresh(|s| {
            setup(s);
            s.camera.center.x += 120.0;
        })
        .unwrap();
        assert!(
            moved == expected,
            "계속 쓴 장치의 그림이 새로 그린 그림과 다르다"
        );
    }

    #[test]
    fn new_pictures_replace_the_old_ones() {
        let _serial = render_lock();
        let mut state = AppState {
            map_layer_images: vec![layer([200, 30, 30, 255])],
            ..Default::default()
        };
        let Some(red) = pixels(&mut state) else {
            return;
        };
        state.map_layer_images = vec![layer([30, 30, 200, 255])];
        state.invalidate_viewport_assets();
        let blue = pixels(&mut state).unwrap();
        assert_ne!(red, blue, "그림을 바꿨는데 예전 그림이 그대로다");
        let expected = fresh(|s| s.map_layer_images = vec![layer([30, 30, 200, 255])]).unwrap();
        assert!(blue == expected, "바꾼 그림이 새로 그린 그림과 다르다");
    }

    #[test]
    fn tiles_that_arrive_after_the_first_frame_are_drawn() {
        let _serial = render_lock();
        // 맵을 열면 배경이 먼저 오고, 타일·오브젝트는 워커에서 늦게 온다(`poll_map_images`).
        let mut state = AppState {
            map_back_image: back(),
            ..Default::default()
        };
        let Some(back_only) = pixels(&mut state) else {
            return;
        };
        state.map_layer_images = vec![layer([200, 30, 30, 255])];
        state.invalidate_viewport_assets();
        let with_tiles = pixels(&mut state).unwrap();
        assert_ne!(back_only, with_tiles, "늦게 온 타일이 그려지지 않았다");
        let expected = fresh(|s| {
            s.map_back_image = back();
            s.map_layer_images = vec![layer([200, 30, 30, 255])];
        })
        .unwrap();
        assert!(
            with_tiles == expected,
            "늦게 온 타일 그림이 새로 그린 그림과 다르다"
        );
    }

    /// 이 환경에서 렌더 장치를 만들 수 있는지.
    fn device_available() -> bool {
        !matches!(
            render_viewport_pixels(&mut AppState::default()),
            ViewportPixels::NoDevice
        )
    }

    /// `render_viewport` 한 프레임. 그 프레임이 다시 그리기를 요청했는지 돌려준다.
    fn viewport_frame(ctx: &egui::Context, state: &mut AppState) -> bool {
        viewport_frame_at(ctx, state, 0.0)
    }

    /// `time`(초) 에 그리는 `viewport_frame`.
    fn viewport_frame_at(ctx: &egui::Context, state: &mut AppState, time: f64) -> bool {
        let input = egui::RawInput {
            time: Some(time),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| render_viewport(ui, state));
        });
        out.drop_without_applying_deltas();
        ctx.has_requested_repaint()
    }

    /// 읽어 오기가 실패해 장치를 버리면, 애니메이션이 없는 맵이라도 한 번 다시 그리기를 요청해 새
    /// 장치로 그린다.
    #[test]
    fn a_dropped_device_is_replaced_on_the_next_frame() {
        let _serial = render_lock();
        if !device_available() {
            eprintln!("렌더 장치가 없어 복구 시험을 건너뛴다");
            return;
        }
        let ctx = egui::Context::default();
        let mut state = AppState {
            map_layer_images: vec![layer([200, 30, 30, 255])],
            viewport_fail_next_readback: true,
            ..Default::default()
        };
        let repaint = viewport_frame(&ctx, &mut state);
        assert!(state.viewport_texture.is_none());
        assert!(repaint, "장치를 버린 뒤 다시 그리기를 요청하지 않았다");
        assert!(state.viewport_dirty);
        viewport_frame(&ctx, &mut state);
        assert!(
            state.viewport_texture.is_some(),
            "새 장치로 다시 그리지 않았다"
        );
        assert!(!state.viewport_recovering);
    }

    /// 다시 그리기도 실패하면 더 요청하지 않는다. 맵 그림이 바뀐 뒤 또 장치를 잃으면 다시 한 번
    /// 요청한다.
    #[test]
    fn a_failed_retry_waits_and_new_pictures_retry_again() {
        let _serial = render_lock();
        if !device_available() {
            eprintln!("렌더 장치가 없어 복구 시험을 건너뛴다");
            return;
        }
        let ctx = egui::Context::default();
        let mut state = AppState {
            map_layer_images: vec![layer([200, 30, 30, 255])],
            viewport_fail_next_readback: true,
            ..Default::default()
        };
        assert!(viewport_frame_at(&ctx, &mut state, 0.0));
        state.viewport_fail_next_readback = true;
        viewport_frame_at(&ctx, &mut state, 0.1);
        assert!(state.viewport_retry_at.is_some());
        // 움직이는 맵처럼 곧바로 또 그려도, 기다리는 동안은 장치를 다시 만들지 않는다(실패 훅이 그대로
        // 남는다).
        state.viewport_fail_next_readback = true;
        state.viewport_dirty = true;
        viewport_frame_at(&ctx, &mut state, 0.2);
        assert!(
            state.viewport_fail_next_readback,
            "다시 그리기가 실패한 뒤 곧바로 또 그리려 했다"
        );
        // 기다린 뒤에는 다시 시도해 그린다.
        state.viewport_fail_next_readback = false;
        viewport_frame_at(&ctx, &mut state, 0.2 + VIEWPORT_RETRY_SECONDS);
        assert!(state.viewport_retry_at.is_none());
        assert!(!state.viewport_recovering);
        assert_eq!(
            state.viewport_retries, 0,
            "그린 뒤에도 다시 시도 횟수가 남았다"
        );
        // 새 맵을 열어 그림이 바뀌고, 또 장치를 잃으면 한 번 다시 그리기를 요청한다.
        state.map_layer_images = vec![layer([30, 30, 200, 255])];
        state.invalidate_viewport_assets();
        state.viewport_dirty = true;
        state.viewport_fail_next_readback = true;
        assert!(viewport_frame_at(&ctx, &mut state, 3.0));
        state.viewport_fail_next_readback = true;
        viewport_frame_at(&ctx, &mut state, 3.1);
        // 기다리는 중에 그림이 바뀌면 기다리지 않고 바로 그린다.
        assert!(state.viewport_retry_at.is_some());
        state.map_layer_images = vec![layer([30, 200, 30, 255])];
        state.invalidate_viewport_assets();
        state.viewport_dirty = true;
        viewport_frame_at(&ctx, &mut state, 3.2);
        assert!(state.viewport_texture.is_some());
        assert!(!state.viewport_recovering);
    }

    /// 다시 그리기가 계속 실패하면 `VIEWPORT_RETRIES` 번만 시간을 두고 다시 해 보고, 그 뒤에는 시간이
    /// 지나도 장치를 다시 만들지 않는다. 그림이 바뀌면 다시 시도한다.
    #[test]
    fn failed_retries_stop_until_new_pictures() {
        let _serial = render_lock();
        if !device_available() {
            eprintln!("렌더 장치가 없어 복구 시험을 건너뛴다");
            return;
        }
        let ctx = egui::Context::default();
        let mut state = AppState {
            map_layer_images: vec![layer([200, 30, 30, 255])],
            ..Default::default()
        };
        let mut time = 0.0;
        let mut attempts = 0;
        for _ in 0..10 {
            state.viewport_fail_next_readback = true;
            state.viewport_dirty = true;
            viewport_frame_at(&ctx, &mut state, time);
            if !state.viewport_fail_next_readback {
                attempts += 1;
            }
            time += VIEWPORT_RETRY_SECONDS + 0.1;
        }
        // 처음 한 번, 바로 다시 한 번, 시간을 둔 다시 시도 `VIEWPORT_RETRIES` 번.
        assert_eq!(attempts, 2 + VIEWPORT_RETRIES);
        // 그 뒤에도 `VIEWPORT_PARK_SECONDS` 가 지나면 한 번 더 해 본다.
        state.viewport_fail_next_readback = true;
        state.viewport_dirty = true;
        viewport_frame_at(&ctx, &mut state, time + VIEWPORT_PARK_SECONDS);
        assert!(
            !state.viewport_fail_next_readback,
            "오래 기다린 뒤에도 다시 해 보지 않았다"
        );
        time += 2.0 * VIEWPORT_PARK_SECONDS;
        state.viewport_fail_next_readback = false;
        state.invalidate_viewport_assets();
        state.viewport_dirty = true;
        viewport_frame_at(&ctx, &mut state, time);
        assert!(state.viewport_texture.is_some());
    }

    /// 복구를 기다리는 동안 다른 일(마우스 이동 등)로 프레임이 돌아도, 기다림이 끝날 때의 다시
    /// 그리기 예약이 남는다.
    #[test]
    fn a_frame_during_the_wait_keeps_the_retry_scheduled() {
        let _serial = render_lock();
        if !device_available() {
            eprintln!("렌더 장치가 없어 복구 시험을 건너뛴다");
            return;
        }
        let ctx = egui::Context::default();
        let mut state = AppState {
            map_layer_images: vec![layer([200, 30, 30, 255])],
            viewport_fail_next_readback: true,
            ..Default::default()
        };
        viewport_frame_at(&ctx, &mut state, 0.0);
        state.viewport_fail_next_readback = true;
        viewport_frame_at(&ctx, &mut state, 0.1);
        let at = state.viewport_retry_at.expect("기다리지 않는다");
        // 기다리는 중간에 다른 일로 프레임이 몇 번 돈다. 마지막 프레임이 남긴 예약을 본다.
        let mut delay = std::time::Duration::MAX;
        for time in [0.5, 1.0] {
            let input = egui::RawInput {
                time: Some(time),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| render_viewport(ui, &mut state));
            });
            delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        assert!(
            delay.as_secs_f64() <= at - 1.0 + 1e-6,
            "기다림이 끝날 때 다시 그리기가 예약되지 않았다: {delay:?}"
        );
    }

    /// 바꾼 그림을 올리지 못하면(크기가 틀린 그림) 같은 열쇠의 예전 그림도 버린다.
    #[test]
    fn a_rejected_picture_does_not_leave_the_old_one() {
        let _serial = render_lock();
        let mut state = AppState {
            map_layer_images: vec![layer([202, 32, 32, 255])],
            ..Default::default()
        };
        if pixels(&mut state).is_none() {
            return;
        }
        let uploaded = |key: GpuKey| {
            VIEWPORT_GPU
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|gpu| gpu.rc.has_texture(key))
        };
        assert!(uploaded(layer_key(0)));
        let mut broken = layer([32, 32, 202, 255]);
        broken.rgba.truncate(16);
        state.map_layer_images = vec![broken];
        state.invalidate_viewport_assets();
        pixels(&mut state).unwrap();
        assert!(
            !uploaded(layer_key(0)),
            "올리지 못한 그림 자리에 예전 그림이 남았다"
        );
        // 그림을 고쳐 다시 넣으면 다시 올린다.
        state.map_layer_images = vec![layer([32, 202, 32, 255])];
        state.invalidate_viewport_assets();
        pixels(&mut state).unwrap();
        assert!(uploaded(layer_key(0)), "고친 그림을 다시 올리지 않았다");
    }

    /// 물 그림 하나를 올리지 못해도 그 셰이더가 읽지 않는 그림이면 물을 그린다. 뒷면 물은 그림을 읽지
    /// 않고, 앞면 물은 둘째 그림이 없으면 첫 그림을 쓴다. 장치도 버리지 않는다.
    #[test]
    fn water_skips_only_the_pictures_its_shader_reads() {
        let _serial = render_lock();
        let water = |kind, textures: Vec<(u32, u32, Vec<u8>)>| crate::water::WaterLayer {
            background: crate::background::BackgroundLayer {
                alpha: 255,
                front: kind == crate::water::WaterKind::Front,
                ..Default::default()
            },
            kind,
            frames: vec![crate::water::WaterFrame { textures }],
            delays: vec![100],
            back_params: Some(wz_render::WaterBackParams {
                min_y: -400.0,
                max_y: 400.0,
                bands: [[0.2, 0.4, 0.8, 1.0]; 10],
            }),
            ..Default::default()
        };
        let good = || (64, 64, vec![150; 64 * 64 * 4]);
        let bad = || (64, 64, vec![150; 16]);
        let base = || AppState {
            map_layer_images: vec![layer([200, 30, 30, 255])],
            ..Default::default()
        };
        // `pixels` 는 장치를 버리면 실패한다.
        let draw = |water| {
            pixels(&mut AppState {
                map_waters: vec![water],
                ..base()
            })
        };
        // 뒷면 물은 그림이 하나도 없어도 셰이더를 돌린다. 앞면 물은 첫 그림이 있어야 한다.
        use crate::water::WaterKind::{Back, Front};
        let (a, b) = (water_key(0, 0, 0), water_key(0, 0, 1));
        assert_eq!(
            water_pass_keys(Back, vec![a, b], |_| false),
            Some(vec![a, b])
        );
        assert_eq!(water_pass_keys(Front, vec![a, b], |_| false), None);
        assert_eq!(
            water_pass_keys(Front, vec![a, b], |key| key == a),
            Some(vec![a, a, WATER_SCENE_KEY])
        );
        if !device_available() {
            return;
        }
        assert!(draw(water(Back, vec![bad()])).is_some());
        // 앞면 물: 둘째 그림이 없으면 첫 그림을 쓰므로, 둘째가 첫째와 같은 물과 같게 그린다.
        let front = draw(water(crate::water::WaterKind::Front, vec![good(), bad()])).unwrap();
        let same = draw(water(crate::water::WaterKind::Front, vec![good(), good()])).unwrap();
        assert!(front == same, "둘째 그림이 없다고 앞면 물을 건너뛰었다");
        // 앞면 물이 없어지면 장면 캡처도 버린다.
        let scene = || {
            VIEWPORT_GPU
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|gpu| gpu.rc.has_texture(WATER_SCENE_KEY))
        };
        assert!(scene());
        pixels(&mut base()).unwrap();
        assert!(!scene(), "앞면 물이 없는데 장면 캡처가 남았다");
    }

    /// 바뀌지 않은 그림은 다시 올리지 않는다. 같은 그림으로 갈아 끼워도 그렇고, 하나만 바꾸면
    /// 그것만 올린다.
    #[test]
    fn unchanged_pictures_are_not_uploaded_again() {
        let _serial = render_lock();
        let mut state = AppState {
            map_back_image: back(),
            map_layer_images: vec![layer([201, 31, 31, 255]), layer([31, 201, 31, 255])],
            ..Default::default()
        };
        let uploads = |state: &mut AppState| match render_viewport_pixels(state) {
            ViewportPixels::Rendered { uploads, .. } => Some(uploads),
            ViewportPixels::NoDevice => None,
            ViewportPixels::DeviceDropped => panic!("장치를 버렸다"),
        };
        let Some(first) = uploads(&mut state) else {
            eprintln!("렌더 장치가 없어 올리기 시험을 건너뛴다");
            return;
        };
        // 다른 시험이 같은 그림을 이미 올렸을 수 있어(배경), 적어도 이 시험만의 타일 둘은 올린다.
        assert!(first >= 2, "처음에는 그림을 올린다: {first}");
        state.camera.center.x += 50.0;
        assert_eq!(
            uploads(&mut state),
            Some(0),
            "카메라만 옮겼는데 다시 올렸다"
        );
        state.map_layer_images = vec![layer([201, 31, 31, 255]), layer([31, 201, 31, 255])];
        state.invalidate_viewport_assets();
        assert_eq!(uploads(&mut state), Some(0), "같은 그림을 다시 올렸다");
        state.map_layer_images = vec![layer([201, 31, 31, 255]), layer([91, 91, 91, 255])];
        state.invalidate_viewport_assets();
        assert_eq!(uploads(&mut state), Some(1), "바뀐 그림 하나만 올려야 한다");
    }

    fn life_frames(count: usize, shade: u8) -> crate::life::LifeAnimation {
        crate::life::LifeAnimation {
            frames: (0..count)
                .map(|f| crate::life::LifeFrame {
                    width: 10,
                    height: 10,
                    rgba: vec![shade.wrapping_add(f as u8); 10 * 10 * 4],
                    origin: (5, 5),
                })
                .collect(),
            delays: vec![100; count],
        }
    }

    /// 그림 종류마다 하나씩 둔 상태. 몹은 상태마다 하나씩, 걷기·맞기 등 프레임 수가 서기와 다르다.
    fn every_kind_state() -> AppState {
        use crate::life::{LifeState, LifeView};
        let mob = |id: i32, state: LifeState, moving: bool| LifeView {
            id,
            hp: 100,
            state,
            moving,
            animation: life_frames(1, 10),
            walk: life_frames(3, 40),
            hit: life_frames(2, 80),
            die: life_frames(4, 120),
            chase: life_frames(2, 160),
            fly: life_frames(2, 200),
            attacks: vec![life_frames(5, 220)],
            ..Default::default()
        };
        let mut state = AppState {
            map_back_image: back(),
            map_layer_images: vec![layer([200, 30, 30, 255])],
            map_lifes: vec![
                mob(0, LifeState::Alive, false),
                mob(1, LifeState::Alive, true),
                mob(2, LifeState::Hit, false),
                mob(3, LifeState::Dying, false),
                mob(4, LifeState::Dead, false),
                mob(5, LifeState::Chase, false),
                mob(6, LifeState::Fly, false),
                mob(7, LifeState::Attack, false),
            ],
            map_portals: vec![crate::portal::PortalView {
                portal_type: 2,
                animation: crate::portal::PortalAnimation {
                    frames: (0..3)
                        .map(|_| crate::portal::PortalFrame {
                            width: 8,
                            height: 8,
                            rgba: vec![90; 8 * 8 * 4],
                            origin: (4, 4),
                        })
                        .collect(),
                    delays: vec![100; 3],
                },
                ..Default::default()
            }],
            skill_view: Some(crate::skill::SkillView {
                frames: (0..2)
                    .map(|_| crate::skill::SkillFrame {
                        width: 8,
                        height: 8,
                        rgba: vec![60; 8 * 8 * 4],
                        origin: (4, 4),
                    })
                    .collect(),
                delays: vec![100; 2],
                ..Default::default()
            }),
            map_background_images: vec![crate::background::BackgroundLayer {
                frames: vec![(8, 8, vec![110; 8 * 8 * 4]), (8, 8, vec![111; 8 * 8 * 4])],
                delays: vec![100, 100],
                alpha: 255,
                ..Default::default()
            }],
            map_waters: vec![crate::water::WaterLayer {
                background: crate::background::BackgroundLayer {
                    alpha: 255,
                    ..Default::default()
                },
                frames: (0..2)
                    .map(|_| crate::water::WaterFrame {
                        textures: vec![(8, 8, vec![120; 8 * 8 * 4])],
                    })
                    .collect(),
                delays: vec![100, 100],
                ..Default::default()
            }],
            map_reactor_images: vec![
                // 두 번째 단계를 그리는 리액터.
                crate::reactor::ReactorView {
                    stages: [(0, reactor_frames(2, 130)), (1, reactor_frames(2, 131))].into(),
                    stage: 1,
                    ..Default::default()
                },
                // 맞는 중인 리액터.
                crate::reactor::ReactorView {
                    stages: [(0, reactor_frames(2, 132))].into(),
                    hits: [(0, reactor_frames(3, 133))].into(),
                    hit_stage: Some(0),
                    ..Default::default()
                },
            ],
            map_illuminants: vec![crate::illuminant::IlluminantView {
                start_anim: illuminant_frames(140),
                end_anim: illuminant_frames(141),
                size: 8,
                ..Default::default()
            }],
            ..Default::default()
        };
        state.viewport_map_dirty = true;
        state
    }

    fn reactor_frames(count: usize, shade: u8) -> crate::reactor::ReactorAnimation {
        crate::reactor::ReactorAnimation {
            frames: (0..count)
                .map(|_| crate::reactor::ReactorFrame {
                    width: 8,
                    height: 8,
                    rgba: vec![shade; 8 * 8 * 4],
                    origin: (4, 4),
                })
                .collect(),
            delays: vec![100; count],
        }
    }

    fn illuminant_frames(shade: u8) -> crate::illuminant::IlluminantAnimation {
        crate::illuminant::IlluminantAnimation {
            frames: (0..2)
                .map(|_| crate::illuminant::IlluminantFrame {
                    width: 8,
                    height: 8,
                    rgba: vec![shade; 8 * 8 * 4],
                    origin: (4, 4),
                })
                .collect(),
            delays: vec![100, 100],
        }
    }

    /// 그리는 텍스처 열쇠는 모두 올리는 목록(`for_each_viewport_texture`)에 있다. 없는 열쇠는 오류
    /// 없이 안 그려지므로, 그리기만 더하고 올리기를 잊으면 여기서 걸린다. 렌더 장치 없이 돈다. 입자는
    /// 시뮬레이션이 있어야 그려져 여기서는 빠진다(입자 열쇠는 `particle_key` 하나뿐이다).
    #[test]
    fn every_drawn_picture_is_uploaded() {
        let mut state = every_kind_state();
        let atlas = GpuKey(0);
        let mut drawn = std::collections::HashSet::new();
        // 여러 시각에서 본다. 몹 애니메이션은 시각마다 다른 프레임을 그린다.
        for millis in [0.0, 150.0, 250.0, 350.0, 450.0] {
            state.map_life_time = millis;
            state.map_portal_time = millis;
            state.skill_time = millis;
            state.map_background_time = millis;
            state.map_water_time = millis;
            state.map_illuminant_time = millis;
            state.map_reactor_time = millis / 1000.0;
            refresh_cached_layers(&mut state);
            let batch = viewport_batch(&state, atlas, [0.0, 0.0, 1.0, 1.0]);
            let mut uploaded = std::collections::HashSet::new();
            for_each_viewport_texture(&state, |key, _, _, _| {
                uploaded.insert(key);
            });
            uploaded.insert(atlas);
            assert!(
                batch.commands.len() > 8,
                "그린 것이 너무 적다: {}",
                batch.commands.len()
            );
            for command in &batch.commands {
                assert!(
                    uploaded.contains(&command.texture_key),
                    "{millis}ms 에 그린 열쇠 {:?} 를 올리지 않았다",
                    command.texture_key
                );
                drawn.insert(command.texture_key.0 / BAND_SIZE as u32);
            }
        }
        // 종류마다 한 번은 그렸다(대역 번호: 1 배경, 2 리액터, … 10 타일·오브젝트). back 은 배경이
        // 없을 때만 그리므로 여기서는 안 그린다.
        for band in [1, 2, 3, 4, 5, 6, 7, 10] {
            assert!(
                drawn.contains(&band),
                "{band} 번 대역을 한 번도 그리지 않았다: {drawn:?}"
            );
        }
        // 그린 몹 그림은 상태마다 맞는 동작의 것이다.
        let slots: Vec<usize> = (0..state.map_lifes.len())
            .map(|view| {
                let key = batch_life_key(&mut state, view);
                (key.0 as usize - LIFE_BAND as usize - view * 65_536) / MAX_FRAMES
            })
            .collect();
        type L = crate::life::LifeView;
        assert_eq!(
            slots,
            vec![
                L::SLOT_STAND,
                L::SLOT_WALK,
                L::SLOT_HIT,
                L::SLOT_DIE,
                L::SLOT_DIE,
                L::SLOT_CHASE,
                L::SLOT_FLY,
                L::SLOT_ATTACK,
            ]
        );
    }

    /// `view` 번째 몹을 그릴 때 쓰는 열쇠.
    fn batch_life_key(state: &mut AppState, view: usize) -> GpuKey {
        state.map_life_time = 0.0;
        refresh_cached_layers(state);
        let batch = viewport_batch(state, GpuKey(0), [0.0, 0.0, 1.0, 1.0]);
        let low = life_key(view, 0, 0).0;
        batch
            .commands
            .iter()
            .map(|command| command.texture_key)
            .find(|key| key.0 >= low && key.0 < low + 65_536)
            .expect("몹을 그리지 않았다")
    }

    /// 스킬 미리보기는 따로 살핀다. 스킬 그림이 바뀌면(같은 열쇠의 픽셀이 바뀐 것 포함) 그것만 다시
    /// 올리고, 맵 그림 묶음에는 스킬 그림이 없다.
    #[test]
    fn a_new_skill_uploads_only_the_skill() {
        let mut state = every_kind_state();
        let (_, _, map) = texture_changes(&HashMap::new(), &state, TextureGroup::Map);
        assert!(!map.is_empty());
        assert!(map
            .keys()
            .all(|key| key.0 < SKILL_BAND || key.0 >= ILLUMINANT_BAND));
        let (_, _, uploaded) = texture_changes(&HashMap::new(), &state, TextureGroup::Skill);
        assert_eq!(uploaded.len(), 2);
        let (upload, removed, _) = texture_changes(&uploaded, &state, TextureGroup::Skill);
        assert!(
            upload.is_empty() && removed.is_empty(),
            "그대로면 올릴 것이 없다"
        );
        if let Some(skill) = &mut state.skill_view {
            let first = &mut skill.frames[0];
            first.rgba = vec![71; first.rgba.len()];
            skill.frames.push(crate::skill::SkillFrame {
                width: 8,
                height: 8,
                rgba: vec![70; 8 * 8 * 4],
                origin: (4, 4),
            });
        }
        let (mut upload, removed, _) = texture_changes(&uploaded, &state, TextureGroup::Skill);
        upload.sort_by_key(|key| key.0);
        assert_eq!(upload, vec![skill_key(0), skill_key(2)]);
        assert!(removed.is_empty());
        state.skill_view = None;
        let (upload, removed, _) = texture_changes(&uploaded, &state, TextureGroup::Skill);
        assert!(upload.is_empty());
        assert_eq!(removed.len(), 2, "스킬 그림 둘을 버려야 한다");
    }

    /// 대역 안 한도를 넘는 열쇠는 디버그 빌드에서 멈춘다(다른 그림의 열쇠와 겹치므로).
    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "몹 열쇠 한도")]
    fn a_key_past_its_limit_stops_debug_builds() {
        life_key(0, 64, 0);
    }

    /// 같은 몹 여러 마리는 그림을 한 벌만 올리고 함께 쓴다. 숨은 첫 마리 대신 숨지 않은 마리가 올린다.
    #[test]
    fn the_same_mob_shares_one_set_of_pictures() {
        let mut state = every_kind_state();
        state.map_lifes.truncate(1);
        let twin = state.map_lifes[0].clone();
        state.map_lifes.push(twin.clone());
        state.map_lifes.push(crate::life::LifeView {
            id: 99,
            ..twin.clone()
        });
        state.map_lifes.push(twin);
        state.map_lifes[0].hidden = true;
        assert_eq!(
            life_texture_owners(&state),
            vec![None, Some(1), Some(2), Some(1)]
        );
        let mut owners = std::collections::HashSet::new();
        for_each_viewport_texture(&state, |key, _, _, _| {
            if key.0 >= LIFE_BAND && key.0 < PORTAL_BAND {
                owners.insert((key.0 - LIFE_BAND) / 65_536);
            }
        });
        assert_eq!(owners, [1, 2].into());
        refresh_cached_layers(&mut state);
        let batch = viewport_batch(&state, GpuKey(0), [0.0, 0.0, 1.0, 1.0]);
        let drawn: std::collections::HashSet<u32> = batch
            .commands
            .iter()
            .filter(|c| c.texture_key.0 >= LIFE_BAND && c.texture_key.0 < PORTAL_BAND)
            .map(|c| (c.texture_key.0 - LIFE_BAND) / 65_536)
            .collect();
        // 같은 몹인 넷째 마리도 둘째 마리가 올린 그림으로 그린다(넷째 자리 열쇠는 없다).
        assert_eq!(drawn, [1, 2].into(), "올린 그림의 열쇠로 그리지 않았다");
    }

    /// 그리는 길을 거쳐도, 스킬 그림만 바뀌면 그 그림만 올린다.
    #[test]
    fn a_skill_change_renders_with_one_upload() {
        let _serial = render_lock();
        let skill = |shade: u8| crate::skill::SkillView {
            frames: vec![crate::skill::SkillFrame {
                width: 8,
                height: 8,
                rgba: vec![shade; 8 * 8 * 4],
                origin: (4, 4),
            }],
            delays: vec![100],
            ..Default::default()
        };
        let mut state = AppState {
            map_layer_images: vec![layer([200, 31, 31, 255])],
            skill_view: Some(skill(61)),
            ..Default::default()
        };
        if pixels(&mut state).is_none() {
            return;
        }
        state.skill_view = Some(skill(62));
        state.invalidate_viewport_skill();
        match render_viewport_pixels(&mut state) {
            ViewportPixels::Rendered { uploads, .. } => assert_eq!(uploads, 1),
            _ => panic!("그리지 못했다"),
        }
    }

    /// 숨은 몹·NPC 는 그리지 않으므로 그림을 올리지 않는다.
    #[test]
    fn hidden_lifes_are_not_uploaded() {
        let mut state = every_kind_state();
        let count = |state: &AppState| {
            let mut n = 0;
            for_each_viewport_texture(state, |key, _, _, _| {
                if key.0 >= LIFE_BAND && key.0 < PORTAL_BAND {
                    n += 1;
                }
            });
            n
        };
        let shown = count(&state);
        assert!(shown > 0);
        for life in &mut state.map_lifes {
            life.hidden = true;
        }
        assert_eq!(count(&state), 0);
    }

    /// 무거운 맵을 흉내 낸 합성 상태.
    fn heavy_state() -> AppState {
        let mut state = AppState::default();
        state.map_back_image = Some((1024, 768, vec![90; 1024 * 768 * 4]));
        state.map_layer_images = (0..1500)
            .map(|i| crate::state::MapLayerImage {
                tile: i % 2 == 0,
                x: (i % 50) * 60 - 1500,
                y: (i / 50) * 40 - 600,
                width: 64,
                height: 64,
                rgba: vec![(i % 251) as u8; 64 * 64 * 4],
            })
            .collect();
        // 같은 몹 40 마리, 동작마다 6 프레임(서 있기·걷기·맞기·죽기·쫓기·날기·공격 둘).
        let animation = || crate::life::LifeAnimation {
            frames: (0..6)
                .map(|_| crate::life::LifeFrame {
                    width: 100,
                    height: 100,
                    rgba: vec![200; 100 * 100 * 4],
                    origin: (50, 50),
                })
                .collect(),
            delays: vec![100; 6],
        };
        state.map_lifes = (0..40)
            .map(|i| crate::life::LifeView {
                hp: 100,
                position_x: (i * 40) as f32 - 800.0,
                position_y: 0.0,
                animation: animation(),
                walk: animation(),
                hit: animation(),
                die: animation(),
                chase: animation(),
                fly: animation(),
                attacks: vec![animation(), animation()],
                ..Default::default()
            })
            .collect();
        state.viewport_map_dirty = true;
        state.viewport_dirty = true;
        state
    }

    #[test]
    #[ignore = "측정용: cargo test --release ... heavy_map_frame_time -- --ignored --nocapture"]
    fn heavy_map_frame_time() {
        let _serial = render_lock();
        let ctx = egui::Context::default();
        let mut state = heavy_state();
        for frame in 0..6 {
            let start = std::time::Instant::now();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 900.0),
                )),
                time: Some(frame as f64 * 0.016),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| render_viewport(ui, &mut state));
            });
            drop(out);
            eprintln!("frame {frame}: {:?}", start.elapsed());
        }
        let timed = |label: &str, state: &mut AppState| {
            state.viewport_dirty = true;
            let start = std::time::Instant::now();
            let out = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| render_viewport(ui, state));
            });
            drop(out);
            eprintln!("{label}: {:?}", start.elapsed());
        };
        // 스킬을 고르면 스킬 그림만 살핀다.
        state.skill_view = Some(crate::skill::SkillView {
            frames: (0..10)
                .map(|_| crate::skill::SkillFrame {
                    width: 200,
                    height: 200,
                    rgba: vec![70; 200 * 200 * 4],
                    origin: (100, 100),
                })
                .collect(),
            delays: vec![100; 10],
            ..Default::default()
        });
        state.invalidate_viewport_skill();
        timed("skill pick", &mut state);
        // 맵 그림이 늦게 오면 맵 그림 전체를 다시 살핀다(바뀐 것이 없어도).
        state.invalidate_viewport_assets();
        timed("map generation, nothing changed", &mut state);
    }
}
