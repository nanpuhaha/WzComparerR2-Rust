//! 애니메이션 오버레이 층 패널(#134 3단계).
//!
//! 원본 `OverlayLayerListControl`·`OverlayLayerSettings`·`FrmOverlayRectOptions` 를 한 패널로 옮겼다.
//! 트리에서 고른 노드(캔버스·번호 프레임)나 범위 도형을 층으로 쌓고, 층 설정(시작 시각·프레임 범위·
//! 위치·이동·회전·크기·알파·색·마스크)을 바꾼 뒤 `anim.overlay` 와 같은 `wz_app::ops` 함수로 그린다.
//! 그리기와 저장은 워커 스레드가 하고, 미리보기는 그린 프레임을 지연 시간대로 돌려 보여준다.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Instant;

use wz_app::ops::{HitboxInput, OverlayLayerInput, OverlayResult, SceneItem, SpineLayerInput};
use wz_app::{ArtifactPolicy, Engine, OpContext};
use wz_image::overlay::OverlayLayer;

use crate::state::AppState;

/// 층 하나: 노드를 읽을 루트(열린 WZ 파일)와 설정.
#[derive(Debug, Clone)]
pub struct LayerEntry {
    pub root: PathBuf,
    pub input: OverlayLayerInput,
    /// "아래 층과 합치기"로 구운 층. 있으면 `input` 은 그 위에 덮을 설정뿐이다.
    pub baked: Option<Arc<OverlayLayer>>,
}

impl LayerEntry {
    /// 목록에 보일 이름.
    #[must_use]
    pub fn label(&self) -> String {
        if let Some(name) = &self.input.name {
            return name.clone();
        }
        if let Some(baked) = &self.baked {
            return format!("합친 층: {}", baked.name);
        }
        let kind = if self.input.hitbox.is_some() {
            "범위"
        } else if self.input.spine.is_some() {
            "Spine"
        } else if self.input.multi_frame.is_some() {
            "멀티프레임"
        } else {
            "층"
        };
        match &self.input.path {
            Some(path) => format!("{kind}: {}", path.rsplit('/').next().unwrap_or(path)),
            None => kind.to_string(),
        }
    }
}

/// 말풍선 반지 층(원본 `ShowChatBalloonRingOverlay` 가 얹는 "말풍선 반지" 층).
#[must_use]
pub fn balloon_entry(root: PathBuf, path: String) -> LayerEntry {
    LayerEntry {
        root,
        input: OverlayLayerInput {
            path: Some(path),
            chat_balloon: true,
            name: Some("말풍선 반지".into()),
            ..OverlayLayerInput::default()
        },
        baked: None,
    }
}

/// 멀티프레임 층(원본 `MultiFrameAnimator`, 애니메이션 이름 하나).
#[must_use]
pub fn multi_frame_entry(root: PathBuf, path: String, animation: String) -> LayerEntry {
    LayerEntry {
        root,
        input: OverlayLayerInput {
            path: Some(path),
            multi_frame: Some(animation),
            ..OverlayLayerInput::default()
        },
        baked: None,
    }
}

/// Spine 층. 빈 이름은 원본 기본값(첫 애니메이션·첫 스킨).
#[must_use]
pub fn spine_entry(root: PathBuf, path: String, animation: &str, skin: &str) -> LayerEntry {
    let named = |s: &str| Some(s.trim().to_string()).filter(|s| !s.is_empty());
    LayerEntry {
        root,
        input: OverlayLayerInput {
            path: Some(path),
            spine: Some(SpineLayerInput {
                animation: named(animation),
                skin: named(skin),
            }),
            ..OverlayLayerInput::default()
        },
        baked: None,
    }
}

/// 범위 층을 더하기 전의 입력(원본 "범위 설정" 창).
#[derive(Debug, Clone)]
pub struct HitboxDraft {
    pub shape: usize,
    pub auto_area: bool,
    pub lt: [i32; 2],
    pub rb: [i32; 2],
    pub radius: i32,
    /// `x,y; x,y; …`
    pub vertices: String,
}

impl Default for HitboxDraft {
    fn default() -> Self {
        Self {
            shape: 0,
            auto_area: false,
            lt: [-50, -50],
            rb: [50, 50],
            radius: 50,
            vertices: "0,-50; 50,50; -50,50".into(),
        }
    }
}

const SHAPES: [(&str, &str); 3] = [("rect", "사각형"), ("circle", "원"), ("polygon", "다각형")];

/// `x,y; x,y` 를 꼭짓점으로. 틀린 칸이 있으면 그 칸을 알려준다.
pub fn parse_vertices(text: &str) -> Result<Vec<[i32; 2]>, String> {
    text.split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|pair| {
            let mut it = pair.split(',').map(|v| v.trim().parse::<i32>());
            match (it.next(), it.next(), it.next()) {
                (Some(Ok(x)), Some(Ok(y)), None) => Ok([x, y]),
                _ => Err(format!("꼭짓점은 x,y 여야 한다: {pair}")),
            }
        })
        .collect()
}

impl HitboxDraft {
    /// 범위 층 입력. 자동 범위는 `source` 노드의 프레임을 따라간다.
    pub fn to_input(&self, source: Option<String>) -> Result<OverlayLayerInput, String> {
        if self.auto_area && source.is_none() {
            return Err("자동 범위는 트리에서 애니메이션 노드를 먼저 골라야 한다".into());
        }
        let vertices = if self.shape == 2 {
            Some(parse_vertices(&self.vertices)?)
        } else {
            None
        };
        Ok(OverlayLayerInput {
            path: if self.auto_area { source } else { None },
            hitbox: Some(HitboxInput {
                auto_area: self.auto_area,
                lt: Some(self.lt),
                rb: Some(self.rb),
                shape: Some(SHAPES[self.shape.min(2)].0.to_string()),
                radius: Some(self.radius),
                vertices,
                duration: None,
            }),
            ..OverlayLayerInput::default()
        })
    }
}

/// 워커가 돌려주는 것.
enum Done {
    Preview(Result<OverlayResult, String>),
    Saved(Result<PathBuf, String>),
    /// 합친 층과 그 위치(위 층 번호).
    Merged(Result<(usize, OverlayLayer), String>),
}

