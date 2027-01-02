//! `archive.diff` — 두 WZ 파일(또는 그 안 이미지 하나씩)의 차이.

use serde::{Deserialize, Serialize};
use wz_diff::{DiffEngine, DiffItem, DiffType, PngByteSources, PngComparison};

use crate::{AppError, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces};

const DEFAULT_LIMIT: usize = 500;
const MAX_LIMIT: usize = 5000;

fn default_limit() -> usize {
    DEFAULT_LIMIT
}

/// 캔버스를 같다고 볼 기준(원본 `WzFileComparer.PngComparison`).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PngMode {
    /// 너비·높이.
    Size,
    /// 너비·높이·데이터 길이(원본 기본값).
    #[default]
    SizeAndData,
    /// 너비·높이·포맷·배율이 같을 때 압축을 푼 픽셀 바이트까지.
    Pixel,
}

impl From<PngMode> for PngComparison {
    fn from(mode: PngMode) -> Self {
        match mode {
            PngMode::Size => Self::SizeOnly,
            PngMode::SizeAndData => Self::SizeAndDataLength,
            PngMode::Pixel => Self::Pixel,
        }
    }
}

/// `archive.diff` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DiffInput {
    /// 이전 버전 WZ 파일.
    pub old: String,
    /// 새 버전 WZ 파일.
    pub new: String,
    /// 이전 파일 안 이미지 오프셋. 주면 이미지 하나끼리 비교한다(`new_offset` 이 없으면 같은 값).
    #[serde(default)]
    pub old_offset: Option<u64>,
    /// 새 파일 안 이미지 오프셋(`old_offset` 이 없으면 같은 값).
    #[serde(default)]
    pub new_offset: Option<u64>,
    /// 캔버스 비교 기준(기본 `size_and_data`).
    #[serde(default)]
    pub png_comparison: PngMode,
    /// 한 번에 돌려줄 차이 수(1~5000, 기본 500).
    #[serde(default = "default_limit")]
    #[schemars(range(min = 1, max = 5000))]
    pub limit: usize,
    /// 이전 응답의 `next_cursor`.
    #[serde(default)]
    pub cursor: Option<String>,
    /// 차이를 한 번에 모두 돌려준다(쪽마다 전체를 다시 비교하지 않는다). `limit` 으로 자르지
    /// 않지만 준 값은 이때도 범위 안이어야 한다. `cursor` 와 함께 쓸 수 없다. 결과가 수십 MB 일 수 있다.
    #[serde(default)]
    pub all: bool,
}

/// 차이 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    /// 새 파일에만 있다.
    Append,
    /// 이전 파일에만 있다.
    Delete,
    /// 값이 바뀌었다.
    Changed,
}

/// 차이 하나.
// CLI 가 데몬 응답을 다시 읽으므로 역직렬화도 한다(#235).
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DiffEntry {
    /// 노드 경로(`root/…`).
    pub path: String,
    /// 종류.
    pub kind: ChangeKind,
    /// 설명.
    pub description: String,
    /// 이전 값.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_value: Option<String>,
    /// 새 값.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_value: Option<String>,
}

impl From<DiffItem> for DiffEntry {
    fn from(item: DiffItem) -> Self {
        Self {
            path: item.path,
            kind: match item.diff_type {
                DiffType::Append => ChangeKind::Append,
                DiffType::Delete => ChangeKind::Delete,
                DiffType::Changed => ChangeKind::Changed,
            },
            description: item.description,
            old_value: item.old_value,
            new_value: item.new_value,
        }
    }
}

impl From<DiffEntry> for DiffItem {
    fn from(entry: DiffEntry) -> Self {
        Self {
            path: entry.path,
            diff_type: match entry.kind {
                ChangeKind::Append => DiffType::Append,
                ChangeKind::Delete => DiffType::Delete,
                ChangeKind::Changed => DiffType::Changed,
            },
            description: entry.description,
            old_value: entry.old_value,
            new_value: entry.new_value,
            media: false,
        }
    }
}

/// `archive.diff` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct DiffOutput {
    /// 차이 전체 수.
    pub total: usize,
    /// 이번에 돌려준 차이.
    pub items: Vec<DiffEntry>,
    /// 뒤에 더 있으면 true.
    pub truncated: bool,
    /// 다음 쪽을 받을 커서.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// `archive.diff`: `wz diff` 와 같은 비교.
#[derive(Debug)]
pub struct ArchiveDiff;

