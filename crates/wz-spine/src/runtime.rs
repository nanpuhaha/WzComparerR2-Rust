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
    AnimationStateData, Atlas, BlendMode, SkeletonBinary, SkeletonData, SkeletonJson,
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
        SkelFormat::Json => SkeletonJson::new(Arc::clone(&atlas)).read_skeleton_data(skel),
        SkelFormat::Binary => SkeletonBinary::new(Arc::clone(&atlas)).read_skeleton_data(skel),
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
            frames.push(
                controller
                    .renderables()
                    .into_iter()
                    .filter(|r| !r.indices.is_empty())
                    .map(|r| Piece {
                        page: r.attachment_renderer_object.and_then(page_name),
                        // Spine 은 y 가 위로 증가한다.
                        positions: r.vertices.iter().map(|v| [v[0], -v[1]]).collect(),
                        uvs: r.uvs,
                        indices: r.indices,
                        color: [r.color.r, r.color.g, r.color.b, r.color.a],
                        blend: match r.blend_mode {
                            BlendMode::Normal => Blend::Normal,
                            BlendMode::Additive => Blend::Additive,
                            BlendMode::Multiply => Blend::Multiply,
                            BlendMode::Screen => Blend::Screen,
                        },
                    })
                    .collect(),
            );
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
}