struct Job {
    rx: Receiver<Done>,
    cancel: Arc<AtomicBool>,
    /// 합치기면 시작할 때 층 목록의 지문. 결과가 왔을 때 층이 바뀌었으면 버린다.
    merge_from: Option<Vec<String>>,
}

/// 층 목록의 지문: 루트·입력·구운 층(포인터)이 같으면 같다.
fn fingerprint(layers: &[LayerEntry]) -> Vec<String> {
    layers
        .iter()
        .map(|e| {
            format!(
                "{}|{:?}|{:?}",
                e.root.display(),
                e.input,
                e.baked.as_ref().map(Arc::as_ptr)
            )
        })
        .collect()
}

struct Preview {
    result: OverlayResult,
    textures: Vec<egui::TextureHandle>,
    started: Instant,
}

/// 패널 상태.
pub struct OverlayPanelState {
    pub layers: Vec<LayerEntry>,
    pub selected: Option<usize>,
    pub frame_delay: u32,
    pub use_background: bool,
    pub background: [u8; 3],
    pub hitbox: HitboxDraft,
    pub message: String,
    engine: Arc<Engine>,
    job: Option<Job>,
    preview: Option<Preview>,
    color_text: String,
    /// "다른 층 더하기"의 입력: 멀티프레임 애니메이션 이름, Spine 애니메이션·스킨.
    pub multi_name: String,
    pub spine_animation: String,
    pub spine_skin: String,
    /// 미리보기에서 고른 층을 끄는 중인 거리(미리보기 px).
    drag: egui::Vec2,
}

impl Default for OverlayPanelState {
    fn default() -> Self {
        Self {
            layers: Vec::new(),
            selected: None,
            frame_delay: wz_app::ops::OVERLAY_DEFAULT_FRAME_DELAY,
            use_background: false,
            background: [255, 255, 255],
            hitbox: HitboxDraft::default(),
            message: String::new(),
            engine: Arc::default(),
            job: None,
            preview: None,
            color_text: String::new(),
            multi_name: String::new(),
            spine_animation: String::new(),
            spine_skin: String::new(),
            drag: egui::Vec2::ZERO,
        }
    }
}

impl OverlayPanelState {
    /// 층을 더하고 고른다. 한도를 넘으면 거절한다.
    pub fn push(&mut self, entry: LayerEntry) -> Result<(), String> {
        if self.layers.len() >= wz_app::ops::OVERLAY_MAX_LAYERS {
            return Err(format!("층은 {}개까지다", wz_app::ops::OVERLAY_MAX_LAYERS));
        }
        self.layers.push(entry);
        self.select(Some(self.layers.len() - 1));
        Ok(())
    }

    fn select(&mut self, index: Option<usize>) {
        self.selected = index.filter(|i| *i < self.layers.len());
        self.color_text = self
            .selected
            .and_then(|i| self.layers[i].input.color.clone())
            .unwrap_or_default();
    }

    /// 고른 층을 한 칸 위(앞, `-1`)나 아래(`+1`)로.
    pub fn move_selected(&mut self, delta: isize) {
        let Some(i) = self.selected else { return };
        let Some(j) = i
            .checked_add_signed(delta)
            .filter(|j| *j < self.layers.len())
        else {
            return;
        };
        self.layers.swap(i, j);
        self.selected = Some(j);
    }

    /// 고른 층을 지운다(원본 `DeleteOverlayLayer`: 같은 자리나 마지막 층을 고른다).
    pub fn delete_selected(&mut self) {
        let Some(i) = self.selected else { return };
        self.layers.remove(i);
        let next = if self.layers.is_empty() {
            None
        } else {
            Some(i.min(self.layers.len() - 1))
        };
        self.select(next);
    }

    /// 고른 층을 바로 위에 복사한다(원본 `CopyOverlayLayer`).
    pub fn copy_selected(&mut self) -> Result<(), String> {
        let Some(i) = self.selected else {
            return Ok(());
        };
        if self.layers.len() >= wz_app::ops::OVERLAY_MAX_LAYERS {
            return Err(format!("층은 {}개까지다", wz_app::ops::OVERLAY_MAX_LAYERS));
        }
        let copy = self.layers[i].clone();
        self.layers.insert(i + 1, copy);
        self.select(Some(i + 1));
        Ok(())
    }

    /// 고른 층을 아래 층과 합칠 수 있는지(원본 `CanMergeOverlayDown`: 둘 다 마스크 없음, Spine
    /// 아님). 숨긴 층도 합치지 않는다.
    #[must_use]
    pub fn can_merge_selected(&self) -> bool {
        let Some(i) = self.selected else { return false };
        let ok = |e: &LayerEntry| {
            let unmasked = e.input.mask.as_deref().is_none_or(|m| m == "none")
                && e.baked
                    .as_ref()
                    .is_none_or(|b| b.options.masking_type == wz_image::overlay::MaskingType::None);
            unmasked && e.input.spine.is_none() && e.input.visible != Some(false)
        };
        i > 0 && i < self.layers.len() && ok(&self.layers[i]) && ok(&self.layers[i - 1])
    }

    /// 합친 결과를 받아 두 층을 하나로 바꾼다. 아래 층의 루트를 쓴다.
    pub fn apply_merge(&mut self, upper: usize, layer: OverlayLayer) {
        if upper == 0 || upper >= self.layers.len() {
            return;
        }
        let root = self.layers[upper - 1].root.clone();
        // 설정 창이 구운 층의 실제 값(시작·길이·알파·끝 프레임)을 보이게 채운다.
        let o = &layer.options;
        let input = OverlayLayerInput {
            offset: Some(o.ani_offset),
            png_delay: Some(o.png_delay),
            alpha: Some(o.alpha),
            end_index: Some(o.ani_end_index),
            ..OverlayLayerInput::default()
        };
        self.layers[upper - 1] = LayerEntry {
            root,
            input,
            baked: Some(Arc::new(layer)),
        };
        self.layers.remove(upper);
        self.select(Some(upper - 1));
    }