impl Operation for ArchiveDiff {
    const NAME: &'static str = "archive.diff";
    const FILESYSTEM_FIELDS: &'static [&'static str] = &["old", "new"];
    type Input = DiffInput;
    type Output = DiffOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "두 WZ 파일(또는 오프셋으로 고른 이미지 하나씩)의 추가·삭제·변경 목록",
            effect: Effect::ReadOnly,
            cost: Cost::Heavy,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(engine: &Engine, input: DiffInput, cx: &OpContext) -> Result<DiffOutput, AppError> {
        if input.limit == 0 || input.limit > MAX_LIMIT {
            return Err(AppError::invalid_input(format!(
                "limit 는 1~{MAX_LIMIT} 이어야 한다: {}",
                input.limit
            )));
        }
        if input.all && input.cursor.is_some() {
            return Err(AppError::invalid_input("all 은 cursor 와 함께 쓸 수 없다"));
        }
        let items = diff_items(
            engine,
            &DiffFiles {
                old: input.old.as_ref(),
                new: input.new.as_ref(),
                old_offset: input.old_offset,
                new_offset: input.new_offset,
                png: input.png_comparison.into(),
            },
            cx,
        )?;

        let start = match &input.cursor {
            None => 0,
            Some(cursor) => cursor_start(cursor, &items)?,
        };
        let total = items.len();
        let limit = if input.all { total } else { input.limit };
        let end = start.saturating_add(limit).min(total);
        let next_cursor = (end < total).then(|| format!("{end}:{}", items[end - 1].path));
        Ok(DiffOutput {
            total,
            items: items
                .into_iter()
                .skip(start)
                .take(end.saturating_sub(start))
                .map(DiffEntry::from)
                .collect(),
            truncated: next_cursor.is_some(),
            next_cursor,
        })
    }
}

/// [`diff_items`] 가 비교할 두 파일.
#[derive(Debug, Clone, Copy)]
pub struct DiffFiles<'a> {
    /// 이전 버전 WZ 파일.
    pub old: &'a std::path::Path,
    /// 새 버전 WZ 파일.
    pub new: &'a std::path::Path,
    /// 이전 파일 안 이미지 오프셋. 하나만 주면 양쪽에 같은 값을 쓴다.
    pub old_offset: Option<u64>,
    /// 새 파일 안 이미지 오프셋.
    pub new_offset: Option<u64>,
    /// 캔버스 비교 기준.
    pub png: PngComparison,
}

/// `archive.diff` 와 `wz diff` 가 함께 쓰는 비교. 차이 전체를 `wz-diff` 순서 그대로 돌려준다.
///
/// 오프셋이 있으면 이미지 하나끼리, 없으면 아카이브 전체(이미지를 펼쳐서)를 비교한다. 비교 한 번은
/// 중간에 멈출 수 없으니 앞뒤로 취소를 본다.
///
/// # Errors
///
/// 파일을 열거나 이미지를 파싱하지 못하면, 또는 취소되면 [`AppError`].
pub fn diff_items(
    engine: &Engine,
    files: &DiffFiles<'_>,
    cx: &OpContext,
) -> Result<Vec<DiffItem>, AppError> {
    let old = engine.archive(files.old, 0)?;
    let new = engine.archive(files.new, 0)?;
    cx.check_cancelled()?;
    let offsets = match (files.old_offset, files.new_offset) {
        (Some(o), Some(n)) => Some((o, n)),
        (Some(o), None) => Some((o, o)),
        (None, Some(n)) => Some((n, n)),
        (None, None) => None,
    };
    let items = match offsets {
        Some((o, n)) => {
            let old_root = old.parse_image_at(o).map_err(AppError::from)?;
            let new_root = new.parse_image_at(n).map_err(AppError::from)?;
            cx.check_cancelled()?;
            DiffEngine::diff_core_nodes_with_sources(
                Some(&old_root),
                Some(&new_root),
                "root",
                files.png,
                PngByteSources::new(Some(old.source()), Some(new.source())),
            )
        }
        None => {
            let old_tree = old.read_tree().map_err(AppError::from)?;
            let new_tree = new.read_tree().map_err(AppError::from)?;
            cx.check_cancelled()?;
            DiffEngine::diff_archives_with(&old, &old_tree, &new, &new_tree, "root", files.png)
        }
    };
    cx.check_cancelled()?;
    Ok(items)
}

/// 커서는 `<다음 시작 위치>:<앞 쪽 마지막 경로>` 다(`node.list` 와 같다).
fn cursor_start(cursor: &str, items: &[DiffItem]) -> Result<usize, AppError> {
    let invalid = || AppError::invalid_input(format!("잘못된 cursor: {cursor}"));
    let (start, last) = cursor.split_once(':').ok_or_else(invalid)?;
    let start: usize = start.parse().map_err(|_| invalid())?;
    if start == 0 {
        return Err(invalid());
    }
    match items.get(start - 1) {
        Some(prev) if prev.path == last => Ok(start),
        _ => Err(AppError::invalid_input(format!(
            "cursor 이후 결과가 바뀌었다. cursor 없이 처음부터 다시 받아야 한다: {cursor}"
        ))),
    }
}
