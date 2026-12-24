//! 공식 Spine 런타임(`rusty_spine` 0.7, Spine 4.1)으로 포즈를 계산해 [`crate::raster`] 로 그린다.
//!
//! 이 모듈은 Spine Runtimes License 를 따르는 코드를 부른다. 기능 `runtime` 을 켠 빌드에만
//! 들어간다(`docs/spine.md`).
//!
//! 아틀라스 페이지 텍스처는 런타임이 파일에서 읽지 않는다. 페이지를 만들 때 [`PageTag`](페이지
//! 이름)만 달고, 그리는 쪽이 WZ 캔버스에서 찾은 텍스처를 이름으로 넘긴다(원본
//! `WzSpineTextureLoader` 가 아틀라스 노드의 형제 캔버스를 읽는 것과 같다).

use std::collections::HashMap;
use std::sync::{Arc, Once};

use rusty_spine::controller::SkeletonController;
use rusty_spine::{
    AnimationStateData, Atlas, BlendMode, Color, SkeletonBinary, SkeletonClipping, SkeletonData,
    SkeletonJson,
};

use crate::raster::{Blend, Canvas, Mesh, Texture};
use crate::SkelFormat;

/// 아틀라스 페이지에 다는 표지. 그릴 때 이 이름으로 텍스처를 찾는다.
struct PageTag {
    name: String,
}

fn install_callbacks() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        rusty_spine::extension::set_create_texture_cb(|page, path| {
            page.renderer_object().set(PageTag {
                name: path.to_owned(),
            });
        });
        rusty_spine::extension::set_dispose_texture_cb(dispose_page);
    });
}

#[expect(unsafe_code, reason = "create 콜백이 단 PageTag 를 푼다")]
fn dispose_page(page: &mut rusty_spine::atlas::AtlasPage) {
    // SAFETY: 모든 페이지의 renderer object 는 `install_callbacks` 의 create 콜백이 `PageTag` 로
    // 단다(이 프로세스에서 아틀라스를 만드는 곳은 이 모듈뿐이다).
    unsafe { page.renderer_object().dispose::<PageTag>() };
}

#[expect(
    unsafe_code,
    reason = "attachment_renderer_object 는 PageTag 를 가리킨다"
)]
fn page_name(ptr: *const rusty_spine::c::c_void) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: 드로어는 부착물의 아틀라스 페이지 renderer object 를 넘긴다. 그 값은 create
    // 콜백이 단 `PageTag` 이고, 아틀라스(`Skeleton::_atlas`)가 살아 있는 동안 유효하다.
    let tag = unsafe { &*ptr.cast::<PageTag>() };
    Some(tag.name.clone())
}

/// 그린 프레임 전체(RGBA8)의 최대 바이트.
pub const MAX_TOTAL_BYTES: u64 = 512 << 20;

/// 읽은 스켈레톤.
pub struct Skeleton {
    data: Arc<SkeletonData>,
    state_data: Arc<AnimationStateData>,
    pages: Vec<String>,
    // 페이지 표지(PageTag)가 아틀라스와 함께 산다. 스켈레톤보다 늦게 버린다.
    _atlas: Arc<Atlas>,
}

impl std::fmt::Debug for Skeleton {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Skeleton")
            .field("pages", &self.pages)
            .finish_non_exhaustive()
    }
}

/// 애니메이션 이름과 길이(초).
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationInfo {
    pub name: String,
    pub duration: f32,
}

/// 렌더 설정.
#[derive(Debug, Clone)]
pub struct RenderOptions {
    /// 애니메이션 이름. `None` 이면 첫 애니메이션, 없으면 기본 자세 한 장.
    pub animation: Option<String>,
    /// 스킨 이름. `None` 이면 기본 스킨.
    pub skin: Option<String>,
    /// 초당 프레임.
    pub fps: u32,
    /// 최대 프레임 수.
    pub max_frames: usize,
    /// 그림 한 변의 최대 픽셀.
    pub max_side: u32,
}

/// 그린 프레임들(모두 같은 크기·기준점).
#[derive(Debug, Clone)]
pub struct Rendered {
    pub width: u32,
    pub height: u32,
    /// 스켈레톤 원점(0,0)이 그림에서 놓이는 픽셀.
    pub origin: [i32; 2],
    pub delay_ms: u32,
    /// 그린 애니메이션.
    pub animation: Option<String>,
    /// 애니메이션 길이(초). 기본 자세면 0.
    pub duration: f32,
    /// straight alpha RGBA8 프레임들.
    pub frames: Vec<Vec<u8>>,
    /// 텍스처를 넘겨받지 못한 페이지.
    pub missing_pages: Vec<String>,
}

