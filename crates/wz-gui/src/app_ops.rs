// wz-gui — `wz-app` 연산 다리 (#62, ADR-0007).
//
// GUI 는 CLI·MCP·데몬과 같은 연산을 프로세스 안에서 부른다. 같은 코드가 답하므로 화면에 보이는
// 자식 목록·PNG 가 `wz call node.list`·`wz export-png` 와 어긋나지 않는다. GUI 는 데몬에 의존하지
// 않는다(데몬이 없어도, 다른 빌드의 데몬이 떠 있어도 그대로 동작한다).

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};

use crossbeam_channel::{Receiver, Sender};
use wz_app::{AppError, ArtifactPolicy, Engine, OpContext};

/// 트리에 보일 자식 노드 하나(`node.list` 결과).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeChild {
    pub name: String,
    /// 트리 종류(`canvas`, `prop`, `val` …).
    pub kind: String,
    /// 자식이 있어 펼칠 수 있는지.
    pub expandable: bool,
}

/// 워커가 끝낸 일. UI 스레드가 [`AppOps::try_recv`] 로 매 프레임 받는다.
#[derive(Debug)]
pub enum OpsDone {
    /// 이미지 자식 목록.
    Children {
        /// 요청한 아카이브. 그사이 다른 파일을 열었으면 버린다.
        root: PathBuf,
        /// 트리 경로(`/이름.img`).
        path: String,
        /// 자식들 또는 오류 메시지.
        result: Result<Vec<TreeChild>, String>,
    },
    /// 애니메이션(GIF·APNG) 저장.
    Anim {
        /// 쓴 파일.
        out: PathBuf,
        /// 오류 메시지.
        result: Result<(), String>,
    },
    /// PNG 저장.
    Png {
        /// 쓴 파일.
        out: PathBuf,
        /// 오류 메시지.
        result: Result<(), String>,
    },
}

/// GUI 가 들고 있는 연산 엔진. 열린 아카이브 캐시를 호출끼리 나눈다.
///
/// 연산은 아카이브 전체 디렉터리를 다시 읽을 수 있으므로 UI 스레드에서 부르지 않는다
/// (`docs/gui-architecture.md` §5). `request_*` 가 워커 스레드를 띄우고 결과는 채널로 온다.
#[derive(Debug, Clone)]
pub struct AppOps {
    engine: Arc<Engine>,
    done_tx: Sender<OpsDone>,
    done_rx: Receiver<OpsDone>,
    /// 결과를 보낸 뒤 깨울 egui 컨텍스트. 입력이 없어 멈춘 화면도 결과가 오면 다시 그린다.
    waker: Arc<OnceLock<egui::Context>>,
}

impl Default for AppOps {
    fn default() -> Self {
        let (done_tx, done_rx) = crossbeam_channel::unbounded();
        Self {
            engine: Arc::default(),
            done_tx,
            done_rx,
            waker: Arc::default(),
        }
    }
}

impl AppOps {
    fn context() -> OpContext {
        // 산출물 파일을 쓰는 연산은 부르지 않지만 OpContext 에는 정책이 있어야 한다.
        OpContext::new(
            Arc::new(AtomicBool::new(false)),
            ArtifactPolicy::new(std::env::temp_dir().join("wzcr-gui-artifacts")),
        )
    }

    /// 연산을 돌리는 엔진. Unity 패널도 이것을 써서 같은 Classic World 원본(카탈로그·캐시)을
    /// 메인 트리와 나눈다.
    pub fn engine(&self) -> &Arc<Engine> {
        &self.engine
    }

    /// Classic World 폴더의 이미지·소리 묶음 논리 경로 전부. 트리 검색이 접힌 가지 아래까지
    /// 찾는 데 쓴다. 원본은 엔진에 캐시돼 있어 두 번째부터는 색인을 다시 만들지 않는다.
    pub fn unity_paths(&self, root: &Path) -> Result<Vec<String>, AppError> {
        let source = self.engine.unity_source(root)?;
        Ok(wz_app::ops::unity_catalog_paths(&source))
    }

