//! wgpu 디바이스 초기화 및 2D 렌더러 파이프라인.
//!
//! # ADR-4 계층 규칙
//!
//! 외부 계층에 wgpu 네이티브 타입(`Device`, `Queue`, `TextureView`)을 노출하지 않고,
//! `RenderContext`, `GpuKey`, `GpuSlot`으로 캡슐화한다.

use std::collections::HashMap;
use std::sync::Arc;

use crate::batch::{BlendMode, SpriteBatch, SpriteVertex};
use crate::camera::SpriteUniformsGpu;
use crate::shader::{assemble, MaplePixelShader, WgslModule};
use crate::GpuKey;

/// WGPU GPU 컨텍스트 래퍼.
pub struct RenderContext {
    pub(crate) device: Arc<wgpu::Device>,
    pub(crate) queue: Arc<wgpu::Queue>,
    pipeline_alpha: wgpu::RenderPipeline,
    pipeline_additive: wgpu::RenderPipeline,
    pipeline_opaque: wgpu::RenderPipeline,
    water_back_pipeline: wgpu::RenderPipeline,
    water_front_pipeline: wgpu::RenderPipeline,
    water_back_layout: wgpu::BindGroupLayout,
    water_front_layout: wgpu::BindGroupLayout,
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    uniform_buffer: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,
    texture_bind_group_layout: wgpu::BindGroupLayout,
    textures: HashMap<GpuKey, (wgpu::Texture, wgpu::TextureView, wgpu::BindGroup)>,
    sampler: wgpu::Sampler,
}