/// 아틀라스와 스켈레톤 데이터를 읽는다. `version` 은 [`crate::detect`] 로 읽은 데이터 버전이다.
///
/// 바이너리는 런타임과 같은 [`crate::RUNTIME_VERSION`] 만 넘긴다. 옮겨 온 C 런타임은 형식이 다른 바이너리에서 null
/// 포인터를 읽어 프로세스를 멈출(abort) 수 있다(데몬도 함께 죽는다). JSON 은 파서가 먼저 검사한다.
///
/// # Errors
///
/// 런타임이 읽지 못하면 런타임의 이유를 담은 문자열.
#[expect(
    unsafe_code,
    reason = "읽기 전에 부착물 로더의 시퀀스 처리를 바꾼다(`use_safe_sequence_loader`)"
)]
pub fn load(
    atlas_text: &str,
    skel: &[u8],
    format: SkelFormat,
    version: &str,
) -> Result<Skeleton, String> {
    let same_minor = version
        .strip_prefix(crate::RUNTIME_VERSION)
        .is_some_and(|rest| rest.starts_with('.'));
    if format == SkelFormat::Binary && !same_minor {
        return Err(format!(
            "바이너리 스켈레톤은 런타임과 같은 {} 만 읽는다(데이터 {version})",
            crate::RUNTIME_VERSION
        ));
    }
    install_callbacks();
    let atlas = Arc::new(Atlas::new(atlas_text.as_bytes(), "").map_err(|e| e.to_string())?);
    let pages = atlas.pages().map(|p| p.name().to_owned()).collect();
    let data = match format {
        SkelFormat::Json => {
            let reader = SkeletonJson::new(Arc::clone(&atlas));
            // SAFETY: `SkeletonJson::new` 는 기본 아틀라스 부착물 로더를 만든다.
            unsafe { use_safe_sequence_loader((*reader.c_ptr()).attachmentLoader)? };
            reader.read_skeleton_data(skel)
        }
        SkelFormat::Binary => {
            let reader = SkeletonBinary::new(Arc::clone(&atlas));
            // SAFETY: `SkeletonBinary::new` 는 기본 아틀라스 부착물 로더를 만든다.
            unsafe { use_safe_sequence_loader((*reader.c_ptr()).attachmentLoader)? };
            reader.read_skeleton_data(skel)
        }
    }
    .map_err(|e| e.to_string())?;
    let data = Arc::new(data);
    let state_data = Arc::new(AnimationStateData::new(Arc::clone(&data)));
    Ok(Skeleton {
        data,
        state_data,
        pages,
        _atlas: atlas,
    })
}

/// 한 프레임에서 그릴 삼각형 목록.
struct Piece {
    page: Option<String>,
    positions: Vec<[f32; 2]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u16>,
    color: [f32; 4],
    blend: Blend,
}

/// 아틀라스 부착물 로더의 `createAttachment` 를 [`create_attachment`] 로 바꾼다.
///
/// 지금 함수가 `rusty_spine` 의 기본 아틀라스 로더(`_spAtlasAttachmentLoader_createAttachment`)일 때만
/// 바꾼다. 아니면(라이브러리가 바뀌었으면) 오류다: 바꾸지 못한 채 읽으면 #218 의 버퍼 넘침이 소리 없이
/// 돌아오기 때문이다.
///
/// # Safety
///
/// `loader` 는 `spAtlasAttachmentLoader_create` 가 만든(아직 살아 있는) 로더여야 한다. 그 vtable 은
/// 로더마다 따로 할당되므로 이 로더에만 영향이 간다.
///
/// # Errors
///
/// 로더나 vtable 이 없거나, `createAttachment` 가 기본 아틀라스 로더의 것이 아니면 문자열.
#[expect(unsafe_code, reason = "로더 vtable 의 함수 포인터 한 칸을 바꾼다")]
unsafe fn use_safe_sequence_loader(
    loader: *mut rusty_spine::c::spAttachmentLoader,
) -> Result<(), String> {
    use rusty_spine::c;
    type Create = unsafe extern "C" fn(
        *mut c::spAttachmentLoader,
        *mut c::spSkin,
        c::spAttachmentType,
        *const c::c_char,
        *const c::c_char,
        *mut c::spSequence,
    ) -> *mut c::spAttachment;
    let atlas_loader: Create = c::_spAtlasAttachmentLoader_createAttachment;
    // SAFETY: 위 조건.
    unsafe {
        let vtable = if loader.is_null() {
            std::ptr::null_mut()
        } else {
            (*loader).vtable.cast::<c::_spAttachmentLoaderVtable>()
        };
        match vtable.as_mut() {
            Some(vtable)
                if vtable
                    .createAttachment
                    .is_some_and(|f| std::ptr::fn_addr_eq(f, atlas_loader)) =>
            {
                vtable.createAttachment = Some(create_attachment);
                Ok(())
            }
            _ => Err(
                "Spine 런타임의 부착물 로더가 예상과 달라 시퀀스 영역 처리를 바꾸지 못했다(#218)"
                    .to_owned(),
            ),
        }
    }
}

