//! 오프스크린 wgpu 스프라이트 렌더 — 업로드/샘플링/알파 블렌드.
//!
//! GUI가 쓰는 것과 같은 `wgpu`로, CPU에서 만든 RGBA 스프라이트를 텍스처로
//! 업로드하고 화면 크기 쿼드에 그린 뒤 다시 읽어 해시한다. 창/서피스가 필요
//! 없으므로 headless 테스트에 쓸 수 있다.
//!
//! - 샘플러: `Nearest` 또는 `Linear`(ClampToEdge)
//! - 블렌드: straight-alpha source-over
//!   (`color: SrcAlpha/OneMinusSrcAlpha`, `alpha: One/OneMinusSrcAlpha`)
//! - 렌더 타깃: `Rgba8Unorm`(sRGB 변환 없음) + `COPY_SRC`

/// 업로드할 스프라이트.
pub struct GpuSprite {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleMode {
    Nearest,
    Linear,
}

const SHADER: &str = r#"
struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VOut {
    var p = array<vec2<f32>, 6>(
        vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(-1.0, 1.0),
        vec2(-1.0, 1.0), vec2(1.0, -1.0), vec2(1.0, 1.0),
    );
    var uv = array<vec2<f32>, 6>(
        vec2(0.0, 1.0), vec2(1.0, 1.0), vec2(0.0, 0.0),
        vec2(0.0, 0.0), vec2(1.0, 1.0), vec2(1.0, 0.0),
    );
    var out: VOut;
    out.pos = vec4<f32>(p[i], 0.0, 1.0);
    out.uv = uv[i];
    return out;
}

@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    return textureSample(tex, samp, in.uv);
}
"#;

/// 스프라이트를 `out_w × out_h`에 렌더해 RGBA를 돌려준다.
///
/// GPU 어댑터가 없으면 `None`(테스트는 skip).
pub fn render_sprite(
    sprite: &GpuSprite,
    out_w: u32,
    out_h: u32,
    mode: SampleMode,
) -> Option<(u32, u32, Vec<u8>)> {
    use wgpu::util::DeviceExt;

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        // 소프트웨어 폴백 어댑터를 우선한다: eframe의 창이 이미 기본 어댑터로
        // 디바이스를 연 뒤에 오프스크린 렌더가 두 번째로 기본 어댑터를 잡으면
        // 드라이버에 따라 0xc0000005 SEGFAULT가 난다(실측).
        force_fallback_adapter: true,
        ..Default::default()
    }))
    .ok()?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("wz-offscreen"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::downlevel_defaults(),
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
        memory_hints: wgpu::MemoryHints::default(),
        trace: wgpu::Trace::Off,
    }))
    .ok()?;

    let texture = device.create_texture_with_data(
        &queue,
        &wgpu::TextureDescriptor {
            label: Some("sprite"),
            size: wgpu::Extent3d {
                width: sprite.width,
                height: sprite.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &sprite.rgba,
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("sprite-sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: match mode {
            SampleMode::Nearest => wgpu::FilterMode::Nearest,
            SampleMode::Linear => wgpu::FilterMode::Linear,
        },
        min_filter: match mode {
            SampleMode::Nearest => wgpu::FilterMode::Nearest,
            SampleMode::Linear => wgpu::FilterMode::Linear,
        },
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        ..Default::default()
    });

    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("target"),
        size: wgpu::Extent3d {
            width: out_w,
            height: out_h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());

    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("sprite-shader"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("sprite-bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("sprite-bg"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
        ],
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("sprite-pl"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sprite-pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: Some(wgpu::BlendState {
                    color: wgpu::BlendComponent {
                        src_factor: wgpu::BlendFactor::SrcAlpha,
                        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                        operation: wgpu::BlendOperation::Add,
                    },
                    alpha: wgpu::BlendComponent {
                        src_factor: wgpu::BlendFactor::One,
                        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                        operation: wgpu::BlendOperation::Add,
                    },
                }),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });

    let bytes_per_row = 256 * out_w.div_ceil(256);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: u64::from(bytes_per_row) * u64::from(out_h),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("sprite-encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("sprite-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.draw(0..6, 0..1);
    }
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(out_h),
            },
        },
        wgpu::Extent3d {
            width: out_w,
            height: out_h,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));

    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        })
        .ok()?;
    rx.recv().ok()?.ok()?;
    let data = slice.get_mapped_range().ok()?;

    let mut out = Vec::with_capacity((out_w * out_h * 4) as usize);
    for row in 0..out_h {
        let start = (row * bytes_per_row) as usize;
        out.extend_from_slice(&data[start..start + (out_w * 4) as usize]);
    }
    drop(data);
    buffer.unmap();

    Some((out_w, out_h, out))
}