impl RenderContext {
    /// Headless(오프스크린) 또는 범용 렌더 컨텍스트 생성.
    pub fn new_headless() -> Result<Self, String> {
        let instance = wgpu::Instance::default();

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            // 소프트웨어 폴백 어댑터를 우선한다: eframe의 창이 이미 기본 어댑터로
            // 디바이스를 연 뒤에 오프스크린 렌더가 두 번째로 기본 어댑터를 잡으면
            // 드라이버에 따라 0xc0000005 SEGFAULT가 난다(실측).
            force_fallback_adapter: true,
            compatible_surface: None,
            apply_limit_buckets: false,
        }))
        .map_err(|e| format!("wgpu 어댑터 요청 실패: {e:?}"))?;

        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .map_err(|e| format!("wgpu 디바이스 생성 실패: {e:?}"))?;

        let device = Arc::new(device);
        let queue = Arc::new(queue);

        // 1. 유니폼 버퍼 (208 바이트)
        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sprite_uniform_buffer"),
            size: std::mem::size_of::<SpriteUniformsGpu>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // 2. 바인드 그룹 레이아웃 0 (정점 유니폼)
        let uniform_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("uniform_bind_group_layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("uniform_bind_group"),
            layout: &uniform_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        // 3. 바인드 그룹 레이아웃 1 (픽셀 텍스처 + 샘플러)
        // maplestory.wgsl fs_main(light ps):
        // @group(1) @binding(0) var<uniform> u: LightUniforms;
        // @group(1) @binding(1) var src_tex: texture_2d<f32>;
        // @group(1) @binding(2) var src_sampler: sampler;
        let texture_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("texture_bind_group_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        // 4. 파이프라인 레이아웃
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sprite_pipeline_layout"),
            bind_group_layouts: &[
                Some(&uniform_bind_group_layout),
                Some(&texture_bind_group_layout),
            ],
            immediate_size: 0,
        });

        // 5. WGSL 셰이더 모듈
        let vs_src = assemble(WgslModule::Sprite);
        let fs_src = assemble(WgslModule::MaplePixel);

        let vs_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sprite_vs_module"),
            source: wgpu::ShaderSource::Wgsl(vs_src.into()),
        });
        let fs_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("maple_fs_module"),
            source: wgpu::ShaderSource::Wgsl(fs_src.into()),
        });

        let create_pipeline = |label: &str, blend: Option<wgpu::BlendState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &vs_module,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(SpriteVertex::LAYOUT)],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &fs_module,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8UnormSrgb,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };

        // 6. 렌더 파이프라인 (알파 블렌딩 / 가산 블렌딩 / 불투명)
        let pipeline_alpha = create_pipeline(
            "sprite_pipeline_alpha",
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        let additive_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let pipeline_additive = create_pipeline("sprite_pipeline_additive", Some(additive_blend));
        let pipeline_opaque = create_pipeline("sprite_pipeline_opaque", None);

        // waterBack: group1 = uniform only (176 B)
        let water_back_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("water_back_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        // waterFront: uniform + 3 textures + 3 samplers
        let water_front_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("water_front_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 6,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
        let create_water_pipeline = |label: &str, layout: &wgpu::BindGroupLayout, entry: &str| {
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(&uniform_bind_group_layout), Some(layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &vs_module,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(SpriteVertex::LAYOUT)],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &fs_module,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8UnormSrgb,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let water_back_pipeline =
            create_water_pipeline("water_back_pipeline", &water_back_layout, "fs_water_back");
        let water_front_pipeline = create_water_pipeline(
            "water_front_pipeline",
            &water_front_layout,
            "fs_water_front",
        );

        // 7. 기본 동적 정점/인덱스 버퍼 (초기 64KB)
        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sprite_vertex_buffer"),
            size: 65536,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sprite_index_buffer"),
            size: 65536,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sprite_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        Ok(Self {
            device,
            queue,
            pipeline_alpha,
            pipeline_additive,
            pipeline_opaque,
            water_back_pipeline,
            water_front_pipeline,
            water_back_layout,
            water_front_layout,
            vertex_buffer,
            index_buffer,
            uniform_buffer,
            uniform_bind_group,
            texture_bind_group_layout,
            textures: HashMap::new(),
            sampler,
        })
    }

    /// 그 열쇠의 텍스처가 올라 있는지.
    pub fn has_texture(&self, key: GpuKey) -> bool {
        self.textures.contains_key(&key)
    }

    /// 올린 텍스처 하나를 버린다. 없는 열쇠면 아무것도 하지 않는다.
    pub fn remove_texture(&mut self, key: GpuKey) {
        self.textures.remove(&key);
    }

    /// 그 열쇠의 텍스처를 새 픽셀로 바꾼다. 같은 크기의 텍스처가 이미 있으면 그 자리에 쓰고(텍스처·
    /// 바인드 그룹을 새로 만들지 않는다), 없거나 크기가 다르면 `create_texture` 로 새로 만든다.
    /// 프레임마다 바뀌는 그림(장면 캡처 등)에 쓴다.
    pub fn write_texture(
        &mut self,
        key: GpuKey,
        width: u32,
        height: u32,
        pixels: &[u8],
    ) -> Result<(), String> {
        let Some((texture, _, _)) = self.textures.get(&key) else {
            return self.create_texture(key, width, height, pixels);
        };
        let size = texture.size();
        if size.width != width
            || size.height != height
            || pixels.len() != (width as usize) * (height as usize) * 4
        {
            return self.create_texture(key, width, height, pixels);
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * width),
                rows_per_image: Some(height),
            },
            size,
        );
        Ok(())
    }

    /// RGBA8 텍스처 업로드 및 GpuKey 등록.
    pub fn create_texture(
        &mut self,
        key: GpuKey,
        width: u32,
        height: u32,
        pixels: &[u8],
    ) -> Result<(), String> {
        // 잘못된 크기는 wgpu 검증 오류(패닉)가 되기 전에 돌려보낸다. WZ 에서 읽은 크기가 틀릴 수 있다.
        let max = self.device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > max || height > max {
            return Err(format!(
                "텍스처 크기가 맞지 않음: {width}x{height} (최대 {max})"
            ));
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4));
        if expected != Some(pixels.len()) {
            return Err(format!(
                "픽셀 길이가 크기와 맞지 않음: {width}x{height}, {} 바이트",
                pixels.len()
            ));
        }
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };

        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atlas_texture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * width),
                rows_per_image: Some(height),
            },
            size,
        );

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        // Light ps 용 기본 중립(White) 유니폼 버퍼 (112 바이트)
        // offset 48..64: top_color = vec4(1.0, 1.0, 1.0, 1.0)
        // offset 64..80: bottom_color = vec4(1.0, 1.0, 1.0, 1.0)
        // offset 80..84: min_y = 0.0, offset 84..88: max_y = 1.0
        let mut default_light_uniform = [0u8; 112];
        for i in 0..8 {
            let offset = 48 + i * 4;
            default_light_uniform[offset..offset + 4].copy_from_slice(&1.0f32.to_le_bytes());
        }
        default_light_uniform[84..88].copy_from_slice(&1.0f32.to_le_bytes());

        let light_uniform_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("light_neutral_uniform"),
            size: 112,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue
            .write_buffer(&light_uniform_buffer, 0, &default_light_uniform);

        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sprite_texture_bind_group"),
            layout: &self.texture_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: light_uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });

        self.textures.insert(key, (texture, view, bind_group));
        Ok(())
    }

    /// 배치 렌더링을 렌더 패스에 기록.
    pub(crate) fn render_batch<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        batch: &'a SpriteBatch,
    ) {
        if batch.vertices.is_empty() || batch.indices.is_empty() {
            return;
        }

        render_pass.set_bind_group(0, &self.uniform_bind_group, &[]);
        render_pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        render_pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);

        for cmd in &batch.commands {
            if let Some((_, _, bind_group)) = self.textures.get(&cmd.texture_key) {
                let pipeline = match cmd.blend_mode {
                    BlendMode::Alpha => &self.pipeline_alpha,
                    BlendMode::Additive => &self.pipeline_additive,
                    BlendMode::Opaque => &self.pipeline_opaque,
                };
                render_pass.set_pipeline(pipeline);
                render_pass.set_bind_group(1, bind_group, &[]);
                let end = cmd.index_start + cmd.index_count;
                render_pass.draw_indexed(cmd.index_start..end, 0, 0..1);
            }
        }
    }

    /// waterBack/waterFront 셰이더로 월드 사각형 하나를 렌더해 RGBA 로 읽는다.
    #[allow(clippy::too_many_arguments)]
    pub fn render_water_to_rgba(
        &mut self,
        width: u32,
        height: u32,
        kind: MaplePixelShader,
        uniform_bytes: &[u8],
        texture_keys: &[GpuKey],
        world_rect: [f32; 4],
        camera: &SpriteUniformsGpu,
    ) -> Result<Vec<u8>, String> {
        let mut batch = SpriteBatch::new();
        batch.push_quad(
            GpuKey(0),
            world_rect,
            0.0,
            [0.0, 0.0, 1.0, 1.0],
            [1.0, 1.0, 1.0, 1.0],
        );
        batch.finish();
        self.update_buffers(camera, &batch);

        let uniform_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("water_uniform_buffer"),
            size: uniform_bytes.len() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&uniform_buffer, 0, uniform_bytes);

        let target_texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("water_target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target_view = target_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let (pipeline, layout, entries) = match kind {
            MaplePixelShader::WaterBack => (
                &self.water_back_pipeline,
                &self.water_back_layout,
                vec![wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                }],
            ),
            MaplePixelShader::WaterFront => {
                let mut views = Vec::new();
                for key in texture_keys {
                    if let Some((_, view, _)) = self.textures.get(key) {
                        views.push(view);
                    }
                }
                let Some(first) = views.first() else {
                    return Err("waterFront texture missing".into());
                };
                let pick =
                    |i: usize| -> &wgpu::TextureView { views.get(i).copied().unwrap_or(first) };
                (
                    &self.water_front_pipeline,
                    &self.water_front_layout,
                    vec![
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: uniform_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(pick(0)),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(pick(1)),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(pick(2)),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                    ],
                )
            }
            _ => return Err("not a water shader".into()),
        };
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("water_bind_group"),
            layout,
            entries: &entries,
        });

        let bytes_per_row = (width * 4 + 255) & !255;
        let buffer_size = (bytes_per_row * height) as u64;
        let staging_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("water_staging"),
            size: buffer_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("water_encoder"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("water_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_view,
                    depth_slice: None,
                    resolve_target: None,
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
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(1, &bind_group, &[]);
            pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..6, 0, 0..1);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));
        let slice = staging_buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("{e:?}"))?;
        rx.recv()
            .map_err(|e| format!("Map buffer recv error: {e:?}"))?
            .map_err(|e| format!("Map buffer error: {e:?}"))?;
        let mapped = slice.get_mapped_range().map_err(|e| format!("{e:?}"))?;
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for row in 0..height {
            let start = (row * bytes_per_row) as usize;
            pixels.extend_from_slice(&mapped[start..start + (width * 4) as usize]);
        }
        drop(mapped);
        staging_buffer.unmap();
        Ok(pixels)
    }

    /// 유니폼 및 정점/인덱스 버퍼 업데이트.
    pub fn update_buffers(&mut self, uniforms: &SpriteUniformsGpu, batch: &SpriteBatch) {
        self.queue
            .write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(uniforms));

        if !batch.vertices.is_empty() {
            let vert_bytes = bytemuck::cast_slice(&batch.vertices);
            if vert_bytes.len() as u64 > self.vertex_buffer.size() {
                self.vertex_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("sprite_vertex_buffer_expanded"),
                    size: (vert_bytes.len() as u64).next_power_of_two(),
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
            }
            self.queue.write_buffer(&self.vertex_buffer, 0, vert_bytes);
        }

        if !batch.indices.is_empty() {
            let idx_bytes = bytemuck::cast_slice(&batch.indices);
            if idx_bytes.len() as u64 > self.index_buffer.size() {
                self.index_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("sprite_index_buffer_expanded"),
                    size: (idx_bytes.len() as u64).next_power_of_two(),
                    usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
            }
            self.queue.write_buffer(&self.index_buffer, 0, idx_bytes);
        }
    }

    /// 오프스크린 텍스처로 배치를 렌더링하고 RGBA8 픽셀 버퍼로 리드백한다.
    pub fn render_to_rgba(
        &mut self,
        width: u32,
        height: u32,
        batch: &SpriteBatch,
        uniforms: &SpriteUniformsGpu,
        clear_color: [f64; 4],
    ) -> Result<Vec<u8>, String> {
        self.update_buffers(uniforms, batch);

        let texture_desc = wgpu::TextureDescriptor {
            label: Some("offscreen_target_texture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        };
        let target_texture = self.device.create_texture(&texture_desc);
        let target_view = target_texture.create_view(&wgpu::TextureViewDescriptor::default());

        // wgpu 리드백 버퍼 정렬 (256 바이트 정렬)
        let unaligned_bytes_per_row = width * 4;
        let align = 256;
        let bytes_per_row = (unaligned_bytes_per_row + align - 1) & !(align - 1);
        let buffer_size = (bytes_per_row * height) as u64;

        let staging_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("staging_readback_buffer"),
            size: buffer_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("offscreen_render_encoder"),
            });

        {
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("offscreen_render_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: clear_color[0],
                            g: clear_color[1],
                            b: clear_color[2],
                            a: clear_color[3],
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            self.render_batch(&mut render_pass, batch);
        }

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        self.queue.submit(Some(encoder.finish()));

        // GPU 버퍼 맵핑 및 CPU 복사
        let slice = staging_buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("{e:?}"))?;
        rx.recv()
            .map_err(|e| format!("Map buffer recv error: {e:?}"))?
            .map_err(|e| format!("Map buffer error: {e:?}"))?;

        let mapped = slice.get_mapped_range().map_err(|e| format!("{e:?}"))?;
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);

        for row in 0..height {
            let start = (row * bytes_per_row) as usize;
            let end = start + (width * 4) as usize;
            pixels.extend_from_slice(&mapped[start..end]);
        }

        drop(mapped);
        staging_buffer.unmap();

        Ok(pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_context_creation() {
        // Headless 디바이스 인스턴스화 테스트
        match RenderContext::new_headless() {
            Ok(mut ctx) => {
                // 단색 4x4 RGBA 텍스처 생성
                let pixels = vec![255u8; 4 * 4 * 4];
                assert!(ctx.create_texture(GpuKey(0), 4, 4, &pixels).is_ok());
                // 크기와 맞지 않는 픽셀, 0 크기는 패닉 없이 오류로 돌려보낸다.
                assert!(ctx.create_texture(GpuKey(1), 4, 4, &pixels[..60]).is_err());
                assert!(ctx.create_texture(GpuKey(2), 0, 4, &[]).is_err());
                assert!(ctx
                    .create_texture(GpuKey(3), u32::MAX, u32::MAX, &pixels)
                    .is_err());
            }
            Err(e) => {
                // CI나 GPU 드라이버가 없는 환경에서의 안전한 스킵 처리
                eprintln!("GPU Headless 초기화 스킵 (어댑터 없음): {e}");
            }
        }
    }

    #[test]
    fn test_render_to_rgba_readback() {
        match RenderContext::new_headless() {
            Ok(mut ctx) => {
                // 4x4 순수 빨간색(255, 0, 0, 255) 텍스처 등록
                let mut red_tex = Vec::with_capacity(4 * 4 * 4);
                for _ in 0..16 {
                    red_tex.extend_from_slice(&[255, 0, 0, 255]);
                }
                ctx.create_texture(GpuKey(0), 4, 4, &red_tex)
                    .expect("create red texture");

                let mut batch = SpriteBatch::new();
                // 카메라 중심(0, 0)을 덮는 64x64 쿼드 배치
                batch.push_quad(
                    GpuKey(0),
                    [-32.0, -32.0, 64.0, 64.0],
                    0.0,
                    [0.0, 0.0, 1.0, 1.0],
                    [1.0, 1.0, 1.0, 1.0],
                );
                batch.finish();

                let clear_color = [0.0, 0.0, 0.0, 1.0];
                let width = 16;
                let height = 16;
                let camera = crate::Camera2D::new(width as f32, height as f32);
                let uniforms = camera.build_uniforms(0.0, 0.0);
                let pixels = ctx
                    .render_to_rgba(width, height, &batch, &uniforms, clear_color)
                    .expect("render_to_rgba");
                assert_eq!(pixels.len(), (width * height * 4) as usize);
                // 중앙 픽셀이 검은색(0)이 아닌 빨간색(~255, 0, 0, 255)으로 렌더링되었는지 확인
                let center_idx = ((height / 2 * width + width / 2) * 4) as usize;
                assert!(
                    pixels[center_idx] >= 250,
                    "R channel should be ~255, got {}",
                    pixels[center_idx]
                );
                assert_eq!(pixels[center_idx + 1], 0);
                assert_eq!(pixels[center_idx + 2], 0);
                assert!(pixels[center_idx + 3] >= 250);
            }
            Err(e) => {
                eprintln!("GPU Headless 초기화 스킵 (어댑터 없음): {e}");
            }
        }
    }
    /// `write_texture` 는 같은 크기면 그 자리의 픽셀을 바꾸고, 크기가 다르거나 없으면 새로 만든다.
    #[test]
    fn write_texture_replaces_the_pixels() {
        let Ok(mut ctx) = RenderContext::new_headless() else {
            return;
        };
        let color = |rgba: [u8; 4], n: usize| rgba.repeat(n);
        let center = |ctx: &mut RenderContext| {
            let mut batch = SpriteBatch::new();
            batch.push_quad(
                GpuKey(5),
                [-32.0, -32.0, 64.0, 64.0],
                0.0,
                [0.0, 0.0, 1.0, 1.0],
                [1.0, 1.0, 1.0, 1.0],
            );
            batch.finish();
            let camera = crate::Camera2D::new(16.0, 16.0);
            let pixels = ctx
                .render_to_rgba(16, 16, &batch, &camera.build_uniforms(0.0, 0.0), [0.0; 4])
                .unwrap();
            let i = (8 * 16 + 8) * 4;
            [pixels[i], pixels[i + 1], pixels[i + 2]]
        };
        ctx.write_texture(GpuKey(5), 4, 4, &color([255, 0, 0, 255], 16))
            .unwrap();
        assert!(center(&mut ctx)[0] >= 250);
        ctx.write_texture(GpuKey(5), 4, 4, &color([0, 0, 255, 255], 16))
            .unwrap();
        let blue = center(&mut ctx);
        assert!(
            blue[0] == 0 && blue[2] >= 250,
            "같은 크기로 쓴 픽셀이 안 보인다: {blue:?}"
        );
        ctx.write_texture(GpuKey(5), 2, 2, &color([0, 255, 0, 255], 4))
            .unwrap();
        assert!(center(&mut ctx)[1] >= 250, "크기가 바뀐 그림이 안 보인다");
        assert!(ctx.write_texture(GpuKey(5), 2, 2, &[0; 3]).is_err());
    }

    #[test]
    fn water_shaders_produce_pixels() {
        let Ok(mut ctx) = RenderContext::new_headless() else {
            return;
        };
        let pixels = vec![200u8; 4 * 4 * 4];
        ctx.create_texture(GpuKey(77), 4, 4, &pixels).unwrap();
        let camera = crate::camera::Camera2D::new(4.0, 4.0);
        let uniforms = camera.build_uniforms(0.0, 0.0);
        let rect = [0.0, 0.0, 4.0, 4.0];

        let back = crate::water::WaterBackParams {
            min_y: 0.0,
            max_y: 4.0,
            ..Default::default()
        };
        let back_px = ctx
            .render_water_to_rgba(
                4,
                4,
                MaplePixelShader::WaterBack,
                &back.to_bytes(),
                &[],
                rect,
                &uniforms,
            )
            .expect("waterBack");
        assert!(back_px.chunks(4).any(|p| p[3] != 0), "waterBack alpha");

        let front = crate::water::WaterFrontParams {
            vp: uniforms.vp,
            vp_inv: uniforms.vp_inv,
            resolution_time: [4.0, 4.0, 0.0, 0.016],
            ..Default::default()
        };
        let front_px = ctx
            .render_water_to_rgba(
                4,
                4,
                MaplePixelShader::WaterFront,
                &front.to_bytes(),
                &[GpuKey(77), GpuKey(77), GpuKey(77)],
                rect,
                &uniforms,
            )
            .expect("waterFront");
        assert!(front_px.chunks(4).any(|p| p[3] != 0), "waterFront alpha");
    }
}
