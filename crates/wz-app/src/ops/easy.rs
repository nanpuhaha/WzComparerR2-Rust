//! `archive.easy_compare` — 원본 `EasyComparer` 의 HTML 비교 보고서(#97).
//!
//! 에이전트용 구조화 비교는 `archive.diff` 가 맡는다. 이 연산은 사람이 볼 HTML 을 만든다.
//! 호출자가 고른 경로에 쓰지 않고 산출물로만 돌려준다(ADR-0007: MCP 에는 읽기 전용과 산출물
//! 디렉터리 쓰기만 나간다). 그래서 효과는 [`Effect::ReadOnly`] 이고, 데몬 호출이 실패하면 CLI 가
//! 프로세스 안에서 다시 돌려도 안전하다.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use wz_core::image::{PngRef, SoundRef};
use wz_core::WzArchive;
use wz_diff::{
    easy_compare_files, load_easy_file, AssetSide, AssetSink, Clock, EasyOptions, EasyReport,
};

use crate::{
    AppError, Artifact, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces,
};

/// `archive.easy_compare` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EasyCompareInput {
    /// 이전 버전 WZ 파일(단일 타입, `Character_000.wz` 등).
    pub old: String,
    /// 새 버전 WZ 파일.
    pub new: String,
    /// 바뀐 캔버스·사운드를 PNG·MP3 로 함께 낸다(원본 `-OutputPng`). 보고서가 `<타입>_files/`
    /// 아래 파일을 링크한다.
    #[serde(default)]
    pub output_png: bool,
    /// 더해진 이미지도 펼쳐 낸다(원본 `-OutputAddedImg`).
    #[serde(default)]
    pub output_added_img: bool,
    /// 빠진 이미지도 펼쳐 낸다(원본 `-OutputRemovedImg`).
    #[serde(default)]
    pub output_removed_img: bool,
    /// PNG 파일 이름을 노드 경로의 MD5 로 쓴다(원본 "PNG 파일명 해시").
    #[serde(default)]
    pub hash_png_file_name: bool,
    /// 바뀐 행에서 툴팁 ID 를 모을 종류(원본 "툴팁 출력", 예: `["all"]`, `["skill","mob"]`).
    /// 모은 ID 는 출력의 `tooltip_ids`.
    #[serde(default)]
    pub tooltips: Vec<super::TooltipKindName>,
    /// 툴팁 그림을 그릴 이전 버전 데이터 루트 폴더(`String`·`Skill`·`Mob`… 와 게임 폰트가 든 폴더).
    /// `new_root` 와 함께 주면 모은 ID 의 툴팁을 `<종류> 툴팁/` PNG 로 낸다(원본 `SaveTooltips`).
    // 스키마는 문자열(파일 경로 필드는 문자열이어야 데몬·MCP 가 경로를 바꾸고 검사한다).
    #[serde(default)]
    #[schemars(with = "String")]
    pub old_root: Option<String>,
    /// 툴팁 그림을 그릴 새 버전 데이터 루트 폴더.
    // 스키마는 문자열(파일 경로 필드는 문자열이어야 데몬·MCP 가 경로를 바꾸고 검사한다).
    #[serde(default)]
    #[schemars(with = "String")]
    pub new_root: Option<String>,
}

/// `old_root`·`new_root` 는 둘 다 주거나 둘 다 빼고, 주면 `tooltips` 도 있어야 한다.
///
/// # Errors
///
/// 하나만 주었거나 `tooltips` 없이 주면 `invalid_input`.
pub fn tooltip_roots<'a>(
    tooltips: &[super::TooltipKindName],
    old_root: Option<&'a str>,
    new_root: Option<&'a str>,
) -> Result<Option<super::TooltipRoots<'a>>, AppError> {
    match (old_root, new_root) {
        (None, None) => Ok(None),
        (Some(old), Some(new)) if !tooltips.is_empty() => Ok(Some(super::TooltipRoots {
            old: Path::new(old),
            new: Path::new(new),
        })),
        (Some(_), Some(_)) => Err(AppError::invalid_input(
            "old_root·new_root 는 툴팁 그림용이라 tooltips 와 함께 주어야 한다",
        )),
        _ => Err(AppError::invalid_input(
            "old_root 와 new_root 는 함께 주어야 한다",
        )),
    }
}