/// 기본 아틀라스 로더의 `createAttachment` 를 감싸, 시퀀스 영역은 이쪽에서 찾는다.
///
/// `rusty_spine` 0.7.2(0.8 도 같음)의 `loadSequence` 는 경로 버퍼를 `strlen(path) + digits + 2` 칸만
/// 잡는다. `digits` 가 프레임 번호 자릿수보다 작으면(예: `digits` 0, 번호 10 이상) `spSequence_getPath` 가
/// 버퍼 밖에 써 힙이 깨지고, 읽기만 해도 프로세스가 죽는다(#218 의 `senya`). 영역 수를 잠시 0 으로 두고
/// 원래 함수를 불러 부착물만 만들게 한 뒤, 같은 이름 규칙(기본 경로 + 0 채움 + 번호)으로 아틀라스에서
/// 영역을 찾아 채운다. 못 찾으면 원래 함수처럼 오류를 남기고 NULL 을 돌려준다.
#[expect(unsafe_code, reason = "C 런타임의 부착물 로더 콜백")]
unsafe extern "C" fn create_attachment(
    loader: *mut rusty_spine::c::spAttachmentLoader,
    skin: *mut rusty_spine::c::spSkin,
    kind: rusty_spine::c::spAttachmentType,
    name: *const rusty_spine::c::c_char,
    path: *const rusty_spine::c::c_char,
    sequence: *mut rusty_spine::c::spSequence,
) -> *mut rusty_spine::c::spAttachment {
    use rusty_spine::c;
    // SAFETY: C 런타임이 기본 아틀라스 로더(`spAtlasAttachmentLoader`)와 그 인자로 부른다.
    // `sequence.regions` 는 `count` 칸 배열이고, 칸마다 이 함수가 찾은 영역을 넣는다.
    unsafe {
        if sequence.is_null() || (*sequence).regions.is_null() {
            return c::_spAtlasAttachmentLoader_createAttachment(
                loader, skin, kind, name, path, sequence,
            );
        }
        let regions = (*sequence).regions;
        let count = (*regions).size;
        (*regions).size = 0;
        let attachment =
            c::_spAtlasAttachmentLoader_createAttachment(loader, skin, kind, name, path, sequence);
        (*regions).size = count;
        if attachment.is_null() {
            return attachment;
        }
        let atlas = (*loader.cast::<c::spAtlasAttachmentLoader>()).atlas;
        let base = std::ffi::CStr::from_ptr(path).to_bytes();
        for i in 0..count {
            let number = ((*sequence).start + i).to_string();
            let pad = usize::try_from((*sequence).digits)
                .unwrap_or(0)
                .saturating_sub(number.len());
            let mut name = Vec::with_capacity(base.len() + pad + number.len());
            name.extend_from_slice(base);
            name.resize(name.len() + pad, b'0');
            name.extend_from_slice(number.as_bytes());
            let region = std::ffi::CString::new(name)
                .ok()
                .map_or(std::ptr::null_mut(), |name| {
                    c::spAtlas_findRegion(atlas, name.as_ptr())
                });
            if region.is_null() {
                c::spAttachment_dispose(attachment);
                c::_spAttachmentLoader_setError(
                    loader,
                    c"Couldn't load sequence for attachment: ".as_ptr(),
                    path,
                );
                return std::ptr::null_mut();
            }
            let texture = std::ptr::addr_of_mut!((*region).super_0);
            (*texture).rendererObject = texture.cast();
            *(*regions).items.offset(i as isize) = texture;
        }
        attachment
    }
}