    /// `root`(WZ 파일이나 데이터 루트)의 가상 경로 `path` 아래 자식을 `(이름, 트리 종류)` 로.
    /// `node.list` 와 같은 코드다. 종류는 트리 패널의 표기(`canvas`, `prop`, `val`, …)다.
    pub fn children(&self, root: &Path, path: &str) -> Result<Vec<TreeChild>, AppError> {
        let children = wz_app::ops::list_children(
            &self.engine,
            root,
            path.trim_start_matches('/'),
            &Self::context(),
        )?;
        Ok(children
            .into_iter()
            .map(|c| TreeChild {
                kind: match c.kind {
                    // Classic World(Unity) 루트에서는 폴더·이미지도 이 목록으로 온다(#172).
                    wz_app::NodeKind::Directory => "dir".to_owned(),
                    wz_app::NodeKind::Image => "img".to_owned(),
                    _ => tree_kind(c.value_type.as_deref()).to_owned(),
                },
                expandable: matches!(
                    c.kind,
                    wz_app::NodeKind::Directory | wz_app::NodeKind::Image
                ) || c.children.is_some_and(|n| n > 0),
                name: c.name,
            })
            .collect())
    }

    /// `canvas.export_png` 와 `wz export-png` 가 쓰는 변환으로 PNG 파일 바이트를 만든다.
    /// 캔버스가 아닌 노드(이미지 포함)면 그 아래 첫 캔버스를 쓴다.
    pub fn export_png(&self, root: &Path, path: &str) -> Result<Vec<u8>, AppError> {
        wz_app::ops::export_png(
            &self.engine,
            root,
            path.trim_start_matches('/'),
            &Self::context(),
        )
        .map(|image| image.bytes)
    }

    /// 워커가 결과를 보낸 뒤 다시 그리게 할 컨텍스트. 처음 한 번만 정해진다.
    pub fn set_waker(&self, ctx: &egui::Context) {
        let _ = self.waker.get_or_init(|| ctx.clone());
    }

    /// 결과를 보내고 UI 를 깨운다. 깨우기는 보낸 뒤라야 다음 프레임이 결과를 받는다.
    pub(crate) fn publish(&self, done: OpsDone) {
        let _ = self.done_tx.send(done);
        if let Some(ctx) = self.waker.get() {
            ctx.request_repaint();
        }
    }

    /// 워커에서 [`AppOps::children`] 을 부르고 [`OpsDone::Children`] 을 보낸다.
    pub fn request_children(&self, root: PathBuf, path: String) {
        self.request_children_as(root, path.clone(), path);
    }

    /// [`Self::request_children`] 이되 결과를 트리 경로 `key` 로 보낸다(가상 경로와 트리 경로가
    /// 다를 때, 예: 메인 트리의 Unity 줄 `unity:/Character` → `Character`).
    pub fn request_children_as(&self, root: PathBuf, path: String, key: String) {
        let ops = self.clone();
        std::thread::spawn(move || {
            let result = ops.children(&root, &path).map_err(|err| err.message);
            ops.publish(OpsDone::Children {
                root,
                path: key,
                result,
            });
        });
    }

    /// 워커에서 PNG 를 만들어 `out` 에 쓰고 [`OpsDone::Png`] 을 보낸다.
    pub fn request_png(&self, root: PathBuf, path: String, out: PathBuf) {
        let ops = self.clone();
        std::thread::spawn(move || {
            let result = ops
                .export_png(&root, &path)
                .map_err(|err| err.message)
                .and_then(|png| std::fs::write(&out, png).map_err(|err| err.to_string()));
            ops.publish(OpsDone::Png { out, result });
        });
    }

    /// 워커에서 `image_root` 의 첫 캔버스를 PNG 로 `out` 에 쓰고 [`OpsDone::Png`] 을 보낸다.
    /// `canvas.export_png` 처럼 `_outlink` 등 링크를 따라간다.
    pub fn request_canvas_png(
        &self,
        archive: Arc<wz_core::WzArchive>,
        archive_path: Option<PathBuf>,
        image_root: wz_core::image::Node,
        out: PathBuf,
    ) {
        let ops = self.clone();
        std::thread::spawn(move || {
            let result = wz_app::ops::export_png_in(
                &ops.engine,
                archive,
                &image_root,
                &image_root,
                archive_path.as_deref(),
                &Self::context(),
            )
            .map_err(|err| err.message)
            .and_then(|png| std::fs::write(&out, png.bytes).map_err(|err| err.to_string()));
            ops.publish(OpsDone::Png { out, result });
        });
    }