    /// 고른 층의 위치(`x`·`y`)를 옮긴다(원본 `OverlayEditorControl` 끌기).
    pub fn nudge_selected(&mut self, dx: i32, dy: i32) {
        let Some(i) = self.selected else { return };
        let Some(entry) = self.layers.get_mut(i) else {
            return;
        };
        let base = |v: Option<i32>, baked: i32| v.unwrap_or(baked);
        let (bx, by) = entry
            .baked
            .as_ref()
            .map_or((0, 0), |b| (b.options.pos_x, b.options.pos_y));
        entry.input.x = Some(base(entry.input.x, bx).saturating_add(dx));
        entry.input.y = Some(base(entry.input.y, by).saturating_add(dy));
    }

    fn merge_selected(&mut self, ctx: Option<egui::Context>) {
        let Some(upper) = self.selected.filter(|_| self.can_merge_selected()) else {
            return;
        };
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let layers = self.layers.clone();
        let engine = Arc::clone(&self.engine);
        let cx = OpContext::new(
            Arc::clone(&cancel),
            ArtifactPolicy::new(std::env::temp_dir().join("wzcr-gui-artifacts")),
        );
        std::thread::spawn(move || {
            let items = scene_items(&layers);
            let result = wz_app::ops::merge_overlay_down(&engine, &items, upper, &cx)
                .map(|layer| (upper, layer))
                .map_err(|err| err.message);
            let _ = tx.send(Done::Merged(result));
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        });
        self.job = Some(Job {
            rx,
            cancel,
            merge_from: Some(fingerprint(&self.layers)),
        });
        self.message = "합치는 중…".into();
    }

    fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn start(&mut self, ctx: Option<egui::Context>, save: Option<(PathBuf, bool)>) {
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let layers = self.layers.clone();
        let engine = Arc::clone(&self.engine);
        let frame_delay = Some(self.frame_delay.max(1));
        let background = self.use_background.then(|| {
            let [r, g, b] = self.background;
            format!("#{r:02x}{g:02x}{b:02x}")
        });
        let cx = OpContext::new(
            Arc::clone(&cancel),
            ArtifactPolicy::new(std::env::temp_dir().join("wzcr-gui-artifacts")),
        );
        let cancel_flag = Arc::clone(&cancel);
        std::thread::spawn(move || {
            let items = scene_items(&layers);
            let max_delay = save.as_ref().map(|(_, gif)| {
                if *gif {
                    wz_app::ops::OVERLAY_GIF_MAX_DELAY_MS
                } else {
                    wz_app::ops::OVERLAY_APNG_MAX_DELAY_MS
                }
            });
            let result = wz_app::ops::render_overlay_items(
                &engine,
                &items,
                frame_delay,
                background.as_deref(),
                max_delay,
                &cx,
            )
            .map_err(|err| err.message);
            let done = match save {
                None => Done::Preview(result),
                Some((out, gif)) => Done::Saved(result.and_then(|result| {
                    let bytes = wz_app::ops::encode_overlay(&result.render, gif)?;
                    write_unless_cancelled(&out, &bytes, &cancel_flag)?;
                    Ok(out)
                })),
            };
            let _ = tx.send(done);
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        });
        self.job = Some(Job {
            rx,
            cancel,
            merge_from: None,
        });
    }

    /// 미리보기 끌기를 놓았다. 그리기·저장·합치기가 돌고 있으면 그 일을 바꾸지 않고 끌기를 버린다.
    fn finish_drag(&mut self, ctx: Option<egui::Context>) {
        let (dx, dy) = (self.drag.x.round() as i32, self.drag.y.round() as i32);
        self.drag = egui::Vec2::ZERO;
        if (dx, dy) == (0, 0) || self.layers.is_empty() {
            return;
        }
        if self.busy() {
            self.message = "그리거나 저장하는 동안에는 층을 옮기지 않는다".into();
            return;
        }
        self.nudge_selected(dx, dy);
        self.start(ctx, None);
    }

    /// 합치는 일이 돌고 있다.
    fn merging(&self) -> bool {
        self.job.as_ref().is_some_and(|j| j.merge_from.is_some())
    }

    /// 끝난 일을 받는다. 미리보기는 텍스처로 올린다.
    fn poll(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.job else { return };
        let Ok(done) = job.rx.try_recv() else { return };
        let merge_from = self.job.take().and_then(|j| j.merge_from);
        match done {
            Done::Preview(Ok(result)) => {
                let render = &result.render;
                let size = [render.width as usize, render.height as usize];
                let textures = render
                    .frames
                    .iter()
                    .enumerate()
                    .map(|(i, f)| {
                        ctx.load_texture(
                            format!("overlay_frame_{i}"),
                            egui::ColorImage::from_rgba_unmultiplied(size, &f.rgba),
                            egui::TextureOptions::NEAREST,
                        )
                    })
                    .collect();
                self.message = format!(
                    "{}x{}, {}프레임, {}ms",
                    render.width,
                    render.height,
                    render.frames.len(),
                    render
                        .frames
                        .iter()
                        .map(|f| u64::from(f.delay_ms))
                        .sum::<u64>()
                );
                self.preview = Some(Preview {
                    result,
                    textures,
                    started: Instant::now(),
                });
            }
            Done::Merged(Ok((upper, layer))) => {
                if merge_from.is_some_and(|from| from != fingerprint(&self.layers)) {
                    self.message = "합치는 사이 층이 바뀌어 결과를 버렸다".into();
                } else {
                    self.message = format!("합침: {}", layer.name);
                    self.apply_merge(upper, layer);
                }
            }
            Done::Preview(Err(err)) | Done::Saved(Err(err)) | Done::Merged(Err(err)) => {
                self.message = err;
            }
            Done::Saved(Ok(out)) => self.message = format!("저장: {}", out.display()),
        }
    }
}

/// 층 목록을 장면 항목으로.
fn scene_items(layers: &[LayerEntry]) -> Vec<SceneItem<'_>> {
    layers
        .iter()
        .map(|l| match &l.baked {
            Some(baked) => SceneItem::Baked(baked, &l.input),
            None => SceneItem::Input(l.root.as_path(), &l.input),
        })
        .collect()
}

