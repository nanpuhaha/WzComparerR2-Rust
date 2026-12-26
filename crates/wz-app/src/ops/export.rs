//! `node.export_xml`·`sound.export` — 노드를 파일 형식으로 내보낸다(#64).

use serde::{Deserialize, Serialize};
use wz_core::image::{ImageValue, Node};

use crate::workspace::{self, ImageRef, Located, Workspace};
use crate::{
    AppError, Artifact, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces,
};

/// 이미지 루트는 이름이 비어 있을 수 있어 경로의 마지막 조각(`01000000.img`)을 이름으로 쓴다
/// (`wz export-xml` 과 같다).
fn located_node(at: Located, path: &str) -> Result<(ImageRef, Node), AppError> {
    match at {
        Located::Dir(_) => Err(AppError::invalid_input(format!(
            "디렉터리는 내보낼 수 없다. 이미지나 그 안 노드를 준다: {path}"
        ))),
        Located::Image(image) => {
            let mut node = workspace::parse(&image)?;
            if node.name.is_empty() {
                let name = workspace::split_path(path)?.last().copied().unwrap_or("");
                node.name = name.into();
            }
            Ok((image, node))
        }
        Located::Node { image, node } => Ok((image, node)),
        Located::Unity(_) => Err(super::unity_ws::unsupported("이 마디의 내보내기", path)),
    }
}

/// `node.export_xml` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportXmlInput {
    /// 데이터 루트 폴더 또는 WZ 파일.
    pub root: String,
    /// 이미지나 그 안 노드의 가상 경로(`Mob/0100000.img`, `Mob/0100000.img/stand`). Classic World
    /// (Unity) 폴더면 WZJS 이미지나 그 안 마디(캔버스 픽셀은 넣지 못한다).
    pub path: String,
    /// 캔버스 픽셀을 PNG Base64 로 넣는다(기본 false).
    #[serde(default)]
    pub include_png: bool,
}

/// `node.export_xml` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ExportXmlOutput {
    /// 정규화된 경로.
    pub path: String,
    /// XML 바이트 수.
    pub bytes: usize,
    /// WzComparerR2 XML(UTF-8). 작으면 응답 안에, 크면 산출물 디렉터리의 파일로.
    pub xml: Artifact,
}

/// `node.export_xml`: 이미지나 노드를 WzComparerR2 XML 로.
#[derive(Debug)]
pub struct NodeExportXml;

/// `node.export_xml` 과 `wz export-xml` 이 함께 쓰는 변환.
///
/// # Errors
///
/// 경로가 없거나 디렉터리면, 이미지를 읽지 못하거나 취소되면 [`AppError`].
pub fn export_xml(
    engine: &Engine,
    root: &std::path::Path,
    path: &str,
    include_png: bool,
    cx: &OpContext,
) -> Result<String, AppError> {
    let at = Workspace::open(root)?.resolve(engine, path, cx)?;
    // Classic World(Unity): WZJS 이미지·마디를 WZ 노드로 옮겨 같은 XML 로. 그림은 스프라이트시트에
    // 있어 캔버스 픽셀(`include_png`)은 넣지 못한다.
    if let Located::Unity(unity) = &at {
        if include_png {
            return Err(super::unity_ws::unsupported(
                "PNG 를 넣은 XML 내보내기",
                path,
            ));
        }
        let Some((node, _)) = super::unity_ws::wzjs_subtree(unity)? else {
            return Err(super::unity_ws::unsupported("이 마디의 XML 내보내기", path));
        };
        cx.check_cancelled()?;
        return Ok(wz_image::export_node_to_xml(&node, None));
    }
    let (image, node) = located_node(at, path)?;
    cx.check_cancelled()?;
    let xml = wz_image::export_node_to_xml(&node, include_png.then_some(image.archive.source()));
    // 변환(특히 PNG 포함)은 오래 걸릴 수 있다. 그사이 취소됐으면 산출물을 쓰지 않는다.
    cx.check_cancelled()?;
    Ok(xml)
}

impl Operation for NodeExportXml {
    const NAME: &'static str = "node.export_xml";
    type Input = ExportXmlInput;
    type Output = ExportXmlOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "이미지나 노드를 WzComparerR2 XML 로(작으면 응답 안, 크면 산출물 파일)",
            effect: Effect::ReadOnly,
            cost: Cost::Seconds,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: ExportXmlInput,
        cx: &OpContext,
    ) -> Result<ExportXmlOutput, AppError> {
        let xml = export_xml(
            engine,
            input.root.as_ref(),
            &input.path,
            input.include_png,
            cx,
        )?;
        let artifact = cx
            .artifacts()
            .store(xml.as_bytes(), "application/xml", "xml")?;
        Ok(ExportXmlOutput {
            path: workspace::split_path(&input.path)?.join("/"),
            bytes: xml.len(),
            xml: artifact,
        })
    }
}

/// `sound.export` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportSoundInput {
    /// 데이터 루트 폴더 또는 WZ 파일.
    pub root: String,
    /// `Sound_DX8` 노드의 가상 경로(`Sound/Bgm00.img/DragonDream`). Classic World(Unity) 폴더면
    /// 소리 조각 경로(Ogg Vorbis 로 내보낸다).
    pub path: String,
}

/// `sound.export` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ExportSoundOutput {
    /// 정규화된 경로.
    pub path: String,
    /// 코덱: `pcm`(WAV 로 감싼다), `mp3`, `binary`(알 수 없는 원본 바이트), `ogg`(Classic World).
    pub codec: String,
    /// 파일 확장자(`wav`, `mp3`, `bin`, `ogg`).
    pub extension: String,
    /// 길이(밀리초, WZ 에 적힌 값).
    pub duration_ms: i32,
    /// WZ 에 적힌 데이터 길이(바이트). WAV 는 머리를 붙이므로 파일 크기와 다르다.
    pub data_len: u32,
    /// `WAVEFORMATEX`(있을 때).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<SoundFormat>,
    /// 소리 파일. 작으면 응답 안에, 크면 산출물 디렉터리의 파일로.
    pub sound: Artifact,
}