/// 렌더 결과의 SHA-256.
pub fn render_sprite_sha256(
    sprite: &GpuSprite,
    out_w: u32,
    out_h: u32,
    mode: SampleMode,
) -> Option<String> {
    use sha2::{Digest, Sha256};
    let (_, _, rgba) = render_sprite(sprite, out_w, out_h, mode)?;
    let mut hasher = Sha256::new();
    hasher.update(&rgba);
    Some(format!("{:x}", hasher.finalize()))
}

/// 스모크/테스트 공용 2×2 스프라이트(불투명/반투명/투명).
pub fn test_sprite() -> GpuSprite {
    GpuSprite {
        width: 2,
        height: 2,
        rgba: vec![
            255, 0, 0, 255, // 빨강
            0, 255, 0, 255, // 초록
            0, 0, 255, 128, // 반투명 파랑
            0, 0, 0, 0, // 투명
        ],
    }
}

// ── 미니맵 / 월드맵 스모크 검증 ────────────────────────────────────────
//
// 실제 맵/월드맵 데이터로 `wz_db::map_ui` 계산을 실행하고, 좌표 왕복/경계/
// 상태 값이 유한하고 일관적인지 확인한다. GPU/창 없이 동작한다.

/// 스모크용: 열린 아카이브에서 **미니맵이 있는** 이미지 중 라이프(포탈/NPC)가
/// 가장 많은 맵을 로드한다.
///
/// `--smoke Map0_000.wz` 의 자동 로드는 첫 이미지(`000000000.img`, 미니맵 없음)
/// 이므로, 미니맵/아이콘 검증을 위해 앞쪽 64개에서 후보를 고른다.
pub fn ensure_smoke_minimap_map(state: &mut crate::state::AppState) {
    if state
        .current_map
        .as_ref()
        .map(|map| map.mini_map.is_some() && !map.portals.is_empty())
        .unwrap_or(false)
    {
        return;
    }
    let Some(archive) = state.shared_archive.lock().unwrap().clone() else {
        return;
    };
    let Some(tree) = state.tree.as_ref() else {
        return;
    };
    let mut best: Option<(String, usize)> = None;
    for entry in tree.root.entries.iter().take(64) {
        if entry.node_type != 4 {
            continue;
        }
        let (Some(name), Some(offset)) = (entry.name.clone(), entry.offset) else {
            continue;
        };
        let Ok(node) = archive.parse_image_at(offset) else {
            continue;
        };
        let has_minimap = node
            .object_children()
            .iter()
            .any(|child| child.name.as_ref() == "miniMap");
        if !has_minimap {
            continue;
        }
        let npc_life = node
            .object_children()
            .iter()
            .find(|child| child.name.as_ref() == "life")
            .map(|life| {
                life.object_children()
                    .iter()
                    .filter(|item| {
                        item.object_children().iter().any(|child| {
                            child.name.as_ref() == "type"
                                && matches!(
                                    &child.value,
                                    Some(wz_core::image::ImageValue::Str(value))
                                        if value.as_ref() == "n" || value.as_ref() == "N"
                                )
                        })
                    })
                    .count()
            })
            .unwrap_or(0);
        if best
            .as_ref()
            .map(|(_, count)| npc_life > *count)
            .unwrap_or(true)
        {
            best = Some((name.to_string(), npc_life));
        }
    }
    let Some((name, _)) = best else {
        return;
    };
    state.map_path = name;
    crate::async_io::load_map_by_path(state);
    // 스모크는 이미지 워커를 기다리지 않는다 (미니맵/마커는 동기 로드).
    state.map_images_rx = None;
}