/// 보고서 옵션(원본 `EasyComparer` 의 이미지 산출 옵션).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EasyImageOptions {
    /// `-OutputPng`.
    pub output_png: bool,
    /// `-OutputAddedImg`.
    pub output_added_img: bool,
    /// `-OutputRemovedImg`.
    pub output_removed_img: bool,
    /// PNG 파일 이름 해시.
    pub hash_png_file_name: bool,
    /// 툴팁 ID 를 모을 종류(원본 `OutputTooltips`).
    pub tooltips: wz_diff::TooltipKinds,
}

/// 산출물로 돌려줄 때(MCP·데몬) 이미지·사운드 파일 상한. 넘으면 나머지는 쓰지 않고 센다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssetLimits {
    /// 파일 수.
    pub max_files: usize,
    /// 바이트 합.
    pub max_bytes: u64,
}

impl AssetLimits {
    /// `archive.easy_compare` 가 쓰는 상한: 1000개, 128 MiB.
    pub const ARTIFACTS: Self = Self {
        max_files: 1000,
        max_bytes: 128 << 20,
    };
}

/// 이미지·사운드 파일 집계.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct EasyAssetCounts {
    /// 쓴 파일 수.
    pub written: usize,
    /// 쓴 바이트 합.
    pub bytes: u64,
    /// 상한·취소로 쓰지 않은 파일 수. 보고서의 링크는 남는다.
    pub skipped: usize,
    /// 풀거나 쓰지 못한 파일 수(원본도 기록만 하고 넘어간다).
    pub failed: usize,
}

/// 타입 페이지 하나의 집계.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct EasyComparePage {
    /// WZ 타입(`Character` …).
    pub kind: String,
    /// 페이지 파일 이름(`Character.html`).
    pub file: String,
    /// 바뀐 노드 수.
    pub changed: usize,
    /// 더해진 노드 수.
    pub added: usize,
    /// 빠진 노드 수.
    pub removed: usize,
}

/// 보고서 파일 하나.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct EasyCompareFile {
    /// 파일 이름. 같은 폴더에 이 이름으로 두면 서로 링크된다.
    pub name: String,
    /// 내용.
    pub content: Artifact,
}

/// `archive.easy_compare` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct EasyCompareOutput {
    /// WZ 타입.
    pub kind: String,
    /// 새 파일 버전.
    pub new_version: i32,
    /// 이전 파일 버전.
    pub old_version: i32,
    /// 타입 페이지 집계.
    pub pages: Vec<EasyComparePage>,
    /// 이미지·사운드 파일 집계(`output_png` 를 켰을 때만 0 이 아니다).
    pub assets: EasyAssetCounts,
    /// 모은 툴팁 ID(`tooltips` 를 주었을 때).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip_ids: Option<super::EasyTooltipIds>,
    /// 툴팁 그림 집계(`old_root`·`new_root` 를 주었을 때). 그림은 `files` 의 `<종류> 툴팁/…`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip_images: Option<super::EasyTooltipImages>,
    /// `index.html`·`style.css`·타입 페이지, 그다음 이미지·사운드(`<타입>_files/…`, 이름순).
    /// 이름은 `/` 로 나눈 상대 경로라 같은 구조로 두면 서로 링크된다.
    pub files: Vec<EasyCompareFile>,
}

/// `archive.easy_compare`: 두 WZ 파일의 EasyComparer HTML 보고서.
#[derive(Debug)]
pub struct ArchiveEasyCompare;