/// 멈추지 않았을 때만 `out` 에 쓴다. 옆의 임시 파일에 쓴 뒤 멈춤을 다시 보고 바꿔 넣으므로, 멈춘
/// 저장이 뒤에 시작한 저장의 파일을 덮지 않는다.
fn write_unless_cancelled(out: &Path, bytes: &[u8], cancel: &AtomicBool) -> Result<(), String> {
    let cancelled = || "멈춘 저장은 파일을 쓰지 않았다".to_string();
    if cancel.load(Ordering::Relaxed) {
        return Err(cancelled());
    }
    let mut tmp = out.as_os_str().to_owned();
    tmp.push(format!(".{}.part", std::process::id()));
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, bytes).map_err(|err| err.to_string())?;
    if cancel.load(Ordering::Relaxed) {
        let _ = std::fs::remove_file(&tmp);
        return Err(cancelled());
    }
    std::fs::rename(&tmp, out).map_err(|err| {
        let _ = std::fs::remove_file(&tmp);
        err.to_string()
    })
}

/// 미리보기에서 `elapsed_ms` 에 보일 프레임 번호.
#[must_use]
pub fn frame_at(delays: &[u32], elapsed_ms: u64) -> usize {
    let total: u64 = delays.iter().map(|d| u64::from(*d)).sum();
    if total == 0 {
        return 0;
    }
    let mut t = elapsed_ms % total;
    for (i, d) in delays.iter().enumerate() {
        if t < u64::from(*d) {
            return i;
        }
        t -= u64::from(*d);
    }
    delays.len().saturating_sub(1)
}

fn opt_i32(ui: &mut egui::Ui, label: &str, value: &mut Option<i32>, default: i32) {
    ui.label(label);
    let mut v = value.unwrap_or(default);
    if ui.add(egui::DragValue::new(&mut v)).changed() {
        *value = Some(v);
    }
}

/// 기본값이 층마다 다른 칸(알파·한 장 길이·끝 시각): 비어 있으면 "자동" 으로 보이고, 누르면
/// `start` 로 값을 정한다. 정한 값은 "자동" 으로 되돌릴 수 있다.
fn opt_auto(ui: &mut egui::Ui, label: &str, value: &mut Option<i32>, start: i32) {
    ui.label(label);
    ui.horizontal(|ui| match value {
        Some(v) => {
            ui.add(egui::DragValue::new(v));
            if ui
                .small_button("자동")
                .on_hover_text("층 기본값으로 되돌린다")
                .clicked()
            {
                *value = None;
            }
        }
        None => {
            if ui
                .small_button("자동")
                .on_hover_text("층 기본값을 쓴다. 누르면 값을 정한다")
                .clicked()
            {
                *value = Some(start);
            }
        }
    });
}

fn opt_bool(ui: &mut egui::Ui, label: &str, value: &mut Option<bool>, default: bool) {
    let mut v = value.unwrap_or(default);
    if ui.checkbox(&mut v, label).changed() {
        *value = Some(v);
    }
}

fn layer_settings(ui: &mut egui::Ui, input: &mut OverlayLayerInput, color_text: &mut String) {
    let hitbox = input.hitbox.is_some();
    let mut name = input.name.clone().unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label("이름");
        if ui.text_edit_singleline(&mut name).changed() {
            input.name = (!name.is_empty()).then_some(name);
        }
    });
    egui::Grid::new("overlay_layer_grid")
        .num_columns(6)
        .show(ui, |ui| {
            opt_i32(ui, "시작(ms)", &mut input.offset, 0);
            opt_i32(ui, "첫 프레임", &mut input.start_index, 0);
            opt_i32(ui, "끝 프레임(-1 끝)", &mut input.end_index, -1);
            ui.end_row();
            opt_i32(ui, "X", &mut input.x, 0);
            opt_i32(ui, "Y", &mut input.y, 0);
            opt_auto(ui, "한 장 길이(ms)", &mut input.png_delay, 120);
            ui.end_row();
            opt_i32(ui, "이동 시작", &mut input.move_start, 0);
            opt_i32(ui, "속도 X(px/s)", &mut input.speed_x, 0);
            opt_i32(ui, "속도 Y", &mut input.speed_y, 0);
            ui.end_row();
            opt_i32(ui, "거리 X", &mut input.go_x, 0);
            opt_i32(ui, "거리 Y", &mut input.go_y, 0);
            opt_i32(ui, "각도(°)", &mut input.angle, 0);
            ui.end_row();
            opt_i32(ui, "회전 시작", &mut input.rotation_start, 0);
            opt_i32(ui, "회전 속도(°/s)", &mut input.rotation_speed, 0);
            opt_i32(ui, "회전량", &mut input.rotation_amount, 0);
            ui.end_row();
            opt_i32(ui, "크기(%)", &mut input.scale, 100);
            opt_i32(ui, "크기 시작", &mut input.scale_start, 0);
            opt_i32(ui, "크기 끝", &mut input.scale_end, 0);
            ui.end_row();
            opt_auto(
                ui,
                "알파(%)",
                &mut input.alpha,
                if hitbox {
                    wz_app::ops::OVERLAY_DEFAULT_HITBOX_ALPHA
                } else {
                    100
                },
            );
            opt_i32(ui, "알파 시작", &mut input.alpha_start, 0);
            opt_auto(ui, "알파 끝", &mut input.alpha_end, 120);
            ui.end_row();
        });
    ui.horizontal(|ui| {
        let mut gradation = input.scale_to.is_some();
        if ui.checkbox(&mut gradation, "크기 변화 →").changed() {
            input.scale_to = gradation.then_some(input.scale.unwrap_or(100));
        }
        if let Some(to) = &mut input.scale_to {
            ui.add(egui::DragValue::new(to).suffix("%"));
        }
        let mut fade = input.alpha_to.is_some();
        if ui.checkbox(&mut fade, "알파 변화 →").changed() {
            input.alpha_to = fade.then_some(0);
        }
        if let Some(to) = &mut input.alpha_to {
            ui.add(egui::DragValue::new(to).suffix("%"));
        }
    });
    ui.horizontal(|ui| {
        opt_bool(ui, "좌우 반전", &mut input.flip_x, false);
        opt_bool(ui, "상하 반전", &mut input.flip_y, false);
        opt_bool(ui, "이동 끝까지", &mut input.full_move, true);
        opt_bool(ui, "회전 끝까지", &mut input.full_rotate, true);
        opt_bool(ui, "크기 끝까지", &mut input.full_scale, true);
    });
    ui.horizontal(|ui| {
        ui.label("마스크");
        let current = input.mask.clone().unwrap_or_else(|| "none".into());
        egui::ComboBox::from_id_salt("overlay_mask")
            .selected_text(match current.as_str() {
                "erase" => "지우기",
                "keep" => "남기기",
                _ => "없음",
            })
            .show_ui(ui, |ui| {
                for (key, text) in [("none", "없음"), ("erase", "지우기"), ("keep", "남기기")]
                {
                    if ui.selectable_label(current == key, text).clicked() {
                        input.mask = (key != "none").then(|| key.to_string());
                    }
                }
            });
        opt_bool(ui, "바깥 마스크", &mut input.mask_outside, false);
        ui.label("색(#RRGGBBAA)");
        if ui
            .add(egui::TextEdit::singleline(color_text).desired_width(90.0))
            .changed()
        {
            input.color = (!color_text.trim().is_empty()).then(|| color_text.trim().to_string());
        }
        if input.hitbox.is_some() {
            let dashed = input.outline.as_deref() == Some("dashed");
            let mut d = dashed;
            if ui.checkbox(&mut d, "점선 외곽선").changed() {
                input.outline = d.then(|| "dashed".to_string());
            }
        }
    });
}