/// 한 프레임의 그릴 조각을 그리기 순서대로 만든다(클리핑 반영).
///
/// `rusty_spine` 0.7 의 `SimpleDrawer`(`SkeletonController::renderables`)와 같은 순서·색·클리핑으로
/// 만들되, 월드 정점 버퍼를 부착물 크기에 맞춘다. 그 드로어는 버퍼를 1000 칸으로 고정하고 정점을
/// 칸 수만큼(정점 수의 두 배) 읽는다. 그래서 월드 정점이 500 칸(정점 250 개)을 넘는 메시는 패닉하고,
/// 1000 칸(정점 500 개)을 넘으면 C 런타임이 버퍼 밖에 써 프로세스가 죽는다(접근 위반·힙 손상, 데몬도
/// 함께 죽음, #218). 정점·UV·삼각형 수가 맞지 않는 부착물은 그리지 않고 건너뛴다.
#[expect(
    unsafe_code,
    reason = "C 런타임의 월드 정점·UV·삼각형·클리핑 배열을 길이를 확인하고 읽는다"
)]
fn draw_pieces(skeleton: &mut rusty_spine::Skeleton, clipper: &mut SkeletonClipping) -> Vec<Piece> {
    let mut pieces = Vec::new();
    for slot_index in 0..skeleton.slots_count() {
        let Some(slot) = skeleton.draw_order_at_index(slot_index) else {
            continue;
        };
        if !slot.bone().active() {
            clipper.clip_end(&slot);
            continue;
        }
        let Some(attachment) = slot.attachment() else {
            clipper.clip_end(&slot);
            continue;
        };
        let (mut positions, mut uvs, mut indices, color, page) = if let Some(mesh) =
            attachment.as_mesh()
        {
            // SAFETY: 아래 C 호출은 모두 이 슬롯의 부착물(`mesh`)과 그 배열에 대한 것이다.
            // 시퀀스 메시는 `spSequence_apply` 가 지금 프레임의 영역을 달기 전까지 `region` 이
            // NULL 이라, 먼저 적용하고 그래도 비어 있으면 그리지 않는다(#218).
            // `spMeshAttachment_updateRegion` 은 `uvs` 를 `worldVerticesLength` 칸으로 (다시) 만들고,
            // `compute_world_vertices` 는 `world` 에 `count` 칸을 쓴다(`world` 는 정확히 그 길이다).
            // 삼각형 배열은 `trianglesCount` 칸이고, 그 값이 정점 수 안인지 확인한 뒤에만 쓴다.
            unsafe {
                let sequence = (*mesh.c_ptr()).sequence;
                if !sequence.is_null() {
                    rusty_spine::c::spSequence_apply(sequence, slot.c_ptr(), attachment.c_ptr());
                }
                if (*mesh.c_ptr()).region.is_null() {
                    clipper.clip_end(&slot);
                    continue;
                }
                rusty_spine::c::spMeshAttachment_updateRegion(mesh.c_ptr());
                let Ok(count) = usize::try_from(mesh.world_vertices_length()) else {
                    clipper.clip_end(&slot);
                    continue;
                };
                let uv_ptr = mesh.uvs();
                let tri_ptr = mesh.triangles();
                let tri_count = usize::try_from(mesh.triangles_count()).unwrap_or(0);
                if count == 0 || count % 2 != 0 || uv_ptr.is_null() || tri_ptr.is_null() {
                    clipper.clip_end(&slot);
                    continue;
                }
                let mut world = vec![0.0_f32; count];
                mesh.compute_world_vertices(
                    &slot,
                    0,
                    mesh.world_vertices_length(),
                    &mut world,
                    0,
                    2,
                );
                let uv = std::slice::from_raw_parts(uv_ptr, count);
                let triangles = std::slice::from_raw_parts(tri_ptr, tri_count);
                let vertices = count / 2;
                if triangles.iter().any(|&t| usize::from(t) >= vertices) {
                    clipper.clip_end(&slot);
                    continue;
                }
                (
                    pairs(&world),
                    pairs(uv),
                    triangles.to_vec(),
                    mesh.color(),
                    atlas_page_name(&mut mesh.renderer_object()),
                )
            }
        } else if let Some(region) = attachment.as_region() {
            let mut world = [0.0_f32; 8];
            // SAFETY: 사각형 부착물은 정점 4 개(8 칸)를 쓴다. 이 슬롯의 부착물이다.
            let page = unsafe {
                region.compute_world_vertices(&slot, &mut world, 0, 2);
                atlas_page_name(&mut region.renderer_object())
            };
            let uv = region.uvs();
            (
                pairs(&world),
                pairs(&uv),
                vec![0, 1, 2, 2, 3, 0],
                region.color(),
                page,
            )
        } else if let Some(clip) = attachment.as_clipping() {
            clipper.clip_start(&slot, &clip);
            continue;
        } else {
            clipper.clip_end(&slot);
            continue;
        };

        if clipper.is_clipping() {
            // SAFETY: 위에서 확인한 메시(삼각형 값 < 정점 수, UV 는 정점과 같은 수)를 넘긴다. 결과
            // 배열은 C 런타임의 클리퍼가 가진 `size` 칸 배열이고, 다음 클리핑 전까지 유효하다.
            unsafe {
                clipper.clip_triangles(&mut positions, &mut indices, &mut uvs, 2);
                let c = &*clipper.c_ptr();
                let floats = |a: *mut rusty_spine::c::spFloatArray| {
                    if a.is_null() || (*a).items.is_null() {
                        &[][..]
                    } else {
                        std::slice::from_raw_parts(
                            (*a).items,
                            usize::try_from((*a).size).unwrap_or(0),
                        )
                    }
                };
                positions = pairs(floats(c.clippedVertices));
                uvs = pairs(floats(c.clippedUVs));
                let tris = c.clippedTriangles;
                indices = if tris.is_null() || (*tris).items.is_null() {
                    Vec::new()
                } else {
                    std::slice::from_raw_parts(
                        (*tris).items,
                        usize::try_from((*tris).size).unwrap_or(0),
                    )
                    .to_vec()
                };
            }
        }

        let color = color * slot.color() * skeleton.color();
        let blend = match slot.data().blend_mode() {
            BlendMode::Normal => Blend::Normal,
            BlendMode::Additive => Blend::Additive,
            BlendMode::Multiply => Blend::Multiply,
            BlendMode::Screen => Blend::Screen,
        };
        clipper.clip_end(&slot);
        if indices.is_empty() || indices.iter().any(|&i| usize::from(i) >= positions.len()) {
            continue;
        }
        pieces.push(piece(page, positions, uvs, indices, color, blend));
    }
    clipper.clip_end2();
    pieces
}

/// `[x, y, x, y, …]` 를 `[[x, y], …]` 로 묶는다(남는 칸은 버린다).
fn pairs(values: &[f32]) -> Vec<[f32; 2]> {
    values.as_chunks::<2>().0.to_vec()
}

/// 부착물의 아틀라스 영역이 속한 페이지 이름.
///
/// # Safety
///
/// `object` 는 기본 아틀라스 부착물 로더가 만든 메시·사각형 부착물의 renderer object 여야 한다
/// (`load` 가 쓰는 로더다).
#[expect(
    unsafe_code,
    reason = "부착물의 아틀라스 영역 → 페이지 renderer object 를 읽는다"
)]
unsafe fn atlas_page_name(object: &mut rusty_spine::RendererObject<'_>) -> Option<String> {
    // SAFETY: 위 조건으로 renderer object 는 `spAtlasRegion` 이고, 그 페이지는 아틀라스가 살아
    // 있는 동안 유효하다.
    unsafe {
        let region = object.get_atlas_region()?;
        let page = region.page();
        page_name((*page.c_ptr()).rendererObject.cast_const())
    }
}

fn piece(
    page: Option<String>,
    positions: Vec<[f32; 2]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u16>,
    color: Color,
    blend: Blend,
) -> Piece {
    Piece {
        page,
        // Spine 은 y 가 위로 증가한다.
        positions: positions.into_iter().map(|v| [v[0], -v[1]]).collect(),
        uvs,
        indices,
        color: [color.r, color.g, color.b, color.a],
        blend,
    }
}

