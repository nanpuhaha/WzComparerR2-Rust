//! `canvas.export_png` — 캔버스 노드를 PNG 로.

use serde::{Deserialize, Serialize};

use crate::workspace::{self, Located, Workspace};
use crate::{
    AppError, Artifact, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces,
};

/// `canvas.export_png` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportPngInput {
    /// 데이터 루트 폴더 또는 WZ 파일.
    pub root: String,
    /// 캔버스 노드의 가상 경로(`Item/Consume/0200.img/02000000/info/icon`). 캔버스가 아닌 노드면
    /// 그 아래 처음 나오는 캔버스를 쓴다(`wz export-png` 와 같다).
    pub path: String,
}

/// `canvas.export_png` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ExportPngOutput {
    /// 정규화된 경로.
    pub path: String,
    /// 너비(픽셀).
    pub width: u32,
    /// 높이(픽셀).
    pub height: u32,
    /// PNG. 작으면 응답 안에, 크면 산출물 디렉터리의 파일로.
    pub png: Artifact,
}

/// `canvas.export_png`: 캔버스를 RGBA PNG 로 풀어 산출물로 돌려준다.
#[derive(Debug)]
pub struct CanvasExportPng;

impl Operation for CanvasExportPng {
    const NAME: &'static str = "canvas.export_png";
    type Input = ExportPngInput;
    type Output = ExportPngOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "가상 경로의 캔버스를 PNG 로(작으면 Base64, 크면 산출물 파일)",
            effect: Effect::ReadOnly,
            cost: Cost::Seconds,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: ExportPngInput,
        cx: &OpContext,
    ) -> Result<ExportPngOutput, AppError> {
        let ws = Workspace::open(input.root.as_ref())?;
        let at = ws.resolve(engine, &input.path, cx)?;
        let (image, png_ref) = match &at {
            Located::Dir(_) => {
                return Err(AppError::invalid_input(format!(
                    "디렉터리에는 캔버스가 없다: {}",
                    input.path
                )))
            }
            Located::Image(image) => (image, workspace::parse(image)?.first_canvas()),
            Located::Node { image, node } => (image, node.first_canvas()),
        };
        let png_ref = png_ref.ok_or_else(|| {
            AppError::invalid_input(format!("캔버스가 없는 노드다: {}", input.path))
        })?;
        cx.check_cancelled()?;
        let (width, height, rgba) =
            wz_image::decode_png_ref_to_rgba(&png_ref, image.archive.source())
                .map_err(AppError::from)?;
        cx.check_cancelled()?;
        let bytes = wz_image::encode_png_rgba8(width, height, &rgba);
        let png = cx.artifacts().store(&bytes, "image/png", "png")?;
        Ok(ExportPngOutput {
            path: workspace::split_path(&input.path)?.join("/"),
            width,
            height,
            png,
        })
    }
}