/// `WAVEFORMATEX` 의 고정 필드.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SoundFormat {
    /// 형식 번호(1 PCM, 0x55 MP3).
    pub format_tag: u16,
    /// 채널 수.
    pub channels: u16,
    /// 초당 표본 수.
    pub samples_per_sec: u32,
    /// 초당 평균 바이트 수.
    pub avg_bytes_per_sec: u32,
    /// 블록 정렬(바이트).
    pub block_align: u16,
    /// 표본당 비트 수.
    pub bits_per_sample: u16,
    /// 확장 필드 길이(`cbSize`).
    pub cb_size: u16,
}

impl From<&wz_core::WaveFormat> for SoundFormat {
    fn from(f: &wz_core::WaveFormat) -> Self {
        Self {
            format_tag: f.format_tag,
            channels: f.channels,
            samples_per_sec: f.samples_per_sec,
            avg_bytes_per_sec: f.avg_bytes_per_sec,
            block_align: f.block_align,
            bits_per_sample: f.bits_per_sample,
            cb_size: f.cb_size,
        }
    }
}

/// [`export_sound`] 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundFile {
    /// 코덱.
    pub codec: wz_core::SoundCodec,
    /// `WAVEFORMATEX`(있을 때).
    pub format: Option<wz_core::WaveFormat>,
    /// 확장자.
    pub extension: &'static str,
    /// 길이(밀리초).
    pub duration_ms: i32,
    /// WZ 에 적힌 데이터 길이.
    pub data_len: u32,
    /// 파일 바이트.
    pub bytes: Vec<u8>,
}

/// `sound.export` 와 `wz sound` 가 함께 쓰는 추출.
///
/// # Errors
///
/// 경로가 없거나 `Sound_DX8` 노드가 아니면, 데이터를 읽지 못하거나 취소되면 [`AppError`].
pub fn export_sound(
    engine: &Engine,
    root: &std::path::Path,
    path: &str,
    cx: &OpContext,
) -> Result<SoundFile, AppError> {
    let at = Workspace::open(root)?.resolve(engine, path, cx)?;
    // Classic World(Unity) 소리 조각은 FSB5 를 Ogg Vorbis 로 다시 싼다(`unity.sound` 와 같다).
    if let Located::Unity(unity) = &at {
        if unity.item.as_ref().map(|i| i.kind.as_str()) != Some("sound") {
            return Err(AppError::invalid_input(format!(
                "소리 조각이 아니다: {path}"
            )));
        }
        cx.check_cancelled()?;
        let ogg = super::unity_ogg(&unity.source, &unity.path)?;
        cx.check_cancelled()?;
        return Ok(SoundFile {
            codec: wz_core::SoundCodec::Ogg,
            format: None,
            extension: "ogg",
            duration_ms: ogg.duration_ms,
            data_len: u32::try_from(ogg.bytes.len()).unwrap_or(u32::MAX),
            bytes: ogg.bytes,
        });
    }
    let (image, node) = located_node(at, path)?;
    let Some(ImageValue::Sound(sound)) = &node.value else {
        return Err(AppError::invalid_input(format!(
            "Sound_DX8 노드가 아니다: {path}"
        )));
    };
    cx.check_cancelled()?;
    let extracted = wz_core::extract_sound(image.archive.source(), sound)?;
    cx.check_cancelled()?;
    Ok(SoundFile {
        codec: extracted.codec,
        format: extracted.format,
        extension: extracted.extension,
        duration_ms: sound.duration,
        data_len: sound.data_len,
        bytes: extracted.bytes,
    })
}

impl SoundFile {
    /// 코덱 이름(`pcm`, `mp3`, `binary`).
    #[must_use]
    pub fn codec_name(&self) -> &'static str {
        match self.codec {
            wz_core::SoundCodec::Pcm => "pcm",
            wz_core::SoundCodec::Mp3 => "mp3",
            wz_core::SoundCodec::Binary => "binary",
            wz_core::SoundCodec::Ogg => "ogg",
        }
    }
}

fn sound_mime(extension: &str) -> &'static str {
    match extension {
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        _ => "application/octet-stream",
    }
}

/// `sound.export`: `Sound_DX8` 를 재생할 수 있는 파일(WAV·MP3)로.
#[derive(Debug)]
pub struct SoundExport;

impl Operation for SoundExport {
    const NAME: &'static str = "sound.export";
    type Input = ExportSoundInput;
    type Output = ExportSoundOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "Sound_DX8 노드(Classic World 는 소리 조각)를 WAV·MP3·Ogg 파일로(작으면 Base64, 크면 산출물 파일)",
            effect: Effect::ReadOnly,
            cost: Cost::Seconds,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: ExportSoundInput,
        cx: &OpContext,
    ) -> Result<ExportSoundOutput, AppError> {
        let file = export_sound(engine, input.root.as_ref(), &input.path, cx)?;
        let sound =
            cx.artifacts()
                .store(&file.bytes, sound_mime(file.extension), file.extension)?;
        Ok(ExportSoundOutput {
            path: workspace::split_path(&input.path)?.join("/"),
            codec: file.codec_name().to_owned(),
            extension: file.extension.to_owned(),
            duration_ms: file.duration_ms,
            data_len: file.data_len,
            format: file.format.as_ref().map(SoundFormat::from),
            sound,
        })
    }
}