impl Skeleton {
    /// 애니메이션 목록(데이터 순서).
    #[must_use]
    pub fn animations(&self) -> Vec<AnimationInfo> {
        self.data
            .animations()
            .map(|a| AnimationInfo {
                name: a.name().to_owned(),
                duration: a.duration(),
            })
            .collect()
    }

    /// 스킨 이름(데이터 순서).
    #[must_use]
    pub fn skins(&self) -> Vec<String> {
        self.data.skins().map(|s| s.name().to_owned()).collect()
    }

    /// 아틀라스 페이지 이름.
    #[must_use]
    pub fn pages(&self) -> &[String] {
        &self.pages
    }

    /// 프레임을 그린다. `textures` 는 페이지 이름 → 텍스처.
    ///
    /// # Errors
    ///
    /// 애니메이션·스킨 이름이 없거나, 그림이 `max_side` 를 넘으면 문자열.
    pub fn render(
        &self,
        options: &RenderOptions,
        textures: &HashMap<String, Texture>,
    ) -> Result<Rendered, String> {
        let fps = options.fps.clamp(1, 240);
        let mut controller =
            SkeletonController::new(Arc::clone(&self.data), Arc::clone(&self.state_data));
        if let Some(skin) = &options.skin {
            controller
                .skeleton
                .set_skin_by_name(skin)
                .map_err(|e| e.to_string())?;
            controller.skeleton.set_slots_to_setup_pose();
        }
        let animation = match &options.animation {
            Some(name) => Some(name.clone()),
            None => self.data.animations().next().map(|a| a.name().to_owned()),
        };
        let duration = match &animation {
            Some(name) => {
                let duration = self
                    .data
                    .find_animation(name)
                    .map(|a| a.duration())
                    .ok_or_else(|| format!("애니메이션 `{name}` 이 없다"))?;
                controller
                    .animation_state
                    .set_animation_by_name(0, name, true)
                    .map_err(|e| e.to_string())?;
                duration
            }
            None => 0.0,
        };
        let count = ((duration * fps as f32).round() as usize).clamp(1, options.max_frames.max(1));
        let step = 1.0 / fps as f32;

        let mut frames: Vec<Vec<Piece>> = Vec::with_capacity(count);
        for i in 0..count {
            controller.update(if i == 0 { 0.0 } else { step });
            let SkeletonController {
                skeleton, clipper, ..
            } = &mut controller;
            frames.push(draw_pieces(skeleton, clipper));
        }

        // 모든 프레임을 담는 경계.
        let mut min = [f32::INFINITY; 2];
        let mut max = [f32::NEG_INFINITY; 2];
        for p in frames.iter().flatten() {
            for &i in &p.indices {
                if let Some(v) = p.positions.get(usize::from(i)) {
                    for k in 0..2 {
                        min[k] = min[k].min(v[k]);
                        max[k] = max[k].max(v[k]);
                    }
                }
            }
        }
        let (left, top, width, height) = if min[0].is_finite() && max[0].is_finite() {
            // 부동소수 누적 오차로 한 픽셀 넓어지지 않게 조금 안쪽으로 반올림한다.
            const SLACK: f32 = 1e-3;
            let left = (min[0] + SLACK).floor();
            let top = (min[1] + SLACK).floor();
            (
                left,
                top,
                ((max[0] - SLACK).ceil() - left).max(1.0),
                ((max[1] - SLACK).ceil() - top).max(1.0),
            )
        } else {
            (0.0, 0.0, 1.0, 1.0)
        };
        if width > options.max_side as f32 || height > options.max_side as f32 {
            return Err(format!(
                "그림이 너무 크다({width}x{height}, 최대 {})",
                options.max_side
            ));
        }
        let (width, height) = (width as u32, height as u32);
        // 모든 프레임을 RGBA 로 들고 있으니 합계를 먼저 본다(데몬이 메모리로 죽지 않게).
        let total = u64::from(width) * u64::from(height) * 4 * frames.len() as u64;
        if total > MAX_TOTAL_BYTES {
            return Err(format!(
                "프레임이 너무 많다({width}x{height} {}장, {} MiB, 최대 {} MiB). fps·max_frames 를 줄여야 한다",
                frames.len(),
                total >> 20,
                MAX_TOTAL_BYTES >> 20
            ));
        }

        let mut missing = std::collections::BTreeSet::new();
        let mut out = Vec::with_capacity(frames.len());
        for pieces in &frames {
            let mut canvas = Canvas::new(width, height);
            for p in pieces {
                let Some(texture) = p.page.as_ref().and_then(|name| textures.get(name)) else {
                    missing.insert(p.page.clone().unwrap_or_default());
                    continue;
                };
                let positions: Vec<[f32; 2]> = p
                    .positions
                    .iter()
                    .map(|v| [v[0] - left, v[1] - top])
                    .collect();
                canvas.draw(
                    texture,
                    Mesh {
                        positions: &positions,
                        uvs: &p.uvs,
                        indices: &p.indices,
                        color: p.color,
                        blend: p.blend,
                    },
                );
            }
            out.push(canvas.into_rgba8());
        }
        Ok(Rendered {
            width,
            height,
            origin: [-left as i32, -top as i32],
            delay_ms: (1000.0 / fps as f32).round() as u32,
            animation,
            duration,
            frames: out,
            missing_pages: missing.into_iter().collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ATLAS: &str = "page.png\nsize: 4,4\nfilter: Nearest,Nearest\nbox\nbounds: 0,0,4,4\n";
    const JSON: &str = r#"{
        "skeleton": { "spine": "4.1.0" },
        "bones": [ { "name": "root" } ],
        "slots": [ { "name": "s", "bone": "root", "attachment": "box" } ],
        "skins": [ { "name": "default", "attachments": { "s": { "box": { "width": 4, "height": 4 } } } } ],
        "animations": {
            "move": { "bones": { "root": { "translate": [ { "time": 0, "x": 0 }, { "time": 1, "x": 10 } ] } } }
        }
    }"#;

    /// 4000x4000 상자(10프레임이면 600 MiB 가 넘는다).
    const BIG_JSON: &str = r#"{
        "skeleton": { "spine": "4.1.0" },
        "bones": [ { "name": "root" } ],
        "slots": [ { "name": "s", "bone": "root", "attachment": "box" } ],
        "skins": [ { "name": "default", "attachments": { "s": { "box": { "width": 4000, "height": 4000 } } } } ],
        "animations": { "move": { "bones": { "root": { "translate": [ { "time": 0 }, { "time": 1 } ] } } } }
    }"#;

    #[test]
    fn renders_a_moving_box() {
        let skeleton = load(ATLAS, JSON.as_bytes(), SkelFormat::Json, "4.1.0");
        assert!(load(ATLAS, &[0; 16], SkelFormat::Binary, "4.2.24").is_err());
        assert!(load(ATLAS, &[0; 16], SkelFormat::Binary, "4.10.0").is_err());
        let Ok(skeleton) = skeleton else {
            unreachable!("{skeleton:?}");
        };
        assert_eq!(skeleton.pages(), ["page.png"]);
        assert_eq!(
            skeleton.animations(),
            vec![AnimationInfo {
                name: "move".into(),
                duration: 1.0
            }]
        );
        assert_eq!(skeleton.skins(), vec!["default".to_owned()]);
        let mut textures = HashMap::new();
        textures.insert(
            "page.png".to_owned(),
            Texture {
                width: 4,
                height: 4,
                rgba: [255, 0, 0, 255].repeat(16),
            },
        );
        let options = RenderOptions {
            animation: None,
            skin: None,
            fps: 10,
            max_frames: 100,
            max_side: 1024,
        };
        let Ok(out) = skeleton.render(&options, &textures) else {
            unreachable!();
        };
        assert_eq!(out.frames.len(), 10);
        assert_eq!(out.animation.as_deref(), Some("move"));
        assert_eq!(out.delay_ms, 100);
        // 상자는 원점 가운데 4x4, 0초→0.9초 동안 x 가 9 만큼 움직인다.
        assert_eq!((out.width, out.height), (13, 4));
        assert_eq!(out.origin, [2, 2]);
        let red = |f: &[u8], x: u32, y: u32| {
            let i = ((y * out.width + x) * 4) as usize;
            f[i] == 255 && f[i + 3] == 255
        };
        assert!(red(&out.frames[0], 0, 0) && !red(&out.frames[0], 5, 0));
        assert!(red(&out.frames[9], 12, 3) && !red(&out.frames[9], 8, 3));
        assert!(out.missing_pages.is_empty());

        // 프레임 합계가 너무 크면 그리기 전에 멈춘다.
        let huge = RenderOptions {
            max_side: 1 << 20,
            ..options.clone()
        };
        let Ok(big) = load(ATLAS, BIG_JSON.as_bytes(), SkelFormat::Json, "4.1.0") else {
            unreachable!();
        };
        let err = big.render(&huge, &textures).map_err(|e| e.to_string());
        assert!(err.as_ref().is_err_and(|e| e.contains("MiB")), "{err:?}");

        // 텍스처가 없으면 그 페이지를 알린다.
        let Ok(out) = skeleton.render(&options, &HashMap::new()) else {
            unreachable!();
        };
        assert_eq!(out.missing_pages, vec!["page.png".to_owned()]);
        assert!(skeleton
            .render(
                &RenderOptions {
                    animation: Some("nope".into()),
                    ..options
                },
                &textures
            )
            .is_err());
    }

    /// `side`x`side` 정점 격자 메시(정점 `side*side` 개, 월드 정점 `2*side*side` 칸)를 원점에서
    /// `size` 픽셀 정사각형으로 펼친다. `clip` 이면 왼쪽 위 사분면만 남기는 클리핑 슬롯을 앞에 둔다.
    fn grid_json(side: usize, size: f32, clip: bool) -> String {
        let step = size / (side - 1) as f32;
        let mut vertices = Vec::new();
        let mut uvs = Vec::new();
        for y in 0..side {
            for x in 0..side {
                vertices.push(format!("{},{}", x as f32 * step, -(y as f32) * step));
                uvs.push(format!(
                    "{},{}",
                    x as f32 / (side - 1) as f32,
                    y as f32 / (side - 1) as f32
                ));
            }
        }
        let mut triangles = Vec::new();
        for y in 0..side - 1 {
            for x in 0..side - 1 {
                let i = y * side + x;
                triangles.push(format!(
                    "{},{},{},{},{},{}",
                    i,
                    i + 1,
                    i + side,
                    i + 1,
                    i + side + 1,
                    i + side
                ));
            }
        }
        let half = size / 2.0;
        let (clip_slot, clip_skin) = if clip {
            (
                r#"{ "name": "c", "bone": "root", "attachment": "clip" },"#.to_owned(),
                format!(
                    r#""c": {{ "clip": {{ "type": "clipping", "end": "s", "vertexCount": 4, "vertices": [0,0, {half},0, {half},-{half}, 0,-{half}] }} }},"#
                ),
            )
        } else {
            (String::new(), String::new())
        };
        format!(
            r#"{{
                "skeleton": {{ "spine": "4.1.0" }},
                "bones": [ {{ "name": "root" }} ],
                "slots": [ {clip_slot} {{ "name": "s", "bone": "root", "attachment": "grid" }} ],
                "skins": [ {{ "name": "default", "attachments": {{ {clip_skin} "s": {{ "grid": {{
                    "type": "mesh", "path": "box", "width": {size}, "height": {size}, "hull": 4,
                    "uvs": [{}], "triangles": [{}], "vertices": [{}]
                }} }} }} }} ]
            }}"#,
            uvs.join(","),
            triangles.join(","),
            vertices.join(",")
        )
    }

    /// 큰 메시도 그린다. `rusty_spine` 의 기본 드로어는 1000 칸 버퍼 때문에 정점 250 개를 넘으면
    /// 패닉하고, 500 개를 넘으면 버퍼 밖에 써 프로세스가 죽었다(이 시험의 23x23 격자는 SIGSEGV, #218).
    #[test]
    fn renders_meshes_larger_than_the_fixed_buffer() {
        let mut textures = HashMap::new();
        textures.insert(
            "page.png".to_owned(),
            Texture {
                width: 4,
                height: 4,
                rgba: [0, 0, 255, 255].repeat(16),
            },
        );
        let options = RenderOptions {
            animation: None,
            skin: None,
            fps: 10,
            max_frames: 1,
            max_side: 1024,
        };
        // 17x17 = 289 정점(예전 패닉), 23x23 = 529·40x40 = 1600 정점(예전 메모리 손상).
        for side in [17, 23, 40] {
            let json = grid_json(side, 32.0, false);
            let skeleton = load(ATLAS, json.as_bytes(), SkelFormat::Json, "4.1.0");
            let Ok(skeleton) = skeleton else {
                unreachable!("{side}: {skeleton:?}");
            };
            let out = skeleton.render(&options, &textures);
            let Ok(out) = out else {
                unreachable!("{side}: {out:?}");
            };
            assert_eq!((out.width, out.height), (32, 32), "{side}");
            assert_eq!(out.origin, [0, 0], "{side}");
            let alpha = |x: u32, y: u32| out.frames[0][((y * out.width + x) * 4 + 3) as usize];
            assert_eq!(alpha(1, 1), 255, "{side}");
            assert_eq!(alpha(30, 30), 255, "{side}");
        }

        // 클리핑도 큰 메시에서 그대로 동작한다: 왼쪽 위 사분면만 남는다.
        let json = grid_json(40, 32.0, true);
        let Ok(skeleton) = load(ATLAS, json.as_bytes(), SkelFormat::Json, "4.1.0") else {
            unreachable!();
        };
        let Ok(out) = skeleton.render(&options, &textures) else {
            unreachable!();
        };
        assert_eq!((out.width, out.height), (16, 16));
        assert!(out.frames[0].as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    }

    /// 한 줄 16픽셀 페이지에 1x1 영역 `f1`..`f12`(x = 0..11)와 `g09`..`g11`(x = 12..14).
    fn sequence_atlas() -> String {
        let mut atlas = String::from("page.png\nsize: 16,1\nfilter: Nearest,Nearest\n");
        for i in 1..=12 {
            atlas.push_str(&format!("f{i}\nbounds: {},0,1,1\n", i - 1));
        }
        for (x, name) in [(12, "g09"), (13, "g10"), (14, "g11")] {
            atlas.push_str(&format!("{name}\nbounds: {x},0,1,1\n"));
        }
        atlas
    }

    /// x 픽셀의 빨강이 `10 * x + 5` 인 16x1 텍스처.
    fn sequence_textures() -> HashMap<String, Texture> {
        let rgba = (0..16u8).flat_map(|x| [10 * x + 5, 0, 0, 255]).collect();
        HashMap::from([(
            "page.png".to_owned(),
            Texture {
                width: 16,
                height: 1,
                rgba,
            },
        )])
    }

    /// 슬롯 하나에 4x4 시퀀스 부착물 하나. `mesh` 면 메시, 아니면 사각형.
    fn sequence_json(mesh: bool, path: &str, sequence: &str) -> String {
        let attachment = if mesh {
            format!(
                r#"{{ "type": "mesh", "path": "{path}", "width": 4, "height": 4, "hull": 4,
                    "uvs": [0,0, 1,0, 1,1, 0,1], "triangles": [0,1,2, 2,3,0],
                    "vertices": [0,0, 4,0, 4,-4, 0,-4], "sequence": {sequence} }}"#
            )
        } else {
            format!(
                r#"{{ "path": "{path}", "x": 2, "y": -2, "width": 4, "height": 4, "sequence": {sequence} }}"#
            )
        };
        format!(
            r#"{{
                "skeleton": {{ "spine": "4.1.0" }},
                "bones": [ {{ "name": "root" }} ],
                "slots": [ {{ "name": "s", "bone": "root", "attachment": "a" }} ],
                "skins": [ {{ "name": "default", "attachments": {{ "s": {{ "a": {attachment} }} }} }} ]
            }}"#
        )
    }

    /// 시퀀스 부착물(#218): 메시는 그리기 전에 지금 프레임의 영역을 달아야 하고(전에는 NULL 영역을
    /// 읽어 죽었다), 영역 이름은 `digits` 보다 긴 번호(`f10`…)도 버퍼를 넘지 않고 찾는다.
    #[test]
    fn renders_sequence_attachments() {
        let atlas = sequence_atlas();
        let textures = sequence_textures();
        let options = RenderOptions {
            animation: None,
            skin: None,
            fps: 10,
            max_frames: 1,
            max_side: 64,
        };
        let red = |out: &Rendered| out.frames[0][((out.width + 1) * 4) as usize];
        // setupIndex 10 = f11(x = 10), 두 자리 번호이고 digits 는 0.
        let two_digits = r#"{ "count": 12, "start": 1, "digits": 0, "setupIndex": 10 }"#;
        // digits 2 는 0 을 채운다: g09, g10, g11 중 setupIndex 1 = g10(x = 13).
        let padded = r#"{ "count": 3, "start": 9, "digits": 2, "setupIndex": 1 }"#;
        for mesh in [true, false] {
            for (path, sequence, x) in [("f", two_digits, 10u8), ("g", padded, 13)] {
                let json = sequence_json(mesh, path, sequence);
                let skeleton = load(&atlas, json.as_bytes(), SkelFormat::Json, "4.1.0");
                let Ok(skeleton) = skeleton else {
                    unreachable!("mesh {mesh} {path}: {skeleton:?}");
                };
                let out = skeleton.render(&options, &textures);
                let Ok(out) = out else {
                    unreachable!("mesh {mesh} {path}: {out:?}");
                };
                assert_eq!((out.width, out.height), (4, 4), "mesh {mesh} {path}");
                assert!(out.missing_pages.is_empty(), "mesh {mesh} {path}");
                // 이웃 영역과는 빨강이 10 씩 다르다. 색 계산의 반올림만 허용한다.
                let got = red(&out);
                assert!(got.abs_diff(10 * x + 5) <= 2, "mesh {mesh} {path}: {got}");
            }
        }

        // 아틀라스에 없는 프레임(f13)이 있으면 읽기 오류로 끝난다.
        let missing = r#"{ "count": 13, "start": 1 }"#;
        for mesh in [true, false] {
            let json = sequence_json(mesh, "f", missing);
            let err = load(&atlas, json.as_bytes(), SkelFormat::Json, "4.1.0").map(|_| ());
            assert!(err.is_err(), "mesh {mesh}");
        }
    }

    /// 시퀀스 타임라인이 프레임마다 영역을 바꾼다(#218 리뷰). 0초 f1, 0.1초 f10, 0.2초 f12.
    #[test]
    fn sequence_timeline_changes_the_region() {
        let sequence = r#"{ "count": 12, "start": 1, "digits": 0 }"#;
        let keys = r#"[ { "time": 0, "index": 0 }, { "time": 0.05, "index": 9 },
                        { "time": 0.15, "index": 11 }, { "time": 0.3, "index": 11 } ]"#;
        let options = RenderOptions {
            animation: None,
            skin: None,
            fps: 10,
            max_frames: 3,
            max_side: 64,
        };
        let atlas = sequence_atlas();
        let textures = sequence_textures();
        for mesh in [true, false] {
            let json = sequence_json(mesh, "f", sequence).replacen(
                r#""skins""#,
                &format!(
                    r#""animations": {{ "flip": {{ "attachments": {{ "default": {{ "s": {{ "a": {{ "sequence": {keys} }} }} }} }} }} }},
                    "skins""#
                ),
                1,
            );
            let skeleton = load(&atlas, json.as_bytes(), SkelFormat::Json, "4.1.0");
            let Ok(skeleton) = skeleton else {
                unreachable!("mesh {mesh}: {skeleton:?}");
            };
            let out = skeleton.render(&options, &textures);
            let Ok(out) = out else {
                unreachable!("mesh {mesh}: {out:?}");
            };
            assert_eq!(out.frames.len(), 3, "mesh {mesh}");
            for (frame, x) in out.frames.iter().zip([0u8, 9, 11]) {
                let got = frame[((out.width + 1) * 4) as usize];
                assert!(got.abs_diff(10 * x + 5) <= 2, "mesh {mesh} x {x}: {got}");
            }
        }
    }

    /// 로더의 `createAttachment` 가 기본 아틀라스 로더의 것이 아니면 바꾸지 않고 오류다(#220 리뷰).
    #[test]
    #[expect(unsafe_code, reason = "로더 포인터를 넘긴다")]
    fn refuses_an_unexpected_attachment_loader() {
        install_callbacks();
        let Ok(atlas) = Atlas::new(ATLAS.as_bytes(), "") else {
            unreachable!();
        };
        let reader = SkeletonJson::new(Arc::new(atlas));
        // SAFETY: `SkeletonJson::new` 가 만든 기본 아틀라스 로더다.
        let loader = unsafe { (*reader.c_ptr()).attachmentLoader };
        // SAFETY: 같은 로더. 두 번째는 이미 바뀐 함수라 거절한다.
        assert!(unsafe { use_safe_sequence_loader(loader) }.is_ok());
        assert!(unsafe { use_safe_sequence_loader(loader) }.is_err());
        // SAFETY: 널 로더는 읽지 않고 거절한다.
        assert!(unsafe { use_safe_sequence_loader(std::ptr::null_mut()) }.is_err());
    }
}
