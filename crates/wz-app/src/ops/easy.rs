//! `archive.easy_compare` — 원본 `EasyComparer` 의 HTML 비교 보고서(#97).
//!
//! 에이전트용 구조화 비교는 `archive.diff` 가 맡는다. 이 연산은 사람이 볼 HTML 을 만든다.
//! 호출자가 고른 경로에 쓰지 않고 산출물로만 돌려준다(ADR-0007: MCP 에는 읽기 전용과 산출물
//! 디렉터리 쓰기만 나간다). 그래서 효과는 [`Effect::ReadOnly`] 이고, 데몬 호출이 실패하면 CLI 가
//! 프로세스 안에서 다시 돌려도 안전하다.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use wz_diff::{easy_compare_files, load_easy_file, Clock, EasyOptions, EasyReport};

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
    /// `index.html`·`style.css`·타입 페이지.
    pub files: Vec<EasyCompareFile>,
}

/// `archive.easy_compare`: 두 WZ 파일의 EasyComparer HTML 보고서.
#[derive(Debug)]
pub struct ArchiveEasyCompare;

impl Operation for ArchiveEasyCompare {
    const NAME: &'static str = "archive.easy_compare";
    type Input = EasyCompareInput;
    type Output = EasyCompareOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "두 WZ 파일의 EasyComparer HTML 보고서(index·style·타입 페이지를 산출물로). 구조화 차이는 archive.diff",
            effect: Effect::ReadOnly,
            cost: Cost::Heavy,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        _engine: &Engine,
        input: EasyCompareInput,
        cx: &OpContext,
    ) -> Result<EasyCompareOutput, AppError> {
        let scratch = Scratch::new()?;
        // 보고서에 찍히는 시각은 두 입력 파일 중 늦은 수정 시각(UTC)이다. 같은 입력을 다시
        // 비교하면 같은 바이트·같은 산출물 이름이 나와, 큰 페이지가 파일 산출물로 저장될 때
        // 호출마다 새 파일이 쌓이지 않고 데몬 재실행과도 겹친다. CLI 는 지금 시각을 쓴다.
        let modified = [&input.old, &input.new]
            .iter()
            .filter_map(|path| std::fs::metadata(path).and_then(|m| m.modified()).ok())
            .max()
            .unwrap_or(std::time::UNIX_EPOCH);
        let summary = easy_compare(
            Path::new(&input.old),
            Path::new(&input.new),
            &scratch.0,
            &wz_diff::FixedClock::at(modified),
            cx,
        )?;
        let mut names = vec!["index.html".to_owned(), "style.css".to_owned()];
        names.extend(summary.pages.iter().map(|page| page.file.clone()));
        let files = names
            .into_iter()
            .map(|name| {
                let bytes = std::fs::read(scratch.0.join(&name))
                    .map_err(|err| AppError::internal(format!("{name}: {err}")))?;
                let (mime, ext) = if name.ends_with(".css") {
                    ("text/css", "css")
                } else {
                    ("text/html", "html")
                };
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
            files,
        })
    }
}

/// 연산마다 쓰고 지우는 임시 폴더.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self, AppError> {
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
}

/// `wz easy-compare` 와 `archive.easy_compare` 가 함께 쓰는 비교. `out` 폴더에 `index.html`·
/// `style.css`·`<타입>.html` 을 쓴다(원본 `EasyCompareWzFiles` 의 비-Base 경로, PNG·MP3 산출 없음).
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
        output_png: false,
        output_added_img: false,
        output_removed_img: false,
        ..EasyOptions::default()
    };
    let mut report = EasyReport::default();
    easy_compare_files(&new_file, &old_file, out, &mut report, &opts, clock, None)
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
    })
}