    /// 워커에서 `image_root` 의 애니메이션을 GIF(`as_gif`) 또는 APNG 로 `out` 에
    /// 쓰고 [`OpsDone::Anim`] 을 보낸다. 프레임은 `wz export-anim` 과 같은 `wz-app` 함수가 푼다
    /// (`_outlink` 픽셀은 `archive_path` 위 데이터 루트에서 찾는다).
    pub fn request_anim(
        &self,
        archive: Arc<wz_core::WzArchive>,
        archive_path: Option<PathBuf>,
        image_root: wz_core::image::Node,
        out: PathBuf,
        as_gif: bool,
    ) {
        let ops = self.clone();
        std::thread::spawn(move || {
            let result = wz_app::ops::anim_frames_in(
                &ops.engine,
                archive,
                &image_root,
                &image_root,
                archive_path.as_deref(),
                &Self::context(),
            )
            .map_err(|err| err.message)
            .and_then(|frames| encode_anim(&frames, as_gif))
            .and_then(|bytes| std::fs::write(&out, bytes).map_err(|err| err.to_string()));
            ops.publish(OpsDone::Anim { out, result });
        });
    }

    /// 끝난 일 하나. 없으면 `None`.
    pub fn try_recv(&self) -> Option<OpsDone> {
        self.done_rx.try_recv().ok()
    }
}

/// 프레임을 origin 에 맞춰 한 캔버스에 놓고 GIF 또는 APNG 로.
fn encode_anim(frames: &[wz_image::ExportFrame], as_gif: bool) -> Result<Vec<u8>, String> {
    if frames.is_empty() {
        return Err("애니메이션 프레임을 찾지 못했다".to_owned());
    }
    let (width, height, composed) = wz_image::compose_anim_frames(frames);
    let anim: Vec<wz_image::AnimFrame<'_>> = composed
        .iter()
        .zip(frames)
        .map(|(rgba, f)| wz_image::AnimFrame {
            width,
            height,
            rgba: rgba.as_slice(),
            delay_ms: f.delay_ms,
        })
        .collect();
    let encoded = if as_gif {
        wz_image::encode_gif_rgba8(width, height, &anim, 0)
    } else {
        wz_image::encode_apng_rgba8(width, height, &anim, 0)
    };
    encoded.map_err(|err| err.to_string())
}