fn hitbox_form(ui: &mut egui::Ui, draft: &mut HitboxDraft) {
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("overlay_hitbox_shape")
            .selected_text(SHAPES[draft.shape.min(2)].1)
            .show_ui(ui, |ui| {
                for (i, (_, text)) in SHAPES.iter().enumerate() {
                    ui.selectable_value(&mut draft.shape, i, *text);
                }
            });
        ui.checkbox(&mut draft.auto_area, "자동 범위(고른 애니메이션의 lt·rb)");
    });
    ui.horizontal(|ui| {
        let lt_label = match (draft.auto_area, draft.shape) {
            (true, _) => "더할 위치",
            (false, 1) => "중심",
            (false, 2) => "옮길 위치",
            _ => "LT",
        };
        ui.label(lt_label);
        ui.add(egui::DragValue::new(&mut draft.lt[0]));
        ui.add(egui::DragValue::new(&mut draft.lt[1]));
        if !draft.auto_area && draft.shape == 0 {
            ui.label("RB");
            ui.add(egui::DragValue::new(&mut draft.rb[0]));
            ui.add(egui::DragValue::new(&mut draft.rb[1]));
        }
        if !draft.auto_area && draft.shape == 1 {
            ui.label("반지름");
            ui.add(egui::DragValue::new(&mut draft.radius).range(1..=2048));
        }
    });
    if !draft.auto_area && draft.shape == 2 {
        ui.horizontal(|ui| {
            ui.label("꼭짓점");
            ui.text_edit_singleline(&mut draft.vertices);
        });
    }
}