impl Operation for ArchiveEasyCompare {
    const NAME: &'static str = "archive.easy_compare";
    const FILESYSTEM_FIELDS: &'static [&'static str] = &["old", "new", "old_root", "new_root"];
    type Input = EasyCompareInput;
    type Output = EasyCompareOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "두 WZ 파일의 EasyComparer HTML 보고서(index·style·타입 페이지, output_png 면 바뀐 캔버스 PNG·사운드도 산출물로). 구조화 차이는 archive.diff",
            effect: Effect::ReadOnly,
            cost: Cost::Heavy,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: EasyCompareInput,
        cx: &OpContext,
    ) -> Result<EasyCompareOutput, AppError> {
        let roots = tooltip_roots(
            &input.tooltips,
            input.old_root.as_deref(),
            input.new_root.as_deref(),
        )?;
        // 데이터 루트·폰트·`String` 은 비교하기 전에 확인한다.
        let tooltip_kinds = super::tooltip_kinds(&input.tooltips);
        let sides = roots
            .map(|roots| super::TooltipSides::open(engine, roots, &tooltip_kinds, cx))
            .transpose()?;
        let scratch = Scratch::new()?;
        // 보고서에 찍히는 시각은 두 입력 파일 중 늦은 수정 시각(UTC)이다. 같은 입력을 다시
        // 비교하면 같은 바이트·같은 산출물 이름이 나와, 큰 페이지가 파일 산출물로 저장될 때
        // 호출마다 새 파일이 쌓이지 않고 데몬 재실행과도 겹친다. CLI 는 지금 시각을 쓴다.
        let modified = [&input.old, &input.new]
            .iter()
            .filter_map(|path| std::fs::metadata(path).and_then(|m| m.modified()).ok())
            .max()
            .unwrap_or(std::time::UNIX_EPOCH);
        let images = EasyImageOptions {
            output_png: input.output_png,
            output_added_img: input.output_added_img,
            output_removed_img: input.output_removed_img,
            hash_png_file_name: input.hash_png_file_name,
            tooltips: tooltip_kinds,
        };
        let summary = easy_compare(
            Path::new(&input.old),
            Path::new(&input.new),
            &scratch.0,
            &wz_diff::FixedClock::at(modified),
            &images,
            Some(AssetLimits::ARTIFACTS),
            cx,
        )?;
        let tooltip_images = match (&sides, &summary.tooltip_ids) {
            (Some(sides), Some(ids)) => Some(super::save_tooltip_images(
                engine,
                sides,
                ids,
                &scratch.0,
                &summary
                    .pages
                    .iter()
                    .map(|page| page.file.as_str())
                    .collect::<Vec<_>>(),
                Some(super::TooltipBudget {
                    limits: AssetLimits::ARTIFACTS,
                    files: summary.assets.written,
                    bytes: summary.assets.bytes,
                }),
                cx,
            )?),
            _ => None,
        };
        let mut names = vec!["index.html".to_owned(), "style.css".to_owned()];
        names.extend(summary.pages.iter().map(|page| page.file.clone()));
        let mut assets = Vec::new();
        collect_files(&scratch.0, &scratch.0, &mut assets)?;
        assets.retain(|name| !names.contains(name));
        assets.sort();
        names.extend(assets);
        let files = names
            .into_iter()
            .map(|name| {
                cx.check_cancelled()?;
                let bytes = std::fs::read(scratch.0.join(&name))
                    .map_err(|err| AppError::internal(format!("{name}: {err}")))?;
                let (mime, ext) = mime_of(&name);
                Ok(EasyCompareFile {
                    content: cx.artifacts().store(&bytes, mime, ext)?,
                    name,
                })
            })
            .collect::<Result<Vec<_>, AppError>>()?;
        Ok(EasyCompareOutput {
            kind: summary.kind,
            new_version: summary.new_version,
            old_version: summary.old_version,
            pages: summary.pages,
            assets: summary.assets,
            tooltip_ids: summary.tooltip_ids,
            tooltip_images,
            files,
        })
    }
}

/// 산출물 MIME·확장자.
fn mime_of(name: &str) -> (&'static str, &'static str) {
    match name.rsplit_once('.').map(|(_, ext)| ext) {
        Some("css") => ("text/css", "css"),
        Some("png") => ("image/png", "png"),
        Some("mp3") => ("audio/mpeg", "mp3"),
        _ => ("text/html", "html"),
    }
}

/// `dir` 아래 파일을 `root` 기준 `/` 상대 경로로 모은다.
fn collect_files(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), AppError> {
    let entries = std::fs::read_dir(dir)
        .map_err(|err| AppError::internal(format!("{}: {err}", dir.display())))?;
    for entry in entries {
        let path = entry
            .map_err(|err| AppError::internal(format!("{}: {err}", dir.display())))?
            .path();
        if path.is_dir() {
            collect_files(root, &path, out)?;
        } else if let Ok(rel) = path.strip_prefix(root) {
            let parts: Vec<String> = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            out.push(parts.join("/"));
        }
    }
    Ok(())
}

/// 연산마다 쓰고 지우는 임시 폴더.
pub(super) struct Scratch(PathBuf);

impl Scratch {
    pub(super) fn path(&self) -> &Path {
        &self.0
    }