/// `node.list` 의 `value_type` 을 트리 패널 표기로.
fn tree_kind(value_type: Option<&str>) -> &'static str {
    match value_type {
        Some("Canvas") => "canvas",
        Some("Property") => "prop",
        Some("Short" | "Int" | "Long" | "Uint" | "Float" | "Double" | "Bool") => "val",
        Some("String") => "str",
        Some("Vector") => "vec",
        Some("UOL") => "uol",
        _ => "node",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_types_map_to_tree_kinds() {
        assert_eq!(tree_kind(Some("Canvas")), "canvas");
        assert_eq!(tree_kind(Some("Property")), "prop");
        assert_eq!(tree_kind(Some("Int")), "val");
        assert_eq!(tree_kind(Some("String")), "str");
        assert_eq!(tree_kind(Some("UOL")), "uol");
        assert_eq!(tree_kind(Some("Sound")), "node");
        assert_eq!(tree_kind(None), "node");
    }

    /// 예전 트리 패널이 직접 파싱하던 방식. 바꾼 뒤에도 같은 목록이 나오는지 비교한다.
    fn legacy_children(node: &wz_core::image::Node) -> Vec<(String, String)> {
        use wz_core::image::ImageValue;
        let kind = |n: &wz_core::image::Node| match &n.value {
            Some(ImageValue::Png(_)) => "canvas",
            Some(ImageValue::Property(_)) => "prop",
            Some(
                ImageValue::Int(_)
                | ImageValue::Short(_)
                | ImageValue::Long(_)
                | ImageValue::Uint(_)
                | ImageValue::Float(_)
                | ImageValue::Double(_)
                | ImageValue::Bool(_),
            ) => "val",
            Some(ImageValue::Str(_)) => "str",
            Some(ImageValue::Vector(_)) => "vec",
            Some(ImageValue::Uol(_)) => "uol",
            _ => "node",
        };
        let mut out = Vec::new();
        if let Some(ImageValue::Property(p)) = &node.value {
            out.extend(
                p.children
                    .iter()
                    .map(|c| (c.name.to_string(), kind(c).to_owned())),
            );
        }
        out.extend(
            node.children
                .iter()
                .map(|c| (c.name.to_string(), kind(c).to_owned())),
        );
        out
    }

    #[test]
    fn tree_children_and_png_match_the_previous_direct_parse() {
        use wz_core::dirtree::node_type as nt;
        let dir = tempfile::tempdir().unwrap();
        let wz = dir.path().join("Props.wz");
        std::fs::write(&wz, corpus_builder::props_pkg1()).unwrap();
        let archive = wz_core::WzArchive::open(&wz).unwrap();
        let tree = archive.read_tree().unwrap();
        let ops = AppOps::default();
        let mut images = 0;
        let mut pngs = 0;
        for entry in &tree.root.entries {
            if entry.node_type != nt::IMAGE {
                continue;
            }
            let name = entry.name.as_deref().unwrap();
            let node = archive.parse_image_at(entry.offset.unwrap()).unwrap();
            let path = format!("/{name}");
            let children: Vec<(String, String)> = ops
                .children(&wz, &path)
                .unwrap()
                .into_iter()
                .map(|c| (c.name, c.kind))
                .collect();
            assert_eq!(children, legacy_children(&node), "{path}");
            if let Some(png) = node.first_canvas() {
                let (w, h, rgba) =
                    wz_image::decode_png_ref_to_rgba(&png, archive.source()).unwrap();
                assert_eq!(
                    ops.export_png(&wz, &path).unwrap(),
                    wz_image::encode_png_rgba8(w, h, &rgba),
                    "{path}"
                );
                pngs += 1;
            }
            images += 1;
        }
        assert!(images > 0 && pngs > 0, "합성 코퍼스에 이미지·캔버스가 없다");
    }

    #[test]
    fn workers_send_results_back() {
        let dir = tempfile::tempdir().unwrap();
        let wz = dir.path().join("Props.wz");
        std::fs::write(&wz, corpus_builder::props_pkg1()).unwrap();
        let ops = AppOps::default();
        let ctx = egui::Context::default();
        let woken = Arc::new(AtomicBool::new(false));
        let flag = woken.clone();
        ctx.set_request_repaint_callback(move |_| {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        ops.set_waker(&ctx);
        let expected = ops.children(&wz, "/canvas.img").unwrap();
        ops.request_children(wz.clone(), "/canvas.img".into());
        let out = dir.path().join("canvas.png");
        ops.request_png(wz.clone(), "/canvas.img".into(), out.clone());
        let mut got_children = None;
        let mut got_png = None;
        while got_children.is_none() || got_png.is_none() {
            match ops
                .done_rx
                .recv_timeout(std::time::Duration::from_secs(30))
                .unwrap()
            {
                OpsDone::Children { root, path, result } => {
                    assert_eq!(
                        (root.as_path(), path.as_str()),
                        (wz.as_path(), "/canvas.img")
                    );
                    got_children = Some(result.unwrap());
                }
                OpsDone::Png {
                    out: written,
                    result,
                } => {
                    assert_eq!(written, out);
                    result.unwrap();
                    got_png = Some(());
                }
                OpsDone::Anim { .. } => panic!("애니메이션은 요청하지 않았다"),
            }
        }
        assert_eq!(got_children.unwrap(), expected);
        // 입력이 없어도 결과가 오면 다시 그리게 했다(보낸 직후 깨우므로 잠깐 기다린다).
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !woken.load(std::sync::atomic::Ordering::SeqCst) {
            assert!(
                std::time::Instant::now() < deadline,
                "워커가 UI 를 깨우지 않았다"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(
            std::fs::read(&out).unwrap(),
            ops.export_png(&wz, "/canvas.img").unwrap()
        );
    }

    /// 파일 이름이 UTF-8 이 아니어도 열린다(경로를 JSON 문자열로 바꾸지 않는다).
    #[cfg(unix)]
    #[test]
    fn non_utf8_archive_paths_still_list() {
        use std::os::unix::ffi::OsStrExt;
        let dir = tempfile::tempdir().unwrap();
        let wz = dir
            .path()
            .join(std::ffi::OsStr::from_bytes(b"Props-\xff.wz"));
        std::fs::write(&wz, corpus_builder::props_pkg1()).unwrap();
        assert!(!AppOps::default()
            .children(&wz, "/canvas.img")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn missing_root_is_an_error_not_a_panic() {
        let ops = AppOps::default();
        let err = ops
            .children(Path::new("/definitely/not/here.wz"), "/a.img")
            .unwrap_err();
        assert_eq!(err.code, wz_app::ErrorCode::NotFound);
    }

    /// 인스펙터 저장(#52): 1x1 + `_outlink` 캔버스도 `_Canvas` 팩의 픽셀로 저장한다.
    #[test]
    fn inspector_saves_follow_outlink() {
        let dir = tempfile::tempdir().unwrap();
        let mob = dir.path().join("Data").join("Mob");
        std::fs::create_dir_all(mob.join("_Canvas")).unwrap();
        let (main, canvas) = corpus_builder::outlink_mob_pkg1();
        let pack = mob.join("Mob_000.wz");
        std::fs::write(&pack, main).unwrap();
        std::fs::write(mob.join("_Canvas").join("_Canvas_000.wz"), canvas).unwrap();
        let archive = Arc::new(wz_core::WzArchive::open(&pack).unwrap());
        let image = archive
            .parse_image_at(archive.find_entry_offset("0100100.img").unwrap())
            .unwrap();
        let move_node = image
            .object_children()
            .iter()
            .find(|c| c.name.as_ref() == "move")
            .unwrap()
            .clone();

        let ops = AppOps::default();
        let png_out = dir.path().join("canvas.png");
        ops.request_canvas_png(
            Arc::clone(&archive),
            Some(pack.clone()),
            move_node.clone(),
            png_out.clone(),
        );
        let gif_out = dir.path().join("move.gif");
        ops.request_anim(
            archive,
            Some(pack.clone()),
            move_node,
            gif_out.clone(),
            true,
        );
        let (mut png_done, mut gif_done) = (false, false);
        while !(png_done && gif_done) {
            match ops
                .done_rx
                .recv_timeout(std::time::Duration::from_secs(30))
                .unwrap()
            {
                OpsDone::Png { out, result } => {
                    assert_eq!(out, png_out);
                    result.unwrap();
                    png_done = true;
                }
                OpsDone::Anim { out, result } => {
                    assert_eq!(out, gif_out);
                    result.unwrap();
                    gif_done = true;
                }
                OpsDone::Children { .. } => panic!("자식 목록은 요청하지 않았다"),
            }
        }
        // `move/0` 은 `_Canvas` 의 3x2 캔버스다. 같은 함수로 데이터 루트에서 만든 PNG 와 같다.
        let expected = wz_app::ops::export_png(
            &Engine::default(),
            &dir.path().join("Data"),
            "Mob/0100100.img/move/0",
            &AppOps::context(),
        )
        .unwrap();
        assert_eq!((expected.width, expected.height), (3, 2));
        assert_eq!(std::fs::read(&png_out).unwrap(), expected.bytes);
        // GIF 는 origin 을 맞춘 3x3 캔버스다(논리 화면 크기는 헤더 6~9 바이트).
        let gif = std::fs::read(&gif_out).unwrap();
        assert_eq!(&gif[..3], b"GIF");
        assert_eq!(
            (
                u16::from_le_bytes([gif[6], gif[7]]),
                u16::from_le_bytes([gif[8], gif[9]])
            ),
            (3, 3)
        );
    }
}