/// 미니맵/월드맵 스모크 결과. 실패하면 `Err(사유)`.
pub fn map_ui_smoke(state: &mut crate::state::AppState) -> Result<Vec<String>, String> {
    use wz_db::map_ui::{
        canvas_to_world, minimap_camera_rect, minimap_canvas_offset, minimap_icon_rect,
        minimap_layout, minimap_map_region, world_to_canvas, worldmap_base_origin,
        worldmap_current_spot, worldmap_item_origin, worldmap_resolved_spot_type,
        worldmap_spot_states, RectF, RectI, MINIMAP_FRAME_INSETS, MINIMAP_MAX_SIZE,
        MINIMAP_MIN_SIZE,
    };

    let mut lines = Vec::new();

    // 스모크에서 월드맵을 아직 안 불러왔다면 실데이터로 한 번 로드한다.
    if state.worldmap_view.is_none() {
        if let Some(root) = state.data_root.clone() {
            if state.worldmap_list.is_empty() {
                state.worldmap_list = crate::worldmap::list_worldmaps(&root);
            }
            let name = state
                .worldmap_list
                .iter()
                .find(|name| name.as_str() == "WorldMap000")
                .cloned()
                .or_else(|| state.worldmap_list.first().cloned())
                .unwrap_or_else(|| "WorldMap000".into());
            state.worldmap_selected = name.clone();
            state.worldmap_view = crate::async_io::map_loader::load_worldmap_view(&root, &name);
            if let Some(view) = &state.worldmap_view {
                state.worldmap_quest_selected = if view.quests.is_empty() { -1 } else { 0 };
                state.worldmap_fog_selected = if view.fogs.is_empty() { -1 } else { 0 };
            }
        }
    }

    // ── 미니맵 ──
    if let (Some(map), Some((canvas_w, canvas_h, _, _))) =
        (state.current_map.as_ref(), state.map_minimap.as_ref())
    {
        let mini = map.mini_map.as_ref();
        let vrect = map
            .info
            .vrect
            .map(|vr| (vr.left, vr.top, vr.right, vr.bottom));
        let region = minimap_map_region(
            mini.map(|m| (m.width, m.height, m.center_x, m.center_y))
                .unwrap_or((0, 0, 0, 0)),
            vrect,
        );
        if region.width <= 0.0 || region.height <= 0.0 {
            return Err("minimap region is empty".into());
        }
        let canvas = (*canvas_w, *canvas_h);
        let layout = minimap_layout(
            canvas,
            &[],
            MINIMAP_FRAME_INSETS,
            MINIMAP_MIN_SIZE,
            MINIMAP_MAX_SIZE,
        );
        let visible = state.camera.visible_world_rect();
        let camera_world = RectF::new(visible[0], visible[1], visible[2], visible[3]);
        let camera = minimap_camera_rect(camera_world, region, canvas);
        let offset =
            minimap_canvas_offset(layout.area, canvas, camera, state.map_minimap_canvas_offset);
        // 월드 → 캔버스 → 월드 왕복.
        let probe = (camera_world.x + camera_world.width * 0.5, camera_world.y);
        let roundtrip = canvas_to_world(world_to_canvas(probe, region, canvas), region, canvas);
        let error = ((roundtrip.0 - probe.0).abs()).max((roundtrip.1 - probe.1).abs());
        if !error.is_finite() || error > 1e-3 {
            return Err(format!("minimap roundtrip error {error}"));
        }
        // 아이콘 가시 개수 (실제 아이콘 크기 사용).
        let area = RectI::new(
            0,
            0,
            layout.area.0.round() as i32,
            layout.area.1.round() as i32,
        );
        let mut portals = 0usize;
        let mut npcs = 0usize;
        let mut mobs = 0usize;
        let mut other = 0usize;
        let mut visible = 0usize;
        let mut untextured = 0usize;
        for marker in &state.map_minimap_markers {
            match marker.kind {
                crate::minimap::MinimapIconKind::Portal
                | crate::minimap::MinimapIconKind::EnchantPortal
                | crate::minimap::MinimapIconKind::HiddenPortal
                | crate::minimap::MinimapIconKind::ArrowUp => portals += 1,
                crate::minimap::MinimapIconKind::Npc
                | crate::minimap::MinimapIconKind::EventNpc
                | crate::minimap::MinimapIconKind::Shop
                | crate::minimap::MinimapIconKind::Trunk
                | crate::minimap::MinimapIconKind::Transport => npcs += 1,
                crate::minimap::MinimapIconKind::Mob(_) => mobs += 1,
                crate::minimap::MinimapIconKind::Another => other += 1,
            }
            let Some(size) = raw_icon_size(state.map_minimap_icons.as_ref(), marker.kind) else {
                untextured += 1;
                continue;
            };
            let icon_canvas = world_to_canvas((marker.x as f32, marker.y as f32), region, canvas);
            let rect = minimap_icon_rect(offset, icon_canvas, size);
            if rect.intersects(&area) {
                visible += 1;
            }
        }
        lines.push(format!(
            "SMOKE OK: minimap region={:.0}x{:.0} canvas={}x{} area={:.0}x{:.0} camera=({:.0},{:.0}) {:.0}x{:.0} offset=({:.0},{:.0}) markers={} portal={} npc={} mob={} other={} visible={} untextured={} roundtrip={:.6}",
            region.width,
            region.height,
            canvas.0,
            canvas.1,
            layout.area.0,
            layout.area.1,
            camera.x,
            camera.y,
            camera.width,
            camera.height,
            offset.0,
            offset.1,
            state.map_minimap_markers.len(),
            portals,
            npcs,
            mobs,
            other,
            visible,
            untextured,
            error,
        ));
    }

    // ── 월드맵 ──
    if let Some(view) = state.worldmap_view.as_ref() {
        let Some(base) = view.base.as_ref() else {
            return Err("worldmap base image missing".into());
        };
        let base_origin = worldmap_base_origin(
            super::panels::worldmap_panel::WORLDMAP_AREA,
            (base.origin.0 as f32, base.origin.1 as f32),
            base.size(),
        );
        if !base_origin.0.is_finite() || !base_origin.1.is_finite() {
            return Err("worldmap base origin is not finite".into());
        }
        let rules = view.quest_rules();
        let selected = Some(state.worldmap_quest_selected)
            .filter(|index| *index >= 0)
            .map(|index| index as usize);
        let states = worldmap_spot_states(view.spots.len(), &rules, selected);
        let mut drawn = 0usize;
        let mut first_pos = None;
        for (index, spot) in view.spots.iter().enumerate() {
            let Some(spot_type) = worldmap_resolved_spot_type(spot.spot_type, &states[index])
            else {
                continue;
            };
            drawn += 1;
            if first_pos.is_none() {
                if let Some(texture) = view.map_images.get(&spot_type) {
                    let origin = worldmap_item_origin(
                        (spot.x, spot.y),
                        (texture.origin.0 as f32, texture.origin.1 as f32),
                        spot.is_prebb,
                        (base.origin.0 as f32, base.origin.1 as f32),
                    );
                    let pos = (base_origin.0 - origin.0, base_origin.1 - origin.1);
                    if !pos.0.is_finite() || !pos.1.is_finite() {
                        return Err("worldmap spot position is not finite".into());
                    }
                    first_pos = Some(pos);
                }
            }
        }
        let current_spot = state
            .worldmap_current_map
            .and_then(|map_id| worldmap_current_spot(&view.spot_map_nos(), map_id));
        lines.push(format!(
            "SMOKE OK: worldmap name={} base={}x{} origin=({},{}) base_origin=({:.0},{:.0}) spots={} drawn={} links={} map_images={} curpos={} current_spot={:?} spot0_pos={:?} identity={}",
            view.name,
            base.width,
            base.height,
            base.origin.0,
            base.origin.1,
            base_origin.0,
            base_origin.1,
            view.spots.len(),
            drawn,
            view.links.len(),
            view.map_images.len(),
            view.cur_pos.is_some(),
            current_spot,
            first_pos,
            state.worldmap_view_state.is_identity(),
        ));
    }

    if lines.is_empty() {
        return Err("no minimap/worldmap data to verify".into());
    }
    Ok(lines)
}