    pub(super) fn new() -> Result<Self, AppError> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "wz-easy-{}-{nanos}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&dir)
            .map_err(|err| AppError::internal(format!("{}: {err}", dir.display())))?;
        Ok(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// [`easy_compare`] 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EasySummary {
    /// WZ 타입.
    pub kind: String,
    /// 새 파일 버전.
    pub new_version: i32,
    /// 이전 파일 버전.
    pub old_version: i32,
    /// 타입 페이지 집계.
    pub pages: Vec<EasyComparePage>,
    /// 이미지·사운드 파일 집계.
    pub assets: EasyAssetCounts,
    /// 모은 툴팁 ID(`tooltips` 를 켰을 때).
    pub tooltip_ids: Option<super::EasyTooltipIds>,
}

/// 비교한 두 아카이브에서 캔버스·사운드를 풀어 보고서 폴더에 쓰는 [`AssetSink`].
/// [`easy_compare`] 와 GUI 비교 패널이 함께 쓴다.
pub struct EasyAssetWriter<'a> {
    new: WzArchive,
    old: WzArchive,
    limits: Option<AssetLimits>,
    counts: RefCell<EasyAssetCounts>,
    cancelled: &'a dyn Fn() -> bool,
}

impl std::fmt::Debug for EasyAssetWriter<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EasyAssetWriter")
            .field("limits", &self.limits)
            .field("counts", &self.counts)
            .finish_non_exhaustive()
    }
}

impl<'a> EasyAssetWriter<'a> {
    /// 비교에 쓴 두 WZ 파일을 다시 연다(캔버스 참조의 오프셋은 각 파일 기준이다). `limits` 가
    /// 있으면 그 수·크기까지만 쓰고, `cancelled` 가 참이면 남은 파일은 건너뛴다.
    ///
    /// # Errors
    ///
    /// 파일을 열지 못하면 `unsupported_format`.
    pub fn open(
        new: &Path,
        old: &Path,
        limits: Option<AssetLimits>,
        cancelled: &'a dyn Fn() -> bool,
    ) -> Result<Self, AppError> {
        let open = |path: &Path| {
            WzArchive::open(path).map_err(|err| {
                AppError::new(
                    crate::ErrorCode::UnsupportedFormat,
                    format!("{}: {err}", path.display()),
                )
            })
        };
        Ok(Self {
            new: open(new)?,
            old: open(old)?,
            limits,
            counts: RefCell::default(),
            cancelled,
        })
    }

    /// 지금까지의 집계.
    #[must_use]
    pub fn counts(&self) -> EasyAssetCounts {
        *self.counts.borrow()
    }

    fn archive(&self, side: AssetSide) -> &WzArchive {
        match side {
            AssetSide::New => &self.new,
            AssetSide::Old => &self.old,
        }
    }

    /// 상한·취소를 보고 `make` 로 만든 바이트를 `path` 에 쓴다.
    fn write(&self, path: &Path, make: impl FnOnce() -> Option<Vec<u8>>) {
        let mut counts = self.counts.borrow_mut();
        let full = self
            .limits
            .is_some_and(|limits| counts.written >= limits.max_files);
        if full || (self.cancelled)() {
            counts.skipped += 1;
            return;
        }
        let Some(bytes) = make() else {
            counts.failed += 1;
            return;
        };
        let len = bytes.len() as u64;
        if self
            .limits
            .is_some_and(|limits| counts.bytes + len > limits.max_bytes)
        {
            counts.skipped += 1;
            return;
        }
        if std::fs::write(path, &bytes).is_err() {
            counts.failed += 1;
            return;
        }
        counts.written += 1;
        counts.bytes += len;
    }
}

impl AssetSink for EasyAssetWriter<'_> {
    fn save_png(&self, path: &Path, side: AssetSide, png: &PngRef) {
        let source = self.archive(side).source();
        self.write(path, || {
            let (width, height, rgba) = wz_image::decode_png_ref_to_rgba(png, source).ok()?;
            Some(wz_image::encode_png_rgba8(width, height, &rgba))
        });
    }

    fn save_sound(&self, path: &Path, side: AssetSide, sound: &SoundRef) {
        let source = self.archive(side).source();
        self.write(path, || {
            wz_core::extract_sound(source, sound)
                .ok()
                .map(|extracted| extracted.bytes)
        });
    }
}

