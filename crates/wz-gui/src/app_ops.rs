// wz-gui — `wz-app` 연산 다리 (#62, ADR-0007).
//
// GUI 는 CLI·MCP·데몬과 같은 연산을 프로세스 안에서 부른다. 같은 코드가 답하므로 화면에 보이는
// 자식 목록·PNG 가 `wz call node.list`·`wz export-png` 와 어긋나지 않는다. GUI 는 데몬에 의존하지
// 않는다(데몬이 없어도, 다른 빌드의 데몬이 떠 있어도 그대로 동작한다).

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Value};
use wz_app::{AppError, ArtifactPolicy, Engine, OpContext, Registry};

/// GUI 가 들고 있는 연산 엔진. 열린 아카이브 캐시를 호출끼리 나눈다.
#[derive(Debug, Default, Clone)]
pub struct AppOps {
    engine: Arc<Engine>,
}

/// `node.list` 응답 가운데 GUI 가 쓰는 부분.
#[derive(Debug, Deserialize)]
struct ListPage {
    children: Vec<ListChild>,
    #[serde(default)]
    next_cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ListChild {
    name: String,
    #[serde(default)]
    value_type: Option<String>,
}

/// 한 번에 받는 자식 수(`node.list` 상한).
const PAGE: usize = 5000;

impl AppOps {
    fn context() -> OpContext {
        // GUI 는 산출물을 응답 안 바이트로만 쓰지 않으므로 상한을 넘으면 임시 디렉터리에 쓴다.
        OpContext::new(
            Arc::new(AtomicBool::new(false)),
            ArtifactPolicy::new(std::env::temp_dir().join("wzcr-gui-artifacts")),
        )
    }

    /// 이름과 JSON 입력으로 연산을 부른다(`wz call` 과 같은 경로).
    pub fn call(&self, op: &str, input: Value) -> Result<Value, AppError> {
        Registry::builtin().dispatch(&self.engine, op, input, &Self::context())
    }

    /// `root`(WZ 파일이나 데이터 루트)의 가상 경로 `path` 아래 자식을 `(이름, 트리 종류)` 로.
    /// 종류는 트리 패널의 표기(`canvas`, `prop`, `val`, …)다.
    pub fn children(&self, root: &Path, path: &str) -> Result<Vec<(String, String)>, AppError> {
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let mut input = json!({
                "root": root.to_string_lossy(),
                "path": path.trim_start_matches('/'),
                "limit": PAGE,
            });
            if let Some(cursor) = &cursor {
                input["cursor"] = json!(cursor);
            }
            let page: ListPage =
                serde_json::from_value(self.call("node.list", input)?).map_err(|err| {
                    AppError::internal(format!("node.list 응답을 읽지 못했다: {err}"))
                })?;
            out.extend(
                page.children
                    .into_iter()
                    .map(|c| (c.name, tree_kind(c.value_type.as_deref()).to_owned())),
            );
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => return Ok(out),
            }
        }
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
            assert_eq!(
                ops.children(&wz, &path).unwrap(),
                legacy_children(&node),
                "{path}"
            );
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
    fn missing_root_is_an_error_not_a_panic() {
        let ops = AppOps::default();
        let err = ops
            .children(Path::new("/definitely/not/here.wz"), "/a.img")
            .unwrap_err();
        assert_eq!(err.code, wz_app::ErrorCode::NotFound);
    }
}