/// 층 더하기·목록·순서·설정. 합치는 동안에는 꺼 둔다.
fn layer_controls(ui: &mut egui::Ui, state: &AppState, panel: &mut OverlayPanelState, busy: bool) {
    ui.horizontal(|ui| {
        let selection = state.archive_path.clone().zip(state.selected.clone());
        if ui
            .add_enabled(selection.is_some(), egui::Button::new("고른 노드를 층으로"))
            .on_hover_text("트리에서 고른 캔버스나 번호 프레임 애니메이션을 맨 위 층으로 더한다")
            .clicked()
        {
            if let Some((root, path)) = selection.clone() {
                let entry = LayerEntry {
                    root,
                    input: OverlayLayerInput {
                        path: Some(path),
                        ..OverlayLayerInput::default()
                    },
                    baked: None,
                };
                if let Err(err) = panel.push(entry) {
                    panel.message = err;
                }
            }
        }
        if ui
            .add_enabled(
                selection.is_some(),
                egui::Button::new("말풍선 반지를 층으로"),
            )
            .on_hover_text("고른 노드의 nw…se 멀티프레임을 원본 자리대로 합쳐 층으로 더한다")
            .clicked()
        {
            if let Some((root, path)) = selection.clone() {
                if let Err(err) = panel.push(balloon_entry(root, path)) {
                    panel.message = err;
                }
            }
        }
        ui.add(
            egui::DragValue::new(&mut panel.frame_delay)
                .range(1..=1000)
                .prefix("프레임 간격 ")
                .suffix("ms"),
        );
        ui.checkbox(&mut panel.use_background, "배경");
        if panel.use_background {
            ui.color_edit_button_srgb(&mut panel.background);
        }
    });

    egui::CollapsingHeader::new("범위 층 더하기")
        .id_salt("overlay_hitbox")
        .show(ui, |ui| {
            hitbox_form(ui, &mut panel.hitbox);
            let root = state.archive_path.clone();
            if ui
                .add_enabled(root.is_some(), egui::Button::new("범위 층 더하기"))
                .clicked()
            {
                let source = state.selected.clone();
                match panel.hitbox.to_input(source) {
                    Ok(input) => {
                        if let Some(root) = root {
                            if let Err(err) = panel.push(LayerEntry {
                                root,
                                input,
                                baked: None,
                            }) {
                                panel.message = err;
                            }
                        }
                    }
                    Err(err) => panel.message = err,
                }
            }
        });

    egui::CollapsingHeader::new("멀티프레임·Spine 층 더하기")
        .id_salt("overlay_other_kinds")
        .show(ui, |ui| {
            let selection = state.archive_path.clone().zip(state.selected.clone());
            ui.horizontal(|ui| {
                ui.label("애니메이션 이름");
                ui.text_edit_singleline(&mut panel.multi_name);
                let ok = selection.is_some() && !panel.multi_name.trim().is_empty();
                if ui
                    .add_enabled(ok, egui::Button::new("멀티프레임 층으로"))
                    .on_hover_text("번호 프레임마다 같은 이름의 캔버스가 있는 노드에서 한 이름만 층으로. 틀린 이름이면 그리기에서 이름 목록을 알려 준다")
                    .clicked()
                {
                    if let Some((root, path)) = selection.clone() {
                        let entry =
                            multi_frame_entry(root, path, panel.multi_name.trim().to_string());
                        if let Err(err) = panel.push(entry) {
                            panel.message = err;
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Spine 애니메이션");
                ui.text_edit_singleline(&mut panel.spine_animation);
                ui.label("스킨");
                ui.text_edit_singleline(&mut panel.spine_skin);
                if ui
                    .add_enabled(selection.is_some(), egui::Button::new("Spine 층으로"))
                    .on_hover_text("고른 노드의 Spine 스켈레톤을 층으로. 빈 칸은 첫 애니메이션·첫 스킨. spine 기능으로 빌드해야 그린다")
                    .clicked()
                {
                    if let Some((root, path)) = selection.clone() {
                        let entry =
                            spine_entry(root, path, &panel.spine_animation, &panel.spine_skin);
                        if let Err(err) = panel.push(entry) {
                            panel.message = err;
                        }
                    }
                }
            });
        });

    ui.separator();
    // 원본 목록처럼 위 층이 위에 보인다.
    // 층이 많아도 설정·그리기 단추가 밀려나지 않도록 목록은 높이를 정해 넘기게 한다.
    let mut clicked = None;
    egui::ScrollArea::vertical()
        .id_salt("overlay_layers")
        .max_height(160.0)
        .show(ui, |ui| {
            for index in (0..panel.layers.len()).rev() {
                ui.horizontal(|ui| {
                    let mut visible = panel.layers[index].input.visible.unwrap_or(true);
                    if ui.checkbox(&mut visible, "").changed() {
                        panel.layers[index].input.visible = Some(visible);
                    }
                    let label = panel.layers[index].label();
                    if ui
                        .selectable_label(panel.selected == Some(index), label)
                        .clicked()
                    {
                        clicked = Some(index);
                    }
                });
            }
        });
    if let Some(index) = clicked {
        panel.select(Some(index));
    }
    ui.horizontal(|ui| {
        let has = panel.selected.is_some();
        if ui.add_enabled(has, egui::Button::new("위로")).clicked() {
            panel.move_selected(1);
        }
        if ui.add_enabled(has, egui::Button::new("아래로")).clicked() {
            panel.move_selected(-1);
        }
        if ui.add_enabled(has, egui::Button::new("복사")).clicked() {
            if let Err(err) = panel.copy_selected() {
                panel.message = err;
            }
        }
        if ui.add_enabled(has, egui::Button::new("지우기")).clicked() {
            panel.delete_selected();
        }
        if ui
            .add_enabled(
                panel.can_merge_selected() && !busy,
                egui::Button::new("아래 층과 합치기"),
            )
            .on_hover_text(
                "고른 층과 바로 아래 층을 30ms 간격으로 구워 층 하나로 바꾼다(마스크 층은 안 됨)",
            )
            .clicked()
        {
            panel.merge_selected(Some(ui.ctx().clone()));
        }
    });

    if let Some(index) = panel.selected {
        ui.separator();
        let OverlayPanelState {
            layers, color_text, ..
        } = panel;
        layer_settings(ui, &mut layers[index].input, color_text);
    }
}

pub fn show(ui: &mut egui::Ui, state: &AppState, panel: &mut OverlayPanelState) {
    panel.poll(ui.ctx());
    let busy = panel.busy();

    // 합치는 동안에는 층을 바꾸지 못하게 한다. 결과는 시작할 때의 층 번호로 들어가기 때문이다.
    let merging = panel.merging();
    ui.add_enabled_ui(!merging, |ui| layer_controls(ui, state, panel, busy));

    ui.separator();
    ui.horizontal(|ui| {
        let ready = !panel.layers.is_empty() && !busy;
        if ui.add_enabled(ready, egui::Button::new("그리기")).clicked() {
            panel.start(Some(ui.ctx().clone()), None);
        }
        for (gif, text) in [(false, "APNG 저장"), (true, "GIF 저장")] {
            if ui.add_enabled(ready, egui::Button::new(text)).clicked() {
                let ext = if gif { "gif" } else { "png" };
                if let Some(out) = rfd::FileDialog::new()
                    .add_filter(if gif { "GIF" } else { "APNG" }, &[ext])
                    .set_file_name(format!("overlay.{ext}"))
                    .save_file()
                {
                    panel.start(Some(ui.ctx().clone()), Some((out, gif)));
                }
            }
        }
        if busy {
            ui.spinner();
            if ui.button("멈춤").clicked() {
                if let Some(job) = panel.job.take() {
                    job.cancel.store(true, Ordering::Relaxed);
                }
                panel.message = "멈췄다".into();
            }
        }
        if !panel.message.is_empty() {
            ui.label(&panel.message);
        }
    });

    let mut drag_delta: Option<egui::Vec2> = None;
    let mut drag_stopped = false;
    if let Some(preview) = &panel.preview {
        let delays: Vec<u32> = preview
            .result
            .render
            .frames
            .iter()
            .map(|f| f.delay_ms)
            .collect();
        let elapsed = preview.started.elapsed().as_millis() as u64;
        let index = frame_at(&delays, elapsed);
        if let Some(texture) = preview.textures.get(index) {
            egui::ScrollArea::both()
                .id_salt("overlay_preview")
                .max_height(400.0)
                .show(ui, |ui| {
                    let response = ui.add(
                        egui::Image::new(texture)
                            .fit_to_original_size(1.0)
                            .sense(egui::Sense::drag()),
                    );
                    if panel.selected.is_some() {
                        drag_delta = Some(response.drag_delta());
                        drag_stopped = response.drag_stopped();
                    }
                });
        }
        if preview.textures.len() > 1 {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(15));
        }
        if panel.selected.is_some() {
            ui.label("미리보기를 끌면 고른 층이 옮겨진다(놓으면 다시 그린다)");
        }
    }
    // 원본 `OverlayEditorControl`: 미리보기를 끌어 고른 층을 옮긴다. 놓을 때 정수 px 로 반영.
    if let Some(delta) = drag_delta {
        panel.drag += delta;
    }
    if drag_stopped {
        panel.finish_drag(Some(ui.ctx().clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str) -> LayerEntry {
        LayerEntry {
            root: PathBuf::from("Effect.wz"),
            input: OverlayLayerInput {
                path: Some(path.into()),
                ..OverlayLayerInput::default()
            },
            baked: None,
        }
    }

    #[test]
    fn vertices_parse_and_report_bad_pairs() {
        assert_eq!(
            parse_vertices("0,-5; 5,5 ;-5,5;").unwrap(),
            vec![[0, -5], [5, 5], [-5, 5]]
        );
        assert!(parse_vertices("1,2; 3").unwrap_err().contains("3"));
        assert!(parse_vertices("1,2,3").is_err());
    }

    #[test]
    fn hitbox_draft_builds_inputs() {
        let mut draft = HitboxDraft::default();
        let input = draft.to_input(Some("Effect.img/anim".into())).unwrap();
        assert!(
            input.path.is_none(),
            "자동 범위가 아니면 노드를 읽지 않는다"
        );
        assert_eq!(
            input.hitbox.as_ref().unwrap().shape.as_deref(),
            Some("rect")
        );
        draft.auto_area = true;
        assert!(draft.to_input(None).is_err());
        let input = draft.to_input(Some("Effect.img/anim".into())).unwrap();
        assert_eq!(input.path.as_deref(), Some("Effect.img/anim"));
        draft.auto_area = false;
        draft.shape = 2;
        let input = draft.to_input(None).unwrap();
        assert_eq!(input.hitbox.unwrap().vertices.unwrap().len(), 3);
    }

    #[test]
    fn layer_list_moves_copies_and_deletes() {
        let mut panel = OverlayPanelState::default();
        panel.push(entry("A.img/a")).unwrap();
        panel.push(entry("A.img/b")).unwrap();
        assert_eq!(panel.selected, Some(1));
        panel.move_selected(-1);
        assert_eq!(panel.selected, Some(0));
        assert_eq!(panel.layers[0].input.path.as_deref(), Some("A.img/b"));
        panel.move_selected(-1);
        assert_eq!(panel.selected, Some(0));
        panel.copy_selected().unwrap();
        assert_eq!(panel.layers.len(), 3);
        assert_eq!(panel.selected, Some(1));
        panel.delete_selected();
        assert_eq!(panel.selected, Some(1));
        panel.selected = Some(1);
        panel.delete_selected();
        assert_eq!(panel.selected, Some(0));
        panel.delete_selected();
        assert_eq!(panel.selected, None);
        assert!(panel.layers.is_empty());
    }

    #[test]
    fn labels_name_the_node_or_hitbox() {
        assert_eq!(entry("A.img/x/effect").label(), "층: effect");
        let mut hitbox = entry("A.img/anim");
        hitbox.input.hitbox = Some(HitboxInput::default());
        assert_eq!(hitbox.label(), "범위: anim");
        hitbox.input.name = Some("내 범위".into());
        assert_eq!(hitbox.label(), "내 범위");
    }

    #[test]
    fn layer_limit_is_enforced() {
        let mut panel = OverlayPanelState::default();
        for _ in 0..wz_app::ops::OVERLAY_MAX_LAYERS {
            panel.push(entry("A.img/a")).unwrap();
        }
        assert!(panel.push(entry("A.img/a")).is_err());
        assert!(panel.copy_selected().is_err());
    }

    #[test]
    fn cancelled_saves_leave_the_file_alone() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("a.gif");
        std::fs::write(&out, b"newer").unwrap();
        let cancel = AtomicBool::new(true);
        assert!(write_unless_cancelled(&out, b"old", &cancel).is_err());
        assert_eq!(std::fs::read(&out).unwrap(), b"newer");
        cancel.store(false, Ordering::Relaxed);
        write_unless_cancelled(&out, b"done", &cancel).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"done");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn balloon_layers_render_through_the_worker() {
        let dir = tempfile::tempdir().unwrap();
        let wz = dir.path().join("UI.wz");
        std::fs::write(&wz, corpus_builder::chat_balloon_pkg1()).unwrap();
        let mut panel = OverlayPanelState::default();
        panel
            .push(balloon_entry(wz, "ChatBalloon.img/ring".into()))
            .unwrap();
        assert_eq!(panel.layers[0].label(), "말풍선 반지");
        panel.start(None, None);
        let job = panel.job.take().unwrap();
        match job
            .rx
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap()
        {
            Done::Preview(Ok(result)) => {
                assert_eq!((result.render.width, result.render.height), (56, 28));
            }
            Done::Preview(Err(err)) => panic!("{err}"),
            Done::Saved(_) => panic!("저장이 아니다"),
            Done::Merged(_) => panic!("합치기가 아니다"),
        }
    }

    #[test]
    fn preview_frame_follows_delays() {
        assert_eq!(frame_at(&[100, 50], 0), 0);
        assert_eq!(frame_at(&[100, 50], 120), 1);
        assert_eq!(frame_at(&[100, 50], 160), 0);
        assert_eq!(frame_at(&[], 10), 0);
    }

    #[test]
    fn rendering_uses_each_layers_root() {
        let dir = tempfile::tempdir().unwrap();
        let wz = dir.path().join("Effect.wz");
        std::fs::write(&wz, corpus_builder::overlay_pkg1()).unwrap();
        let mut panel = OverlayPanelState::default();
        panel
            .push(LayerEntry {
                root: wz.clone(),
                input: OverlayLayerInput {
                    path: Some("Effect.img/icon".into()),
                    ..OverlayLayerInput::default()
                },
                baked: None,
            })
            .unwrap();
        panel.start(None, None);
        let job = panel.job.take().unwrap();
        match job
            .rx
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap()
        {
            Done::Preview(Ok(result)) => {
                assert_eq!((result.render.width, result.render.height), (2, 2));
            }
            Done::Preview(Err(err)) => panic!("{err}"),
            Done::Saved(_) => panic!("저장이 아니다"),
            Done::Merged(_) => panic!("합치기가 아니다"),
        }
    }

    #[test]
    fn dragging_does_not_replace_a_running_save() {
        // 리뷰 #147: 저장 중에 끌기를 놓아도 저장을 미리보기로 바꾸지 않는다.
        let dir = tempfile::tempdir().unwrap();
        let wz = dir.path().join("Effect.wz");
        std::fs::write(&wz, corpus_builder::overlay_pkg1()).unwrap();
        let mut panel = OverlayPanelState::default();
        panel
            .push(LayerEntry {
                root: wz,
                input: OverlayLayerInput {
                    path: Some("Effect.img/icon".into()),
                    ..OverlayLayerInput::default()
                },
                baked: None,
            })
            .unwrap();
        let out = dir.path().join("o.png");
        panel.start(None, Some((out.clone(), false)));
        panel.drag = egui::vec2(5.0, 0.0);
        panel.finish_drag(None);
        assert_eq!(panel.layers[0].input.x, None);
        assert!(panel.message.contains("옮기지 않는다"));
        let job = panel.job.take().unwrap();
        match job
            .rx
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap()
        {
            Done::Saved(Ok(path)) => assert_eq!(path, out),
            _ => panic!("저장이 끝나야 한다"),
        }
        // 한가할 때는 옮기고 다시 그린다.
        panel.drag = egui::vec2(5.0, -2.0);
        panel.finish_drag(None);
        assert_eq!(
            (panel.layers[0].input.x, panel.layers[0].input.y),
            (Some(5), Some(-2))
        );
        assert!(panel.job.is_some());
    }

    #[test]
    fn merge_results_are_dropped_when_layers_change_meanwhile() {
        // 리뷰 #147: 합치는 사이 순서가 바뀌면 결과를 넣지 않는다.
        let dir = tempfile::tempdir().unwrap();
        let wz = dir.path().join("Effect.wz");
        std::fs::write(&wz, corpus_builder::overlay_pkg1()).unwrap();
        let mut panel = OverlayPanelState::default();
        for path in ["Effect.img/anim", "Effect.img/icon", "Effect.img/anim"] {
            panel
                .push(LayerEntry {
                    root: wz.clone(),
                    input: OverlayLayerInput {
                        path: Some(path.into()),
                        ..OverlayLayerInput::default()
                    },
                    baked: None,
                })
                .unwrap();
        }
        panel.select(Some(2));
        panel.merge_selected(None);
        assert!(panel.merging());
        // 버튼은 꺼져 있지만, 바뀌었다고 치고 순서를 바꾼다.
        panel.select(Some(0));
        panel.move_selected(1);
        let ctx = egui::Context::default();
        let deadline = Instant::now() + std::time::Duration::from_secs(30);
        while panel.job.is_some() && Instant::now() < deadline {
            panel.poll(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(panel.layers.len(), 3);
        assert!(panel.layers.iter().all(|e| e.baked.is_none()));
        assert!(panel.message.contains("버렸다"), "{}", panel.message);
    }

    #[test]
    fn merge_down_runs_in_the_worker_and_replaces_two_layers() {
        let dir = tempfile::tempdir().unwrap();
        let wz = dir.path().join("Effect.wz");
        std::fs::write(&wz, corpus_builder::overlay_pkg1()).unwrap();
        let mut panel = OverlayPanelState::default();
        for path in ["Effect.img/anim", "Effect.img/icon"] {
            panel
                .push(LayerEntry {
                    root: wz.clone(),
                    input: OverlayLayerInput {
                        path: Some(path.into()),
                        ..OverlayLayerInput::default()
                    },
                    baked: None,
                })
                .unwrap();
        }
        panel.select(Some(0));
        assert!(!panel.can_merge_selected());
        panel.select(Some(1));
        assert!(panel.can_merge_selected());
        panel.merge_selected(None);
        let job = panel.job.take().unwrap();
        let done = job
            .rx
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap();
        let Done::Merged(Ok((upper, layer))) = done else {
            panic!("합치기 실패");
        };
        panel.apply_merge(upper, layer);
        assert_eq!(panel.layers.len(), 1);
        assert_eq!(panel.selected, Some(0));
        assert!(panel.layers[0].label().contains("anim+icon"));
        // 설정 창은 구운 층의 실제 시작·길이를 보인다.
        let baked = panel.layers[0].baked.clone().unwrap();
        assert_eq!(panel.layers[0].input.offset, Some(baked.options.ani_offset));
        assert_eq!(
            panel.layers[0].input.png_delay,
            Some(baked.options.png_delay)
        );
        // 구운 층도 끌어 옮길 수 있다.
        panel.nudge_selected(4, -2);
        assert_eq!(
            (panel.layers[0].input.x, panel.layers[0].input.y),
            (Some(4), Some(-2))
        );
        // 구운 층으로도 다시 그린다.
        panel.start(None, None);
        let job = panel.job.take().unwrap();
        match job
            .rx
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap()
        {
            Done::Preview(Ok(result)) => assert_eq!(result.layers.len(), 1),
            _ => panic!("미리보기 실패"),
        }
    }

    #[test]
    fn masked_layers_do_not_merge_and_kinds_are_labelled() {
        let mut panel = OverlayPanelState::default();
        panel.push(entry("Effect.img/anim")).unwrap();
        let mut masked = entry("Effect.img/icon");
        masked.input.mask = Some("erase".into());
        panel.push(masked).unwrap();
        assert!(!panel.can_merge_selected());
        // 숨긴 층과 Spine 층도 합치지 않는다(원본 `CanMergeOverlayDown` 은 Spine 을 막는다).
        let mut hidden = entry("Effect.img/icon");
        hidden.input.visible = Some(false);
        panel.push(hidden).unwrap();
        assert!(!panel.can_merge_selected());
        panel.push(entry("Effect.img/icon")).unwrap();
        assert!(!panel.can_merge_selected(), "아래 층이 숨겨져 있다");
        panel.layers[2].input.visible = Some(true);
        assert!(panel.can_merge_selected());
        panel
            .push(spine_entry(
                PathBuf::from("E.wz"),
                "E.img/s".into(),
                "a",
                "",
            ))
            .unwrap();
        assert!(!panel.can_merge_selected());
        let multi = multi_frame_entry(PathBuf::from("E.wz"), "E.img/m".into(), "a".into());
        assert_eq!(multi.label(), "멀티프레임: m");
        let spine = spine_entry(PathBuf::from("E.wz"), "E.img/s".into(), " ", "skin");
        assert_eq!(spine.label(), "Spine: s");
        let input = spine.input.spine.unwrap();
        assert_eq!(
            (input.animation, input.skin.as_deref()),
            (None, Some("skin"))
        );
    }
}