/// 분할 팩 배치에서 WZ 파일의 논리 경로 위쪽. `Data/Map/Map/Map1/Map1_000.wz` 는 `Map1` 폴더 안의
/// `Map1` 팩이고, 그 위 `Map`(가운데, 팩이 없어도 타입 이름이고 위에 팩 폴더가 있음)·`Map`(자기 팩
/// `Map_000.wz`)을 지나 `["Map", "Map"]` 이다. 데이터 루트에서 멈춘다. 파일 이름과 폴더 이름이 다르면
/// (예전 배치 `Map.wz`, 따로 떼어 둔 파일) 비어 있다.
fn wz_parent(file: &Path) -> Vec<String> {
    let Some(stem) = file.file_stem().and_then(|s| s.to_str()) else {
        return Vec::new();
    };
    let own = pack_name(stem).unwrap_or(stem);
    let Some(mut dir) = file.parent() else {
        return Vec::new();
    };
    if !dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(own))
    {
        return Vec::new();
    }
    let mut parent = Vec::new();
    while let Some(up) = dir.parent() {
        let Some(name) = up.file_name().and_then(|n| n.to_str()) else {
            break;
        };
        // 자기 팩이 있으면 팩 폴더다. 팩이 없는 폴더는 WZ 타입 이름이고 바로 위 폴더에 자기 팩이
        // 있을 때만 지난다(`Data/Map/Map/Map1` 의 가운데 `Map`). 데이터 루트 위쪽 폴더가 우연히
        // 타입 이름(`백업/String/Map/Map1`)이어도 거기서 멈춘다.
        let between_packs = || {
            wz_diff::easy_compare::wz_type_name(name).is_some()
                && up.parent().is_some_and(|above| {
                    above
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|above_name| has_pack(above, above_name))
                })
        };
        if !has_pack(up, name) && !between_packs() {
            break;
        }
        // 타입 이름 조각은 표기를 맞춘다(`map` → `Map`). 원본 정규식이 대소문자를 구분한다.
        parent.push(wz_diff::easy_compare::canonical_wz_type_segment(name).into_owned());
        dir = up;
    }
    parent.reverse();
    parent
}

/// `Map1_000` → `Map1`. 번호가 없으면 `None`.
fn pack_name(stem: &str) -> Option<&str> {
    let (name, number) = stem.rsplit_once('_')?;
    (!name.is_empty() && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
        .then_some(name)
}

/// 폴더에 자기 이름의 팩(`<이름>.wz` 또는 `<이름>_NNN.wz`, 대소문자 무시)이 있는지.
fn has_pack(dir: &Path, name: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.filter_map(Result::ok).any(|entry| {
        let path = entry.path();
        let wz = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("wz"));
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        wz && path.is_file()
            && (stem.eq_ignore_ascii_case(name)
                || pack_name(stem).is_some_and(|pack| pack.eq_ignore_ascii_case(name)))
    })
}