/// 아이콘 종류별 원본 캔버스 크기.
fn raw_icon_size(
    icons: Option<&crate::state::MinimapIcons>,
    kind: crate::minimap::MinimapIconKind,
) -> Option<(u32, u32)> {
    use crate::minimap::MinimapIconKind;
    let icons = icons?;
    let raw = match kind {
        MinimapIconKind::Portal => icons.portal.as_ref(),
        MinimapIconKind::EnchantPortal => icons.enchant_portal.as_ref(),
        MinimapIconKind::HiddenPortal => icons.hidden_portal.as_ref(),
        MinimapIconKind::Transport => icons.transport.as_ref(),
        MinimapIconKind::Npc => icons.npc.as_ref(),
        MinimapIconKind::EventNpc => icons.event_npc.as_ref(),
        MinimapIconKind::Shop => icons.shop.as_ref(),
        MinimapIconKind::Trunk => icons.trunk.as_ref(),
        MinimapIconKind::ArrowUp => icons.arrow_up.as_ref(),
        MinimapIconKind::Another => icons.another.as_ref(),
        MinimapIconKind::Mob(index) => icons.mob.get(index.max(0) as usize)?.as_ref(),
    }?;
    Some((raw.0, raw.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_upload_and_blend_hash_is_stable() {
        let sprite = test_sprite();
        let Some(hash) = render_sprite_sha256(&sprite, 4, 4, SampleMode::Nearest) else {
            eprintln!("skip: no wgpu adapter");
            return;
        };
        // GPU 블렌드는 straight-alpha 소스에 `SrcAlpha`를 곱하므로 색이
        // **premultiplied**로 기록된다(0,0,255,128) → (0,0,128,128).
        let (_, _, rgba) = render_sprite(&sprite, 4, 4, SampleMode::Nearest).unwrap();
        assert_eq!(rgba.len(), 4 * 4 * 4);
        assert_eq!(&rgba[0..4], &[255, 0, 0, 255]);
        assert_eq!(&rgba[4..8], &[255, 0, 0, 255]);
        assert_eq!(&rgba[32..36], &[0, 0, 128, 128]);
        eprintln!("nearest 4x4 sha256={hash}");
    }

    #[test]
    fn linear_and_nearest_differ() {
        let sprite = test_sprite();
        let nearest = render_sprite_sha256(&sprite, 8, 8, SampleMode::Nearest);
        let linear = render_sprite_sha256(&sprite, 8, 8, SampleMode::Linear);
        match (nearest, linear) {
            (Some(n), Some(l)) => assert_ne!(n, l, "filters must differ"),
            _ => eprintln!("skip: no wgpu adapter"),
        }
    }
}