/// `wz easy-compare` 와 `archive.easy_compare` 가 함께 쓰는 비교. `out` 폴더에 `index.html`·
/// `style.css`·`<타입>.html` 을 쓴다(원본 `EasyCompareWzFiles` 의 비-Base 경로). `images` 의
/// `output_png` 가 켜지면 바뀐 캔버스·사운드를 `<타입>_files/` 에 PNG·MP3 로 쓰고, `limits` 가 있으면
/// 그 수·크기까지만 쓴다(원본 `OutputNodeValue`).
///
/// # Errors
///
/// 파일을 읽지 못하면 `not_found`·`unsupported_format` 등, `Base` WZ 면 `invalid_input`, 보고서를
/// 쓰지 못하면 `internal`, 취소되면 `cancelled`.
pub fn easy_compare(
    old: &Path,
    new: &Path,
    out: &Path,
    clock: &dyn Clock,
    images: &EasyImageOptions,
    limits: Option<AssetLimits>,
    cx: &OpContext,
) -> Result<EasySummary, AppError> {
    let load = |path: &Path| {
        if !path.is_file() {
            return Err(AppError::not_found(format!(
                "WZ 파일이 없다: {}",
                path.display()
            )));
        }
        load_easy_file(path).map_err(|err| {
            AppError::new(
                crate::ErrorCode::UnsupportedFormat,
                format!("{}: {err}", path.display()),
            )
        })
    };
    let (old_file, old_version) = load(old)?;
    cx.check_cancelled()?;
    let (new_file, new_version) = load(new)?;
    cx.check_cancelled()?;
    if new_file.kind == "Base" || old_file.kind == "Base" {
        return Err(AppError::invalid_input(
            "Base WZ 의 하위 파일 분할 비교는 아직 옮기지 않았다. 단일 타입 WZ(Character_000.wz 등)를 주어야 한다",
        ));
    }
    let opts = EasyOptions {
        output_png: images.output_png,
        output_added_img: images.output_added_img,
        output_removed_img: images.output_removed_img,
        hash_png_file_name: images.hash_png_file_name,
        tooltips: images.tooltips.any().then(|| wz_diff::TooltipOptions {
            kinds: images.tooltips,
            unity_languages: None,
            wz_parents: wz_diff::NewOld {
                new: wz_parent(new),
                old: wz_parent(old),
            },
        }),
        ..EasyOptions::default()
    };
    let cancelled = || cx.is_cancelled();
    let sink = if images.output_png {
        Some(EasyAssetWriter::open(new, old, limits, &cancelled)?)
    } else {
        None
    };
    let mut report = EasyReport::default();
    easy_compare_files(
        &new_file,
        &old_file,
        out,
        &mut report,
        &opts,
        clock,
        sink.as_ref().map(|s| s as &dyn AssetSink),
    )
    .map_err(|err| AppError::internal(err.to_string()))?;
    cx.check_cancelled()?;
    std::fs::write(
        out.join("index.html"),
        report.index_document(new_version, old_version).as_bytes(),
    )
    .map_err(|err| AppError::internal(format!("index.html: {err}")))?;
    Ok(EasySummary {
        kind: new_file.kind.clone(),
        new_version,
        old_version,
        pages: report
            .pages
            .iter()
            .map(|page| EasyComparePage {
                kind: page.kind.clone(),
                file: page
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                changed: page.changed,
                added: page.added,
                removed: page.removed,
            })
            .collect(),
        assets: sink.map(|s| s.counts()).unwrap_or_default(),
        tooltip_ids: images
            .tooltips
            .any()
            .then(|| super::EasyTooltipIds::from(report.tooltip_ids)),
    })
}

#[cfg(test)]
mod tests {
    use super::wz_parent;

    #[test]
    fn nested_split_packs_get_their_logical_parent() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("Data");
        for rel in [
            "Map/Map_000.wz",
            "Map/Map/Map_000.wz",
            "Map/Map/Map1/Map1_000.wz",
            "String/String_000.wz",
            "Loose/Mob_000.wz",
        ] {
            let path = data.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"").unwrap();
        }
        assert_eq!(
            wz_parent(&data.join("Map/Map/Map1/Map1_000.wz")),
            ["Map", "Map"]
        );
        assert_eq!(wz_parent(&data.join("Map/Map/Map_000.wz")), ["Map"]);
        assert!(wz_parent(&data.join("String/String_000.wz")).is_empty());
        assert!(wz_parent(&data.join("Loose/Mob_000.wz")).is_empty());

        // 가운데 `Map/Map` 폴더에 자기 팩이 없어도 타입 이름이고 위 `Map` 에 팩이 있으면 지난다
        // (`map_minimap_cli` 배치).
        let other = dir.path().join("Other");
        let touch = |rel: &str| {
            let file = other.join(rel);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, b"").unwrap();
            file
        };
        touch("Map/Map_000.wz");
        assert_eq!(
            wz_parent(&touch("Map/Map/Map1/Map1_000.wz")),
            ["Map", "Map"]
        );
        touch("Character/Character_000.wz");
        assert_eq!(
            wz_parent(&touch("Character/Weapon/Weapon_000.wz")),
            ["Character"]
        );
        // 팩 없는 타입 이름 폴더가 겹치면(데이터 루트 위의 백업 폴더 `String`) 올라가지 않는다.
        assert!(wz_parent(&touch("String/Map/Map1/Map1_000.wz")).is_empty());

        // 소문자 배치도 같은 논리 경로(표기는 원본 정규식에 맞춘다).
        let lower = dir.path().join("lower");
        for rel in ["map/map_000.wz", "map/map/map1/map1_000.wz"] {
            let path = lower.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"").unwrap();
        }
        assert_eq!(
            wz_parent(&lower.join("map/map/map1/map1_000.wz")),
            ["Map", "Map"]
        );
    }
}
