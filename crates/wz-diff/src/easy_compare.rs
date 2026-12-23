//! `EasyComparer` HTML 생성 경로 포팅
//! (`WzComparerR2/Comparer/EasyComparer.cs`).
//!
//! # 이 모듈이 옮긴 것 / 옮기지 않은 것
//!
//! 옮긴 것:
//!
//! - 파일 타입별 페이지(`{type}.html`)와 인덱스(`index.html`) 생성
//! - 변경/추가/제거 메뉴 테이블, 카운트, 앵커/링크 규칙
//! - `.img` 노드 펼침(`CompareImg`)과 노드 값 표시(`OutputNodeValue`)
//! - `CreateStyleSheet`의 CSS 바이트
//! - `DateTime.Now` → [`Clock`] 주입
//!
//! 옮기지 않은 것 (GDI 의존):
//!
//! - `CompareImg`/`OutputImg` 의 **비트맵 합성** (`Bitmap`/`Graphics`)
//! - 툴팁 PNG 생성 (`SaveTooltip` 계열) — WinForms/CharaSim/GDI++ 전부 의존
//!
//! 이미지 태그(`<img>`/`<audio>`)와 `_Canvas` 하위 폴더 규칙, 파일명
//! 해싱/치환 규칙은 **HTML 문자열 수준에서 그대로** 재현한다. 실제 PNG/MP3
//! 파일(`OutputPng`)은 [`AssetSink`] 가 쓴다. 이 크레이트는 픽셀을 풀지 않으므로
//! 어느 파일(신/구)의 캔버스·사운드인지([`AssetSide`])와 원본 참조를 넘기고,
//! 디코딩과 저장은 호출자(`wz-app`)가 한다.
//!
//! # 원본과 다른 점 (문서화된 범위)
//!
//! - PNG link 해석(`ResolvePngLink`)은 아직 비교기에 연결하지 않았다.
//!   옵션은 받지만 동작은 "링크 해석 안 함"과 같다.
//! - `EasyCompareWzFiles` 의 Base 분할 경로는 옮기지 않았다. 이 모듈은
//!   `EasyCompareWzStructures`(가상 노드/파일 그룹)와 비-Base 단일 파일
//!   경로를 다룬다.
//! - `StateInfo`/`PatchingStateChanged` 이벤트는 UI 상태 표시용이라 제외.
//! - 줄바꿈은 실행 플랫폼을 따른다 (`StreamWriter.WriteLine` 과 동일).
//!   테스트는 macOS/Linux의 `\n` 기준이다.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use wz_core::dirtree::{node_type, DirBlock};
use wz_core::image::{ImageValue, PngRef, SoundRef};
use wz_db::NodeValue;

use crate::tooltip_ids::{TooltipCollector, TooltipIds, TooltipNode, TooltipOptions};
use crate::PngComparison;

/// `StreamWriter.WriteLine` 과 같은 플랫폼 줄바꿈.
pub const NL: &str = if cfg!(windows) { "\r\n" } else { "\n" };

/// `.NET Encoding.UTF8` 의 BOM. `StreamWriter` 가 첫 쓰기에서 방출한다.
pub const UTF8_BOM: &str = "\u{feff}";

/// `CustomCSSConfig.Default` 의 9색 기본값.
pub const DEFAULT_COLORS: [&str; 9] = [
    "#FFFFFF", // background
    "#000000", // normal text
    "#FFF4C4", // changed bg
    "#EBF2F8", // added bg
    "#FFFFFF", // removed bg
    "#000000", // changed text
    "#000000", // added text
    "#000000", // removed text
    "#0000FF", // hyperlink
];

/// `DateTime.Now` 대체. 테스트에서 고정 시각을 주입한다.
pub trait Clock {
    /// `yyyy-MM-dd HH:mm:ss.fff` 형식.
    fn now(&self) -> String;
}

/// 고정 시각 클록. 문자열을 그대로 쓴다.
#[derive(Debug, Clone)]
pub struct FixedClock(pub String);

impl Clock for FixedClock {
    fn now(&self) -> String {
        self.0.clone()
    }
}

impl FixedClock {
    /// `time` 을 `yyyy-MM-dd HH:mm:ss.fff`(UTC)로 고정한 클록. 같은 입력에 같은 보고서를 내야
    /// 할 때(파일 수정 시각 등) 쓴다.
    #[must_use]
    pub fn at(time: std::time::SystemTime) -> Self {
        let dur = time
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        Self(format_unix(dur))
    }
}

fn format_unix(dur: std::time::Duration) -> String {
    let secs = i64::try_from(dur.as_secs()).unwrap_or(i64::MAX);
    let millis = dur.subsec_millis();
    let (y, mo, d, h, mi, sec) = civil_from_unix(secs);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{sec:02}.{millis:03}")
}

/// 시스템 클록.
///
/// 원본 `DateTime.Now` 는 로컬 시간이지만, Rust 표준 라이브러리만으로
/// 로컬 오프셋을 얻을 수 없어 **UTC** 로 출력한다. 값은 어차피 매 실행마다
/// 달라지므로 테스트에서는 [`FixedClock`] 을 쓴다.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> String {
        FixedClock::at(std::time::SystemTime::now()).0
    }
}

/// UNIX 초 → (연, 월, 일, 시, 분, 초) UTC. Howard Hinnant 알고리즘.
fn civil_from_unix(secs: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (
        y,
        m as u32,
        d as u32,
        (rem / 3600) as u32,
        ((rem % 3600) / 60) as u32,
        (rem % 60) as u32,
    )
}

/// PNG 메타. 지금은 표시/훅 전달용 필드만 보관한다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EasyPng {
    pub width: i32,
    pub height: i32,
    pub data_len: u32,
    pub format: i32,
}

impl From<&PngRef> for EasyPng {
    fn from(p: &PngRef) -> Self {
        Self {
            width: p.width,
            height: p.height,
            data_len: p.data_len,
            format: p.format,
        }
    }
}

/// 사운드 메타.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EasySound {
    pub ms: i32,
    pub data_len: u32,
}

/// 캔버스·사운드가 어느 파일에서 왔는가.
///
/// 원본 `OutputImg` 는 제거된 이미지도 열 번호 0(`_new` 접미사)으로 쓰므로, 파일 이름의 열만으로는
/// 신/구를 알 수 없다. 그래서 따로 넘긴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetSide {
    /// 새 버전 파일.
    New,
    /// 이전 버전 파일.
    Old,
}

/// `OutputPng` 가 켜졌을 때 실제 파일을 쓰는 훅.
///
/// HTML 태그/경로는 훅과 상관없이 원본과 같게 만든다. 훅이 없으면 "태그만 있고 파일은 없는"
/// 페이지가 된다. `path` 는 쓸 파일의 전체 경로이고, 부모 폴더는 이미 있다.
pub trait AssetSink {
    fn save_png(&self, path: &Path, side: AssetSide, png: &PngRef);
    fn save_sound(&self, path: &Path, side: AssetSide, sound: &SoundRef);
}

/// `OutputNodeValue` 가 보는 값.
#[derive(Debug, Clone, PartialEq)]
pub enum EasyValue {
    /// 스칼라/UOL/벡터/캔버스/사운드/원시 데이터. 비교 규칙은
    /// [`crate::values_equal`] 과 동일하다.
    Value(NodeValue),
    /// `.img` 디렉터리 엔트리 (`Wz_Image`). 내부 트리는 [`EasyNode::image_root`].
    Image { size: i64, checksum: i32 },
}

/// 노드 하나. 원본 `Wz_Node` + `WzVirtualNode` 를 HTML 생성에 필요한 만큼만
/// 합친 표현이다.
#[derive(Debug, Clone, PartialEq)]
pub struct EasyNode {
    pub name: String,
    pub value: Option<EasyValue>,
    /// 링크로 해석된 대상. 있으면 `OutputNodeValue` 가 `(link) ` 를 붙인다.
    pub link: Option<Box<EasyNode>>,
    /// `.img` 내부 트리의 루트. 디렉터리 엔트리의 `children` 과는 별개다.
    pub image_root: Option<Box<EasyNode>>,
    pub children: Vec<EasyNode>,
    /// 두 쪽 형제를 짝지을 때 쓰는 열쇠. `None` 이면 `name`. Unity 카탈로그는 표시 이름에 `.img` 를
    /// 붙이므로(`Mob` → `Mob.img`), 폴더가 아닌 항목에 카탈로그 열쇠로 만든 열쇠(폴더 이름과 겹치지
    /// 않게 구분한 것, `wz-app` 의 `catalog_key`)를 둔다. 그래야 옛 쪽 `Mob`·`Mob.img` 중 하나만 빠져도,
    /// 같은 이름의 폴더가 있어도 엉뚱한 짝이 생기지 않는다. 짝짓기(`easy_compare_files`)에서만 쓰고,
    /// WZ 구조 비교용 `VNode` 변환은 이 열쇠를 쓰지 않는다(WZ 마디는 늘 `None`).
    pub match_key: Option<String>,
}

impl EasyNode {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: None,
            link: None,
            image_root: None,
            children: Vec::new(),
            match_key: None,
        }
    }

    /// 짝짓기 열쇠([`EasyNode::match_key`], 없으면 이름).
    pub fn match_key(&self) -> &str {
        self.match_key.as_deref().unwrap_or(&self.name)
    }

    pub fn with_value(name: impl Into<String>, value: EasyValue) -> Self {
        Self {
            value: Some(value),
            ..Self::new(name)
        }
    }

    /// 자식을 이름으로 찾는다. `Wz_Node.WzNodeCollection` 과 같이 첫 번째를 쓴다.
    pub fn child(&self, name: &str) -> Option<&EasyNode> {
        self.children.iter().find(|c| c.name == name)
    }
}

/// 파일 헤더 메타 (표시용).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMeta {
    pub file_name: String,
    pub file_size: u64,
    pub version: i32,
}

impl FileMeta {
    pub fn new(file_name: impl Into<String>, file_size: u64, version: i32) -> Self {
        Self {
            file_name: file_name.into(),
            file_size,
            version,
        }
    }
}

/// `Wz_File` 하나에 대응하는 입력.
///
/// `node` 는 파일 루트 노드(경로 접두)이고, `merged` 는 `MergedWzFiles`,
/// `sub_files` 는 `Node.Nodes` 중 값이 `Wz_File` 인 것들이다.
#[derive(Debug, Clone, PartialEq)]
pub struct EasyFile {
    /// `Wz_Type` 문자열 (`Character`, `Item`, ...).
    pub kind: String,
    pub file_name: String,
    pub file_size: u64,
    /// `Header.WzVersion`. 0 이면 `merged` 에서 찾는다.
    pub version: i32,
    pub merged: Vec<FileMeta>,
    pub sub_files: Vec<EasyFile>,
    pub node: EasyNode,
}

impl EasyFile {
    pub fn new(kind: impl Into<String>, file_name: impl Into<String>, node: EasyNode) -> Self {
        Self {
            kind: kind.into(),
            file_name: file_name.into(),
            file_size: 0,
            version: 0,
            merged: Vec::new(),
            sub_files: Vec::new(),
            node,
        }
    }

    /// `Wz_Node.GetMergedVersion`.
    pub fn merged_version(&self) -> i32 {
        if self.version != 0 {
            return self.version;
        }
        self.merged
            .iter()
            .find(|m| m.version != 0)
            .map(|m| m.version)
            .unwrap_or(0)
    }

    /// `EasyComparer.GetFileInfo`.
    fn file_info(&self, extractor: fn(&FileMeta) -> String) -> Vec<String> {
        let mut out = Vec::new();
        out.push(extractor(&FileMeta {
            file_name: self.file_name.clone(),
            file_size: self.file_size,
            version: self.merged_version(),
        }));
        out.extend(self.merged.iter().map(extractor));
        if self.kind != "Base" {
            for sub in &self.sub_files {
                out.extend(sub.file_info(extractor));
            }
        }
        out
    }
}

/// `Wz_Structure` 하나에 대응하는 입력.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EasyStructure {
    pub files: Vec<EasyFile>,
}

impl EasyStructure {
    pub fn new(files: Vec<EasyFile>) -> Self {
        Self { files }
    }
}

/// 페이지 옵션. 원본 `EasyComparer` 의 공개 프로퍼티 중 HTML 에 영향을 주는 것.
#[derive(Debug, Clone)]
pub struct EasyOptions {
    pub output_png: bool,
    pub output_added_img: bool,
    pub output_removed_img: bool,
    pub hash_png_file_name: bool,
    pub png_comparison: PngComparison,
    /// 옵션만 보존. 비교기 연결은 아직 안 됐다(모듈 문서 참조).
    pub resolve_png_link: bool,
    /// `SelectedNodes` 중 값이 `false` 인 타입은 건너뛴다.
    pub selected_nodes_off: Vec<String>,
    /// 9색 CSS 테이블. 비우면 [`DEFAULT_COLORS`].
    pub colors: Vec<String>,
    /// `Environment.OSVersion.Platform == Win32NT` 에 해당.
    pub windows: bool,
    /// 툴팁 ID 모으기(원본 `OutputTooltips`, #174). 모은 ID 는 [`EasyReport::tooltip_ids`].
    pub tooltips: Option<TooltipOptions>,
}

impl Default for EasyOptions {
    fn default() -> Self {
        Self {
            output_png: false,
            output_added_img: false,
            output_removed_img: false,
            hash_png_file_name: false,
            png_comparison: PngComparison::SizeAndDataLength,
            resolve_png_link: true,
            selected_nodes_off: Vec::new(),
            colors: Vec::new(),
            windows: cfg!(windows),
            tooltips: None,
        }
    }
}

impl EasyOptions {
    fn color(&self, idx: usize) -> &str {
        self.colors
            .get(idx)
            .map(String::as_str)
            .unwrap_or(DEFAULT_COLORS[idx])
    }
}

/// 차이 한 건. 원본 `CompareDifference` 의 HTML 생성에 필요한 부분.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EasyDiffType {
    Changed,
    Append,
    Remove,
}

/// 비교 결과 한 건. 값/경로를 복사해 수명 문제를 피한다.
#[derive(Debug, Clone, PartialEq)]
pub struct EasyDiff {
    pub diff_type: EasyDiffType,
    /// 새 트리 기준 경로 (`NodeNew`). 추가/변경에서 채운다.
    pub new_path: String,
    pub new_path_to_file: String,
    /// 옛 트리 기준 경로 (`NodeOld`). 제거에서 채운다.
    pub old_path: String,
    pub old_path_to_file: String,
    pub new_value: Option<EasyValue>,
    pub old_value: Option<EasyValue>,
    /// 해당 쪽에 노드가 존재하는가. 값이 `None` 인 디렉터리도 존재하면
    /// 원본은 `<span title=""></span>` 를 출력한다.
    pub new_present: bool,
    pub old_present: bool,
    /// 링크로 해석된 값. 있으면 `OutputNodeValue` 가 `(link) ` 를 붙인다.
    pub new_link: Option<EasyValue>,
    pub old_link: Option<EasyValue>,
    /// 변경된 `.img` 의 새 내부 트리.
    pub new_image_root: Option<Box<EasyNode>>,
    pub old_image_root: Option<Box<EasyNode>>,
    /// 메뉴 행에 쓰는 경로 (원본 `FullPathToFile`).
    pub menu_path: String,
}

impl EasyDiff {
    /// 이 diff 가 사용하는 (경로, 경로ToFile) 쌍. 원본 `OutputFile` 은
    /// 변경/추가에서 `NodeNew`, 제거에서 `NodeOld` 를 쓴다.
    pub fn side_path(&self) -> (&str, &str) {
        match self.diff_type {
            EasyDiffType::Changed | EasyDiffType::Append => {
                (&self.new_path, &self.new_path_to_file)
            }
            EasyDiffType::Remove => (&self.old_path, &self.old_path_to_file),
        }
    }
}

/// 페이지 하나의 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageReport {
    pub kind: String,
    pub path: PathBuf,
    pub changed: usize,
    pub added: usize,
    pub removed: usize,
}

/// 전체 실행 결과.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EasyReport {
    /// 인덱스에 추가하는 행 (`OutputFile` 의 `index.WriteLine`).
    pub index_rows: String,
    pub pages: Vec<PageReport>,
    /// 모은 툴팁 ID([`EasyOptions::tooltips`] 를 켰을 때).
    pub tooltip_ids: TooltipIds,
}

impl EasyReport {
    /// `EasyCompareWzFiles` 의 index.html 전체 문서.
    pub fn index_document(&self, new_version: i32, old_version: i32) -> String {
        let mut s = String::new();
        s.push_str(UTF8_BOM);
        s.push_str("<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Transitional//EN\" \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd\">");
        s.push_str(NL);
        s.push_str("<html>");
        s.push_str(NL);
        s.push_str("<head>");
        s.push_str(NL);
        s.push_str("<meta http-equiv=\"content-type\" content=\"text/html;charset=utf-8\">");
        s.push_str(NL);
        push_line(
            &mut s,
            format_args!("<title>Index {new_version}\u{2190}{old_version}</title>"),
        );
        s.push_str("<link type=\"text/css\" rel=\"stylesheet\" href=\"style.css\" />");
        s.push_str(NL);
        s.push_str("</head>");
        s.push_str(NL);
        s.push_str("<body>");
        s.push_str(NL);
        s.push_str("<p class=\"wzf\">");
        s.push_str(NL);
        s.push_str("<table>");
        s.push_str(NL);
        s.push_str("<tr><th>파일명</th><th>신버전 용량</th><th>구버전 용량</th><th>변경</th><th>추가</th><th>제거</th></tr>");
        s.push_str(NL);
        s.push_str(&self.index_rows);
        s.push_str("</table>");
        s.push_str(NL);
        s.push_str("</p>");
        s.push_str(NL);
        s.push_str("</body>");
        s.push_str(NL);
        s.push_str("</html>");
        s.push_str(NL);
        s
    }
}

/// 오류.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EasyError {
    MergeConflict(String),
    Io(String),
}

impl std::fmt::Display for EasyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MergeConflict(p) => {
                write!(f, "WZ 병합 실패: {p} 이(가) 이미 존재하고 자식이 있다")
            }
            Self::Io(e) => write!(f, "입출력 오류: {e}"),
        }
    }
}

impl std::error::Error for EasyError {}

fn io_err(e: std::io::Error) -> EasyError {
    EasyError::Io(e.to_string())
}

fn push_line(out: &mut String, args: std::fmt::Arguments<'_>) {
    let _ = out.write_fmt(args);
    out.push_str(NL);
}

/// 값 비교. [`crate::values_equal`] 를 `EasyValue` 로 확장한다.
pub fn values_equal_easy(
    old: Option<&EasyValue>,
    new: Option<&EasyValue>,
    png: PngComparison,
) -> bool {
    match (old, new) {
        (None, None) => true,
        (
            Some(EasyValue::Image {
                size: s1,
                checksum: c1,
            }),
            Some(EasyValue::Image {
                size: s2,
                checksum: c2,
            }),
        ) => s1 == s2 && c1 == c2,
        (Some(EasyValue::Value(a)), Some(EasyValue::Value(b))) => {
            crate::values_equal(Some(a), Some(b), png)
        }
        _ => false,
    }
}

/// 두 쪽 자식을 짝짓기 열쇠([`EasyNode::match_key`])로 묶은 무리. 같은 열쇠의 형제는 나온 차례로 짝짓는다.
struct ChildGroup<'a> {
    name: &'a str,
    key: &'a str,
    news: Vec<&'a EasyNode>,
    olds: Vec<&'a EasyNode>,
}

/// 자식이 이만큼 이하면 해시 없이 줄로 찾는다(보통 노드는 자식이 몇 개뿐이다).
const LINEAR_GROUPING_MAX: usize = 16;

/// 두 쪽 자식을 열쇠로 묶어(새 쪽부터 처음 본 순서), 이름 자연 정렬(원본 `StrCmpLogicalW`)로 늘어놓는다.
/// 정렬은 안정이라 자연 정렬이 같다고 보는 이름은 처음 본 순서를 지킨다. 형제가 수만 개인 표(JSON
/// TextAsset 의 ID 표 등)는 해시로 한 번만 훑고, 자식이 적은 보통 노드는 할당을 줄이려 줄로 찾는다.
fn group_children<'a>(new: &'a EasyNode, old: &'a EasyNode) -> Vec<ChildGroup<'a>> {
    let total = new.children.len() + old.children.len();
    let linear = total <= LINEAR_GROUPING_MAX;
    let mut groups: Vec<ChildGroup<'a>> = Vec::with_capacity(new.children.len().max(1));
    let mut index: std::collections::HashMap<&'a str, usize> = if linear {
        std::collections::HashMap::new()
    } else {
        std::collections::HashMap::with_capacity(total)
    };
    let sides = new
        .children
        .iter()
        .map(|c| (true, c))
        .chain(old.children.iter().map(|c| (false, c)));
    for (is_new, child) in sides {
        let key = child.match_key();
        let at = if linear {
            groups.iter().position(|g| g.key == key)
        } else {
            index.get(key).copied()
        };
        let at = at.unwrap_or_else(|| {
            groups.push(ChildGroup {
                name: child.name.as_str(),
                key,
                news: Vec::new(),
                olds: Vec::new(),
            });
            if !linear {
                index.insert(key, groups.len() - 1);
            }
            groups.len() - 1
        });
        if is_new {
            groups[at].news.push(child);
        } else {
            groups[at].olds.push(child);
        }
    }
    groups.sort_by(|a, b| wz_core::text::natural_cmp(a.name, b.name));
    groups
}

/// `WzFileComparer.Compare` 의 기본 경로 포팅.
///
/// - 이름 자연 정렬 후 두 트리 병합 순회
/// - 값이 다르면 `Changed`, 한쪽에만 있으면 `Append`/`Remove`
/// - 자식은 재귀
///
/// PNG link 해석과 다중 링크(`HasMultiValues`) 세부 비교는 이 함수의 범위가
/// 아니다 (모듈 문서 참조).
pub fn compare_nodes(new: &EasyNode, old: &EasyNode, png: PngComparison) -> Vec<EasyDiff> {
    let mut out = Vec::new();
    compare_into(new, old, &new.name, &old.name, png, &mut out);
    out
}

fn compare_into(
    new: &EasyNode,
    old: &EasyNode,
    new_path: &str,
    old_path: &str,
    png: PngComparison,
    out: &mut Vec<EasyDiff>,
) {
    // 같은 열쇠의 형제는 차례로 짝짓는다(원본은 이름순으로 정렬한 두 목록을 나란히 걷는다).
    // Unity 카탈로그의 `Mob`·`Mob.img` 는 표시 이름이 같아도 열쇠가 달라 서로 짝지어지지 않는다.
    for group in group_children(new, old) {
        for at in 0..group.news.len().max(group.olds.len()) {
            let (n, o) = (group.news.get(at).copied(), group.olds.get(at).copied());
            let name = n.or(o).map_or(group.name, |node| node.name.as_str());
            compare_pair(n, o, new_path, old_path, name, png, out);
        }
    }
}

/// [`compare_into`] 의 형제 한 쌍.
fn compare_pair(
    n: Option<&EasyNode>,
    o: Option<&EasyNode>,
    new_path: &str,
    old_path: &str,
    name: &str,
    png: PngComparison,
    out: &mut Vec<EasyDiff>,
) {
    let n_path = join_path(new_path, name);
    let o_path = join_path(old_path, name);
    match (n, o) {
        (Some(n), None) => {
            collect_subtree(n, &n_path, &n_path, EasyDiffType::Append, out);
        }
        (None, Some(o)) => {
            collect_subtree(o, &o_path, &o_path, EasyDiffType::Remove, out);
        }
        (Some(n), Some(o)) => {
            if !values_equal_easy(n.value.as_ref(), o.value.as_ref(), png) {
                out.push(EasyDiff {
                    diff_type: EasyDiffType::Changed,
                    new_path: n_path.clone(),
                    new_path_to_file: n_path.clone(),
                    old_path: o_path.clone(),
                    old_path_to_file: o_path.clone(),
                    new_value: n.value.clone(),
                    old_value: o.value.clone(),
                    new_present: true,
                    old_present: true,
                    new_link: n.link.as_ref().and_then(|l| l.value.clone()),
                    old_link: o.link.as_ref().and_then(|l| l.value.clone()),
                    new_image_root: n.image_root.clone(),
                    old_image_root: o.image_root.clone(),
                    menu_path: n_path.clone(),
                });
            }
            compare_into(n, o, &n_path, &o_path, png, out);
        }
        (None, None) => {}
    }
}

fn collect_subtree(
    node: &EasyNode,
    path: &str,
    path_to_file: &str,
    diff_type: EasyDiffType,
    out: &mut Vec<EasyDiff>,
) {
    let (new_value, old_value, new_image_root, old_image_root) = match diff_type {
        EasyDiffType::Append => (node.value.clone(), None, node.image_root.clone(), None),
        EasyDiffType::Remove => (None, node.value.clone(), None, node.image_root.clone()),
        EasyDiffType::Changed => (
            node.value.clone(),
            node.value.clone(),
            node.image_root.clone(),
            node.image_root.clone(),
        ),
    };
    let (new_path, old_path) = match diff_type {
        EasyDiffType::Append | EasyDiffType::Changed => (path.to_string(), String::new()),
        EasyDiffType::Remove => (String::new(), path.to_string()),
    };
    let (new_link, old_link) = match diff_type {
        EasyDiffType::Append => (node.link.as_ref().and_then(|l| l.value.clone()), None),
        EasyDiffType::Remove => (None, node.link.as_ref().and_then(|l| l.value.clone())),
        EasyDiffType::Changed => (
            node.link.as_ref().and_then(|l| l.value.clone()),
            node.link.as_ref().and_then(|l| l.value.clone()),
        ),
    };
    let (new_present, old_present) = match diff_type {
        EasyDiffType::Append => (true, false),
        EasyDiffType::Remove => (false, true),
        EasyDiffType::Changed => (true, true),
    };
    out.push(EasyDiff {
        diff_type,
        new_present,
        old_present,
        new_path,
        new_path_to_file: if diff_type == EasyDiffType::Remove {
            String::new()
        } else {
            path_to_file.to_string()
        },
        old_path: old_path.clone(),
        old_path_to_file: if diff_type == EasyDiffType::Append {
            String::new()
        } else {
            path_to_file.to_string()
        },
        new_value,
        old_value,
        new_link,
        old_link,
        new_image_root,
        old_image_root,
        menu_path: path.to_string(),
    });
    let mut children = node.children.clone();
    children.sort_by(|a, b| wz_core::text::natural_cmp(&a.name, &b.name));
    for child in &children {
        collect_subtree(
            child,
            &join_path(path, &child.name),
            &join_path(path_to_file, &child.name),
            diff_type,
            out,
        );
    }
}

fn join_path(base: &str, name: &str) -> String {
    if base.is_empty() {
        name.to_string()
    } else {
        format!("{base}\\{name}")
    }
}

/// 병합된 가상 노드. `WzVirtualNode` 대응.
#[derive(Debug, Clone, PartialEq)]
struct VNode {
    name: String,
    value: Option<EasyValue>,
    image_root: Option<Box<EasyNode>>,
    link_count: usize,
    any_value: bool,
    any_children: bool,
    children: Vec<VNode>,
}

impl VNode {
    fn from_subtree(node: &EasyNode) -> Self {
        Self {
            name: node.name.clone(),
            value: node.value.clone(),
            image_root: node.image_root.clone(),
            link_count: 1,
            any_value: node.value.is_some(),
            any_children: !node.children.is_empty(),
            children: node.children.iter().map(Self::from_subtree).collect(),
        }
    }

    /// `WzVirtualNode.Combine` 포팅.
    fn combine(&mut self, node: &EasyNode) -> Result<(), EasyError> {
        self.link_count += 1;
        self.any_value |= node.value.is_some();
        if self.image_root.is_none() {
            self.image_root = node.image_root.clone();
        }
        let need_check = !self.children.is_empty();

        for from_child in &node.children {
            let to_idx = if need_check {
                self.children.iter().position(|c| c.name == from_child.name)
            } else {
                None
            };

            match to_idx {
                None => {
                    // AddChild(fromChild, addAllChildren: true)
                    self.children.push(VNode::from_subtree(from_child));
                }
                Some(idx) => {
                    let to_child = &mut self.children[idx];
                    let from_has_value = from_child.value.is_some();
                    if !from_has_value && !to_child.any_value {
                        // 둘 다 디렉터리
                        to_child.combine(from_child)?;
                    } else if from_child.children.is_empty() && !to_child.any_children {
                        // 자식이 없는 값 노드
                        to_child.combine(from_child)?;
                    } else {
                        return Err(EasyError::MergeConflict(from_child.name.clone()));
                    }
                }
            }
        }
        Ok(())
    }

    fn into_easy_node(self) -> EasyNode {
        EasyNode {
            match_key: None,
            name: self.name,
            value: self.value,
            link: None,
            image_root: self.image_root,
            children: self
                .children
                .into_iter()
                .map(VNode::into_easy_node)
                .collect(),
        }
    }
}

/// `EasyComparer.RebuildWzStructure` + `SplitVirtualNode`.
///
/// 파일들을 `Wz_Type` 별로 묶고 그룹 순서를 보존한 `(type, 가상 노드)` 목록을
/// 만든다. 원본의 `Dictionary<Wz_Type, WzVirtualNode>` 열거 순서는 첫 삽입
/// 순서와 같다.
pub fn build_virtual_groups(
    structure: &EasyStructure,
) -> Result<Vec<(String, EasyNode)>, EasyError> {
    let mut order: Vec<String> = Vec::new();
    let mut groups: BTreeMap<String, Vec<&EasyFile>> = BTreeMap::new();
    for file in &structure.files {
        if !groups.contains_key(&file.kind) {
            order.push(file.kind.clone());
            groups.insert(file.kind.clone(), Vec::new());
        }
        groups.get_mut(&file.kind).unwrap().push(file);
    }

    let mut out = Vec::new();
    for kind in order {
        let files = &groups[&kind];
        let mut root = VNode {
            name: kind.clone(),
            value: None,
            image_root: None,
            link_count: 1,
            any_value: false,
            any_children: false,
            children: Vec::new(),
        };
        // `WzVirtualNode(file.Node)` 는 첫 파일의 루트와 자식을 그대로 링크한다.
        root.any_value = files[0].node.value.is_some();
        root.children = files[0]
            .node
            .children
            .iter()
            .map(VNode::from_subtree)
            .collect();
        for file in &files[1..] {
            root.combine(&file.node)?;
        }
        out.push((kind, root.into_easy_node()));
    }
    Ok(out)
}

/// `EasyComparer.EasyCompareWzStructures`.
#[allow(clippy::too_many_arguments)]
pub fn easy_compare_structures(
    new: &EasyStructure,
    old: &EasyStructure,
    output_dir: &Path,
    index: &mut EasyReport,
    opts: &EasyOptions,
    clock: &dyn Clock,
    assets: Option<&dyn AssetSink>,
) -> Result<(), EasyError> {
    let new_groups = build_virtual_groups(new)?;
    let old_groups = build_virtual_groups(old)?;
    let old_map: BTreeMap<&str, &EasyNode> =
        old_groups.iter().map(|(k, v)| (k.as_str(), v)).collect();

    fs::create_dir_all(output_dir).map_err(io_err)?;
    let css_path = output_dir.join("style.css");
    if !css_path.exists() {
        write_text(&css_path, &style_sheet(opts))?;
    }

    for (kind, vnode_new) in &new_groups {
        if opts.selected_nodes_off.iter().any(|n| n == kind) {
            continue;
        }
        let Some(vnode_old) = old_map.get(kind.as_str()) else {
            continue;
        };
        let diffs = compare_nodes(vnode_new, vnode_old, opts.png_comparison);
        let files_new = files_of_kind(new, kind);
        let files_old = files_of_kind(old, kind);
        let mut tooltips = opts.tooltips.as_ref().map(TooltipCollector::new);
        let (page, row) = output_file(
            &files_new,
            &files_old,
            kind,
            &diffs,
            output_dir,
            opts,
            clock,
            assets,
            tooltips.as_mut(),
        )?;
        index.index_rows.push_str(&row);
        index.pages.push(page);
        if let Some(collected) = tooltips {
            index.tooltip_ids.extend(collected.into_ids());
        }
    }
    Ok(())
}

fn files_of_kind<'a>(structure: &'a EasyStructure, kind: &str) -> Vec<&'a EasyFile> {
    structure.files.iter().filter(|f| f.kind == kind).collect()
}

/// `EasyComparer.EasyCompareWzFiles` 의 **비-Base** 경로.
#[allow(clippy::too_many_arguments)]
pub fn easy_compare_files(
    new_file: &EasyFile,
    old_file: &EasyFile,
    output_dir: &Path,
    index: &mut EasyReport,
    opts: &EasyOptions,
    clock: &dyn Clock,
    assets: Option<&dyn AssetSink>,
) -> Result<(), EasyError> {
    fs::create_dir_all(output_dir).map_err(io_err)?;
    let css_path = output_dir.join("style.css");
    if !css_path.exists() {
        write_text(&css_path, &style_sheet(opts))?;
    }
    let diffs = compare_nodes(&new_file.node, &old_file.node, opts.png_comparison);
    let mut tooltips = opts.tooltips.as_ref().map(TooltipCollector::new);
    let (page, row) = output_file(
        &[new_file],
        &[old_file],
        &new_file.kind,
        &diffs,
        output_dir,
        opts,
        clock,
        assets,
        tooltips.as_mut(),
    )?;
    index.index_rows.push_str(&row);
    index.pages.push(page);
    if let Some(collected) = tooltips {
        index.tooltip_ids.extend(collected.into_ids());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn output_file(
    files_new: &[&EasyFile],
    files_old: &[&EasyFile],
    kind: &str,
    diffs: &[EasyDiff],
    output_dir: &Path,
    opts: &EasyOptions,
    clock: &dyn Clock,
    assets: Option<&dyn AssetSink>,
    mut tooltips: Option<&mut TooltipCollector>,
) -> Result<(PageReport, String), EasyError> {
    // 파일명 충돌 시 `{type}_{i}.html`.
    let mut html_path = output_dir.join(format!("{kind}.html"));
    let mut i = 1;
    while html_path.exists() {
        html_path = output_dir.join(format!("{kind}_{i}.html"));
        i += 1;
    }

    let mut s = String::new();
    s.push_str(UTF8_BOM);
    s.push_str("<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Transitional//EN\" \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd\">");
    s.push_str(NL);
    s.push_str("<html>");
    s.push_str(NL);
    s.push_str("<head>");
    s.push_str(NL);
    s.push_str("<meta http-equiv=\"content-type\" content=\"text/html;charset=utf-8\">");
    s.push_str(NL);
    push_line(
        &mut s,
        format_args!(
            "<title>{} {}\u{2190}{}</title>",
            markup_text(kind),
            files_new[0].merged_version(),
            files_old[0].merged_version()
        ),
    );
    s.push_str("<link type=\"text/css\" rel=\"stylesheet\" href=\"style.css\" />");
    s.push_str(NL);
    s.push_str("</head>");
    s.push_str(NL);
    s.push_str("<body>");
    s.push_str(NL);
    s.push_str("<p class=\"wzf\">");
    s.push_str(NL);
    s.push_str("<table>");
    s.push_str(NL);
    s.push_str("<tr><th>&nbsp;</th><th>파일명</th><th>용량</th><th>버전</th></tr>");
    s.push_str(NL);

    let new_names = join_file_info(files_new, |m| markup_text(&m.file_name).into_owned());
    let new_sizes = join_file_info(files_new, |m| format_number(m.file_size as i64));
    let new_versions = files_new
        .iter()
        .map(|f| f.merged_version().to_string())
        .collect::<Vec<_>>()
        .join("<br/>");
    push_line(
        &mut s,
        format_args!(
            "<tr><td>신버전</td><td>{new_names}</td><td>{new_sizes}</td><td>{new_versions}</td></tr>"
        ),
    );

    let old_names = join_file_info(files_old, |m| markup_text(&m.file_name).into_owned());
    let old_sizes = join_file_info(files_old, |m| format_number(m.file_size as i64));
    let old_versions = files_old
        .iter()
        .map(|f| f.merged_version().to_string())
        .collect::<Vec<_>>()
        .join("<br/>");
    push_line(
        &mut s,
        format_args!(
            "<tr><td>구버전</td><td>{old_names}</td><td>{old_sizes}</td><td>{old_versions}</td></tr>"
        ),
    );

    push_line(
        &mut s,
        format_args!(
            "<tr><td>현재시각</td><td colspan='3'>{}</td></tr>",
            clock.now()
        ),
    );

    let mut option_items = Vec::new();
    if opts.output_png {
        option_items.push("-OutputPng".to_string());
    }
    if opts.output_added_img {
        option_items.push("-OutputAddedImg".to_string());
    }
    if opts.output_removed_img {
        option_items.push("-OutputRemovedImg".to_string());
    }
    option_items.push(format!(
        "-PngComparison {}",
        png_comparison_name(opts.png_comparison)
    ));
    if opts.resolve_png_link {
        option_items.push("-ResolvePngLink".to_string());
    }
    push_line(
        &mut s,
        format_args!(
            "<tr><td>옵션</td><td colspan='3'>{}</td></tr>",
            option_items.join("<br/>")
        ),
    );
    s.push_str("</table>");
    s.push_str(NL);
    s.push_str("</p>");
    s.push_str(NL);

    // 1) 메뉴 행 + 카운트.
    let mut sb: [String; 3] = Default::default();
    let mut count = [0usize; 6];
    let diff_str = ["변경", "추가", "제거"];
    for diff in diffs {
        let idx = match diff.diff_type {
            EasyDiffType::Changed => 0,
            EasyDiffType::Append => 1,
            EasyDiffType::Remove => 2,
        };
        let detail = match diff.diff_type {
            EasyDiffType::Changed => format!(
                "<a name=\"m_{idx}_{}\" href=\"#a_{idx}_{}\">{}</a>",
                count[idx],
                count[idx],
                markup_text(&diff.menu_path)
            ),
            EasyDiffType::Append => {
                if opts.output_added_img {
                    format!(
                        "<a name=\"m_{idx}_{}\" href=\"#a_{idx}_{}\">{}</a>",
                        count[idx],
                        count[idx],
                        markup_text(&diff.menu_path)
                    )
                } else {
                    markup_text(&diff.menu_path).into_owned()
                }
            }
            EasyDiffType::Remove => {
                if opts.output_removed_img {
                    format!(
                        "<a name=\"m_{idx}_{}\" href=\"#a_{idx}_{}\">{}</a>",
                        count[idx],
                        count[idx],
                        markup_text(&diff.menu_path)
                    )
                } else {
                    markup_text(&diff.menu_path).into_owned()
                }
            }
        };
        sb[idx].push_str("<tr><td>");
        sb[idx].push_str(&detail);
        sb[idx].push_str("</td></tr>");
        sb[idx].push_str(NL);
        count[idx] += 1;
    }

    // 2) 카운트를 3..6으로 복사한 뒤 0..3을 리셋.
    count[3] = count[0];
    count[4] = count[1];
    count[5] = count[2];
    let total = [count[3], count[4], count[5]];
    count[0] = 0;
    count[1] = 0;
    count[2] = 0;

    for (idx, rows) in sb.iter().enumerate() {
        push_line(&mut s, format_args!("<table class=\"lst{idx}\">"));
        push_line(
            &mut s,
            format_args!(
                "<tr><th><a name=\"m_{idx}\">{}:{}</a></th></tr>",
                diff_str[idx], total[idx]
            ),
        );
        s.push_str(rows);
        s.push_str("</table>");
        s.push_str(NL);
    }

    // 3) 이미지 테이블. 이미지·사운드 파일과 그 링크는 `{page}_files` 폴더 기준이다
    //    (원본 `CompareImg`/`OutputImg` 에 넘기는 `srcDirPath`). 실제 파일은 AssetSink 가 쓴다.
    let stem = html_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| kind.to_string());
    let src_dir = output_dir.join(format!("{stem}_files"));
    if opts.output_png {
        let _ = fs::create_dir_all(&src_dir);
    }

    let mut asset_names = AssetNames::default();
    for diff in diffs {
        match diff.diff_type {
            EasyDiffType::Changed => {
                if let (Some(img_new), Some(img_old)) = (&diff.new_image_root, &diff.old_image_root)
                {
                    let anchor = format!("a_0_{}", count[0]);
                    let menu_anchor = format!("m_0_{}", count[0]);
                    render_img_table(
                        &mut s,
                        Some(img_new),
                        Some(img_old),
                        crate::tooltip_ids::NewOld {
                            new: diff.new_path_to_file.as_str(),
                            old: diff.old_path_to_file.as_str(),
                        },
                        &mut asset_names,
                        &anchor,
                        &menu_anchor,
                        &src_dir,
                        opts,
                        assets,
                        None,
                        tooltips.as_deref_mut(),
                    );
                }
                count[0] += 1;
            }
            EasyDiffType::Append if opts.output_added_img => {
                if let Some(img_new) = &diff.new_image_root {
                    let anchor = format!("a_1_{}", count[1]);
                    let menu_anchor = format!("m_1_{}", count[1]);
                    render_img_table(
                        &mut s,
                        Some(img_new),
                        None,
                        crate::tooltip_ids::NewOld {
                            new: diff.new_path_to_file.as_str(),
                            old: diff.new_path_to_file.as_str(),
                        },
                        &mut asset_names,
                        &anchor,
                        &menu_anchor,
                        &src_dir,
                        opts,
                        assets,
                        Some(EasyDiffType::Append),
                        tooltips.as_deref_mut(),
                    );
                }
                count[1] += 1;
            }
            EasyDiffType::Remove if opts.output_removed_img => {
                if let Some(img_old) = &diff.old_image_root {
                    let anchor = format!("a_2_{}", count[2]);
                    let menu_anchor = format!("m_2_{}", count[2]);
                    render_img_table(
                        &mut s,
                        None,
                        Some(img_old),
                        crate::tooltip_ids::NewOld {
                            new: diff.old_path_to_file.as_str(),
                            old: diff.old_path_to_file.as_str(),
                        },
                        &mut asset_names,
                        &anchor,
                        &menu_anchor,
                        &src_dir,
                        opts,
                        assets,
                        Some(EasyDiffType::Remove),
                        tooltips.as_deref_mut(),
                    );
                }
                count[2] += 1;
            }
            _ => {}
        }
    }

    s.push_str("</body>");
    s.push_str(NL);
    s.push_str("</html>");
    s.push_str(NL);

    write_text(&html_path, &s)?;

    // 인덱스 행 (`OutputFile` 마지막 부분). 링크는 실제로 쓴 파일 이름을 가리킨다. 원본은
    // 이름이 겹쳐 `{type}_{i}.html` 로 쓴 때에도 `{type}.html` 을 가리켜, 같은 폴더에 다시
    // 쓰면 새 인덱스가 옛 쪽을 열었다.
    let page = html_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| format!("{kind}.html"));
    // 링크는 파일 이름을 경로 조각으로 바꾼다(`Map#Test.html` 의 `#` 가 조각 시작이 되지 않게).
    let page = path_segment(&page);
    let kind_text = markup_text(kind);
    let mut row = String::new();
    let _ = write!(
        row,
        "<tr><td><a href=\"{page}\">{kind_text}.wz</a></td><td>{}</td><td>{}</td><td><a href=\"{page}#m_0\">{}</a></td><td><a href=\"{page}#m_1\">{}</a></td><td><a href=\"{page}#m_2\">{}</a></td></tr>",
        join_file_info(files_new, |m| format_number(m.file_size as i64)),
        join_file_info(files_old, |m| format_number(m.file_size as i64)),
        total[0],
        total[1],
        total[2]
    );
    row.push_str(NL);

    let report = PageReport {
        kind: kind.to_string(),
        path: html_path,
        changed: total[0],
        added: total[1],
        removed: total[2],
    };
    Ok((report, row))
}

fn join_file_info(files: &[&EasyFile], extractor: fn(&FileMeta) -> String) -> String {
    files
        .iter()
        .flat_map(|f| f.file_info(extractor))
        .collect::<Vec<_>>()
        .join("<br/>")
}

/// 한 쪽(`{page}_files`)에서 이미 쓴 그림·소리 파일. 파일 이름이 정해진 뒤(`\\`→`.`, 금지 글자 정리,
/// 해시)에 예약하므로, 정리하면 같아지는 두 경로나 원래 이름이 `icon~1` 인 마디와도 겹치지 않는다.
/// 같은 이름 형제(같은 이름의 이미지 둘, 이미지 안 같은 이름 마디 둘)는 두 번째부터 이름 끝에 `~1`,
/// `~2` … 중 아직 안 쓴 것을 붙인다. 처음 나온 이름은 그대로라 보통은 원본과 같은 이름이다.
/// 그림·소리를 실제로 낼 때(`output_png`)만 예약한다.
///
/// 파일 시스템이 같은 파일로 보는 이름은 같은 이름으로 본다: 대소문자만 다른 이름(NTFS, 기본 macOS
/// 볼륨)과 유니코드 조합 방식만 다른 이름(APFS 는 NFC·NFD 를 같은 이름으로 본다). 예약 열쇠는 NFC 로
/// 맞춘 뒤 소문자로 접고 다시 대문자로 바꾼다. 소문자 접기가 APFS 처럼 `ß`·`ẞ` 를 하나로, 대문자가
/// NTFS 처럼 `ſ`·`s`, `µ`·`μ` 를 하나로 모은다. 파일 이름 표기는 처음 쓴 대로 둔다.
///
/// 파일 이름 한 조각은 어느 OS 에서도 255 바이트를 넘을 수 없으므로, 예약한 이름이 넘으면(딱 맞는
/// 이름에 `~1` 이 붙었거나 처음부터 긴 이름) 해시 이름으로 다시 예약한다.
#[derive(Default)]
struct AssetNames {
    taken: std::collections::HashSet<String>,
    /// 이름마다 다음에 붙여 볼 번호.
    next: std::collections::HashMap<String, usize>,
}

/// 파일 이름 한 조각의 바이트 상한(NTFS·APFS·ext4).
const FILE_NAME_MAX: usize = 255;

impl AssetNames {
    /// 예약 집합의 열쇠: 폴더와 이름을 이은 경로를 NFC 로 맞추고, 소문자로 접은 뒤 대문자로.
    fn key(dir: &Path, name: &str) -> String {
        use unicode_normalization::UnicodeNormalization;
        let folded = dir
            .join(name)
            .to_string_lossy()
            .nfc()
            .collect::<String>()
            .to_lowercase()
            .to_uppercase();
        // 대소문자를 바꾸면 조합이 풀릴 수 있어 한 번 더 맞춘다.
        folded.nfc().collect()
    }

    /// `dir` 안에서 `stem` + `suffix` 를 예약해 파일 이름을 돌려준다. 그 이름이 [`FILE_NAME_MAX`] 를
    /// 넘으면 `hashed()`(해시 줄기) + `suffix` 로 다시 예약한다(처음 예약한 이름은 쓰지 않는다).
    fn reserve(
        &mut self,
        dir: &Path,
        stem: &str,
        suffix: &str,
        hashed: impl FnOnce() -> String,
    ) -> String {
        let name = self.reserve_name(dir, stem, suffix);
        if name.len() <= FILE_NAME_MAX {
            return name;
        }
        self.reserve_name(dir, &hashed(), suffix)
    }

    fn reserve_name(&mut self, dir: &Path, stem: &str, suffix: &str) -> String {
        let plain = format!("{stem}{suffix}");
        let plain_key = Self::key(dir, &plain);
        if self.taken.insert(plain_key.clone()) {
            return plain;
        }
        let next = self.next.entry(plain_key).or_insert(1);
        loop {
            let candidate = format!("{stem}~{next}{suffix}");
            *next += 1;
            if self.taken.insert(Self::key(dir, &candidate)) {
                return candidate;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_img_table(
    s: &mut String,
    img_new: Option<&EasyNode>,
    img_old: Option<&EasyNode>,
    img_names: crate::tooltip_ids::NewOld<&str>,
    asset_names: &mut AssetNames,
    anchor_name: &str,
    menu_anchor_name: &str,
    output_dir: &Path,
    opts: &EasyOptions,
    assets: Option<&dyn AssetSink>,
    flattened: Option<EasyDiffType>,
    mut tooltips: Option<&mut TooltipCollector>,
) {
    let (img_name, old_img_name) = (img_names.new, img_names.old);
    // `None` = CompareImg (양쪽), `Some` = OutputImg (한쪽 펼침).
    let diffs = match (img_new, img_old, flattened) {
        (Some(new), Some(old), None) => compare_nodes(new, old, opts.png_comparison),
        (Some(new), None, Some(t)) => flatten_subtree(new, t),
        (None, Some(old), Some(t)) => flatten_subtree(old, t),
        _ => Vec::new(),
    };
    let flattened = flattened.is_some();

    let mut rows = String::new();
    let mut count = [0usize; 3];
    for diff in &diffs {
        let idx = match diff.diff_type {
            EasyDiffType::Changed => 0usize,
            EasyDiffType::Append => 1,
            EasyDiffType::Remove => 2,
        };
        let (full_path, inner_path_to_file) = diff.side_path();
        // 이미지 안 노드의 `FullPathToFile` 은 `OwnerNode` 를 거쳐 파일까지 올라간다. 이미지 안 경로는
        // 이미지 이름부터 시작하므로, 이미지 자신의 경로(`img_name`)에서 이미지 이름을 뺀 앞부분을 붙인다.
        // 이름만으로 고르면 다른 폴더의 같은 이름 이미지가 같은 PNG 파일을 덮어쓴다.
        let file_path = match img_name.rsplit_once('\\') {
            Some((parent, _)) => join_path(parent, inner_path_to_file),
            None => inner_path_to_file.to_string(),
        };
        let full_path_to_file = file_path.as_str();
        if let Some(collector) = tooltips.as_deref_mut() {
            // 원본은 행마다 새·옛 노드(`NodeNew`·`NodeOld`, 펼친 이미지는 한쪽)를 본다. 경로는 그
            // 쪽 이미지 경로에서 잇는다(파일 이름이 다른 두 파일이면 쪽마다 다르다).
            let side_path = |present: bool, image: &str, inner: &str| {
                present.then(|| match image.rsplit_once('\\') {
                    Some((parent, _)) => join_path(parent, inner),
                    None => inner.to_string(),
                })
            };
            let new_path = side_path(diff.new_present, img_name, &diff.new_path_to_file);
            let old_path = side_path(diff.old_present, old_img_name, &diff.old_path_to_file);
            collector.collect_sides(
                crate::tooltip_ids::NewOld {
                    new: img_name,
                    old: old_img_name,
                },
                new_path.as_deref().map(|path_to_file| TooltipNode {
                    path_to_file,
                    value: diff.new_value.as_ref(),
                }),
                old_path.as_deref().map(|path_to_file| TooltipNode {
                    path_to_file,
                    value: diff.old_value.as_ref(),
                }),
                diff.diff_type == EasyDiffType::Changed,
            );
        }
        let _ = write!(rows, "<tr class=\"r{idx}\">");
        let _ = write!(
            rows,
            "<td>{}</td>",
            if full_path.is_empty() {
                " ".into()
            } else {
                markup_text(full_path)
            }
        );
        if flattened {
            // `OutputImg` 는 2열만 출력한다 (`new` 또는 `old` 한쪽).
            let text = match diff.diff_type {
                EasyDiffType::Remove => output_node_value(
                    full_path_to_file,
                    diff.old_value.as_ref(),
                    diff.old_present,
                    diff.old_link.as_ref(),
                    0,
                    AssetSide::Old,
                    output_dir,
                    opts,
                    assets,
                    asset_names,
                ),
                _ => output_node_value(
                    full_path_to_file,
                    diff.new_value.as_ref(),
                    diff.new_present,
                    diff.new_link.as_ref(),
                    0,
                    AssetSide::New,
                    output_dir,
                    opts,
                    assets,
                    asset_names,
                ),
            };
            let _ = write!(rows, "<td>{}</td>", text.unwrap_or_else(|| " ".to_string()));
            rows.push_str("</tr>");
            rows.push_str(NL);
            count[idx] += 1;
            continue;
        }
        let new_text = output_node_value(
            full_path_to_file,
            diff.new_value.as_ref(),
            diff.new_present,
            diff.new_link.as_ref(),
            0,
            AssetSide::New,
            output_dir,
            opts,
            assets,
            asset_names,
        );
        let old_text = output_node_value(
            full_path_to_file,
            diff.old_value.as_ref(),
            diff.old_present,
            diff.old_link.as_ref(),
            1,
            AssetSide::Old,
            output_dir,
            opts,
            assets,
            asset_names,
        );
        let _ = write!(
            rows,
            "<td>{}</td>",
            new_text.unwrap_or_else(|| " ".to_string())
        );
        let _ = write!(
            rows,
            "<td>{}</td>",
            old_text.unwrap_or_else(|| " ".to_string())
        );
        rows.push_str("</tr>");
        rows.push_str(NL);
        count[idx] += 1;
    }

    if flattened {
        push_line(s, format_args!("<table class=\"img\">"));
        push_line(
            s,
            format_args!(
                "<tr><th colspan=\"2\"><a name=\"{anchor_name}\">{}</a></th></tr>",
                markup_text(img_name)
            ),
        );
        s.push_str(&rows);
        push_line(
            s,
            format_args!(
                "<tr><td colspan=\"2\"><a href=\"#{menu_anchor_name}\">돌아가기</a></td></tr>"
            ),
        );
        s.push_str("</table>");
        s.push_str(NL);
        return;
    }

    let no_change = if diffs.is_empty() { " noChange" } else { "" };
    push_line(s, format_args!("<table class=\"img{no_change}\">"));
    push_line(
        s,
        format_args!(
            "<tr><th colspan=\"3\"><a name=\"{anchor_name}\">{}</a> 변경:{} 추가:{} 제거:{}</th></tr>",
            markup_text(img_name),
            count[0],
            count[1],
            count[2]
        ),
    );
    s.push_str(&rows);
    push_line(
        s,
        format_args!(
            "<tr><td colspan=\"3\"><a href=\"#{menu_anchor_name}\">돌아가기</a></td></tr>"
        ),
    );
    s.push_str("</table>");
    s.push_str(NL);
}

/// `OutputImg` 의 재귀 펼침.
fn flatten_subtree(node: &EasyNode, diff_type: EasyDiffType) -> Vec<EasyDiff> {
    fn walk(node: &EasyNode, path: &str, diff_type: EasyDiffType, out: &mut Vec<EasyDiff>) {
        let (new_value, old_value) = match diff_type {
            EasyDiffType::Remove => (None, node.value.clone()),
            _ => (node.value.clone(), None),
        };
        let (new_path, old_path) = match diff_type {
            EasyDiffType::Remove => (String::new(), path.to_string()),
            _ => (path.to_string(), String::new()),
        };
        let link = node.link.as_ref().and_then(|l| l.value.clone());
        let (new_link, old_link) = if diff_type == EasyDiffType::Remove {
            (None, link)
        } else {
            (link, None)
        };
        let (new_present, old_present) = if diff_type == EasyDiffType::Remove {
            (false, true)
        } else {
            (true, false)
        };
        out.push(EasyDiff {
            diff_type,
            new_present,
            old_present,
            new_path_to_file: if diff_type == EasyDiffType::Remove {
                String::new()
            } else {
                path.to_string()
            },
            old_path_to_file: if diff_type == EasyDiffType::Remove {
                path.to_string()
            } else {
                String::new()
            },
            new_path,
            old_path,
            new_value,
            old_value,
            new_link,
            old_link,
            new_image_root: None,
            old_image_root: None,
            menu_path: path.to_string(),
        });
        let mut children = node.children.clone();
        children.sort_by(|a, b| wz_core::text::natural_cmp(&a.name, &b.name));
        for child in &children {
            walk(child, &join_path(path, &child.name), diff_type, out);
        }
    }
    let mut out = Vec::new();
    walk(node, &node.name, diff_type, &mut out);
    out
}

/// `EasyComparer.OutputNodeValue`.
#[allow(clippy::too_many_arguments)]
fn output_node_value(
    full_path: &str,
    value: Option<&EasyValue>,
    present: bool,
    link: Option<&EasyValue>,
    col: usize,
    side: AssetSide,
    output_dir: &Path,
    opts: &EasyOptions,
    assets: Option<&dyn AssetSink>,
    names: &mut AssetNames,
) -> Option<String> {
    if !present {
        return None;
    }
    if let Some(link) = link {
        let inner = output_node_value(
            full_path,
            Some(link),
            true,
            None,
            col,
            side,
            output_dir,
            opts,
            assets,
            names,
        )
        .unwrap_or_default();
        return Some(format!("(link) {inner}"));
    }
    let Some(value) = value else {
        // 원본 `switch (value.Value)` 의 default: 값이 null 인 디렉터리.
        return Some("<span title=\"\"></span>".to_string());
    };
    match value {
        EasyValue::Value(NodeValue::Canvas(png)) => {
            if opts.output_png {
                let col_name = match col {
                    0 => "new".to_string(),
                    1 => "old".to_string(),
                    n => n.to_string(),
                };
                let path_stem = full_path.replace('\\', ".");
                let suffix = format!("_{col_name}.png");
                let canvas = "_Canvas";
                let hashed = opts.hash_png_file_name
                    || (opts.windows && path_stem.len() + suffix.len() > 255);
                let stem = if hashed {
                    md5_hex(&path_stem)
                } else {
                    sanitize_file_name(&path_stem)
                };

                let output_dir_name = output_dir
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                let is_canvas = stem.contains(canvas);
                let mut dir = output_dir.to_path_buf();
                if is_canvas {
                    dir = output_dir.join(canvas);
                    let _ = fs::create_dir_all(&dir);
                }
                // 255 바이트를 넘는 이름은 해시 이름으로 다시 예약한다([`AssetNames`]).
                let file_name = names.reserve(&dir, &stem, &suffix, || md5_hex(&path_stem));
                if let Some(sink) = assets {
                    sink.save_png(&dir.join(&file_name), side, png);
                }
                // 링크의 폴더·파일 조각은 경로 조각으로 인코딩한다(`#`·`&`·공백 등). 원본은 폴더를 그대로,
                // 파일 이름을 `UrlEncode` 해 공백이 `+` 가 되는데, 경로에서 `+` 는 글자 그대로라 파일을 못
                // 찾는다. 그래서 파일 이름의 공백만 `%20` 으로 바꾼다. 보통 이름은 원본과 같은 바이트다.
                let output_dir_name = path_segment(&output_dir_name);
                let prefix = if is_canvas {
                    // 원본 `Path.Combine(outputDirName, canvas)`.
                    format!("{output_dir_name}{}{canvas}", std::path::MAIN_SEPARATOR)
                } else {
                    output_dir_name.into_owned()
                };
                Some(format!(
                    "<img src=\"{prefix}/{}\" />",
                    url_encode(&file_name).replace('+', "%20")
                ))
            } else {
                Some(format!(
                    "PNG {}*{} ({}B)",
                    png.width, png.height, png.data_len
                ))
            }
        }
        EasyValue::Value(NodeValue::Uol(uol)) => Some(format!("(uol) {uol}")),
        EasyValue::Value(NodeValue::Vector(v)) => Some(format!("({}, {})", v.x, v.y)),
        EasyValue::Value(NodeValue::Sound(sound)) => {
            if opts.output_png {
                let col_name = match col {
                    0 => "new".to_string(),
                    1 => "old".to_string(),
                    n => n.to_string(),
                };
                let path_stem = full_path.replace('\\', ".");
                let stem = remove_invalid_chars(&path_stem);
                let file_path =
                    names.reserve(output_dir, &stem, &format!("_{col_name}.mp3"), || {
                        md5_hex(&path_stem)
                    });

                if let Some(sink) = assets {
                    sink.save_sound(&output_dir.join(&file_path), side, sound);
                }
                let dir_name = output_dir
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                Some(format!(
                    "<audio controls src=\"{}/{}\" type=\"audio/mpeg\">오디오 {}ms\n</audio>",
                    path_segment(&dir_name),
                    path_segment(&file_path),
                    sound.duration
                ))
            } else {
                Some(format!("오디오 {}ms", sound.duration))
            }
        }
        EasyValue::Value(NodeValue::Convex(points)) => Some(format!(
            "convex {}",
            points
                .iter()
                .map(|v| format!("({},{})", v.x, v.y))
                .collect::<Vec<_>>()
                .join(" ")
        )),
        EasyValue::Value(NodeValue::RawData(raw)) => Some(format!("rawdata {} bytes", raw.len)),
        EasyValue::Value(NodeValue::Video(video)) => Some(format!("video {} bytes", video.len)),
        EasyValue::Image { .. } => Some("(img)".to_string()),
        other => {
            let (title, text) = match other {
                EasyValue::Value(v) => (clr_type_name(v), node_value_to_string(v)),
                EasyValue::Image { .. } => unreachable!(),
            };
            Some(format!(
                "<span title=\"{title}\">{}</span>",
                html_encode(&text)
            ))
        }
    }
}

/// `value.Value.GetType().Name` 에 해당하는 CLR 이름.
fn clr_type_name(v: &NodeValue) -> &'static str {
    match v {
        NodeValue::Null => "",
        NodeValue::Short(_) => "Int16",
        NodeValue::Int(_) => "Int32",
        NodeValue::Long(_) => "Int64",
        NodeValue::Uint(_) => "UInt32",
        NodeValue::Float(_) => "Single",
        NodeValue::Double(_) => "Double",
        NodeValue::Bool(_) => "Boolean",
        NodeValue::Str(_) => "String",
        NodeValue::Uol(_) => "Wz_Uol",
        NodeValue::Vector(_) => "Wz_Vector",
        NodeValue::Canvas(_) => "Wz_Png",
        NodeValue::RawData(_) => "Wz_RawData",
        NodeValue::Video(_) => "Wz_Video",
        NodeValue::Sound(_) => "Wz_Sound",
        NodeValue::Convex(_) => "Wz_Convex",
    }
}

/// `Convert.ToString(value)` 의 등가.
fn node_value_to_string(v: &NodeValue) -> String {
    match v {
        NodeValue::Null => String::new(),
        NodeValue::Short(v) => v.to_string(),
        NodeValue::Int(v) => v.to_string(),
        NodeValue::Long(v) => v.to_string(),
        NodeValue::Uint(v) => v.to_string(),
        NodeValue::Float(v) => format!("{v}"),
        NodeValue::Double(v) => format!("{v}"),
        NodeValue::Bool(v) => if *v { "True" } else { "False" }.to_string(),
        NodeValue::Str(s) | NodeValue::Uol(s) => s.to_string(),
        // 아래는 전용 분기에서 처리되므로 도달하지 않는다.
        NodeValue::Vector(v) => format!("({}, {})", v.x, v.y),
        NodeValue::Canvas(p) => format!("PNG {}*{} ({}B)", p.width, p.height, p.data_len),
        NodeValue::RawData(r) => format!("rawdata {} bytes", r.len),
        NodeValue::Video(v) => format!("video {} bytes", v.len),
        NodeValue::Sound(s) => format!("오디오 {}ms", s.duration),
        NodeValue::Convex(p) => format!("convex {}", p.len()),
    }
}

/// 파일 이름 하나를 상대 URL 의 경로 조각으로 바꾼다. 경로·속성을 깨는 글자(`%`·`#`·`?`·공백·
/// `"`·`'`·`<`·`>`·`&`·`\`·제어 문자)만 `%XX` 로 바꾸고, 나머지(영숫자·`_`·`.`·한글 등)는 그대로라
/// 보통 이름(`Character.html`)은 원본과 같은 바이트다. `url_encode` 와 달리 공백을 `+` 로 쓰지 않는다.
fn path_segment(name: &str) -> std::borrow::Cow<'_, str> {
    let unsafe_char = |c: char| {
        matches!(
            c,
            '%' | '#' | '?' | ' ' | '"' | '\'' | '<' | '>' | '&' | '\\'
        ) || c.is_control()
    };
    if !name.contains(unsafe_char) {
        return name.into();
    }
    let mut out = String::with_capacity(name.len() + 8);
    for c in name.chars() {
        if unsafe_char(c) {
            let mut buf = [0u8; 4];
            for byte in c.encode_utf8(&mut buf).bytes() {
                let _ = write!(out, "%{byte:02X}");
            }
        } else {
            out.push(c);
        }
    }
    out.into()
}

/// 경로·이름을 HTML 에 글자로 넣는다. 원본은 경로를 그대로 쓰지만 이름(Unity TextAsset 의 JSON 키,
/// Unity 분류 폴더 이름 등)에 `<`·`&` 가 들면 마크업이 되므로 그 네 글자만 바꾼다. 그 밖의 글자는
/// 원본과 같은 바이트다.
fn markup_text(s: &str) -> std::borrow::Cow<'_, str> {
    if !s.contains(['&', '<', '>', '"']) {
        return s.into();
    }
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out.into()
}

/// `WebUtility.HtmlEncode`.
pub fn html_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if ('\u{a0}'..='\u{ff}').contains(&c) => {
                let _ = write!(out, "&#{};", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

/// `WebUtility.UrlEncode`.
///
/// 비예약 문자 `A-Z a-z 0-9 - _ . ! * ( )` 만 그대로 두고, 공백은 `+`,
/// 나머지는 UTF-8 바이트별 `%XX` (대문자) 로 바꾼다.
pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'*'
            | b'('
            | b')' => out.push(b as char),
            b' ' => out.push('+'),
            other => {
                let _ = write!(out, "%{other:02X}");
            }
        }
    }
    out
}

/// Windows `Path.GetInvalidFileNameChars()`.
const WINDOWS_INVALID: &[char] = &[
    '\u{0}', '\u{1}', '\u{2}', '\u{3}', '\u{4}', '\u{5}', '\u{6}', '\u{7}', '\u{8}', '\u{9}',
    '\u{a}', '\u{b}', '\u{c}', '\u{d}', '\u{e}', '\u{f}', '\u{10}', '\u{11}', '\u{12}', '\u{13}',
    '\u{14}', '\u{15}', '\u{16}', '\u{17}', '\u{18}', '\u{19}', '\u{1a}', '\u{1b}', '\u{1c}',
    '\u{1d}', '\u{1e}', '\u{1f}', '"', '<', '>', '|', ':', '*', '?', '\\', '/',
];

fn sanitize_file_name(name: &str) -> String {
    name.chars()
        .map(|c| if WINDOWS_INVALID.contains(&c) { '_' } else { c })
        .collect()
}

fn remove_invalid_chars(name: &str) -> String {
    name.chars()
        .filter(|c| !WINDOWS_INVALID.contains(c))
        .collect()
}

/// MD5 16진 소문자. 원본 `ToHexString(MD5Hash(text))`.
pub fn md5_hex(text: &str) -> String {
    use md5::{Digest, Md5};
    let mut hasher = Md5::new();
    hasher.update(text.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `CreateStyleSheet` 의 CSS 바이트.
pub fn style_sheet(opts: &EasyOptions) -> String {
    let mut css = String::new();
    css.push_str(UTF8_BOM);
    push_line(
        &mut css,
        format_args!(
            "body {{ font-size:12px; background-color:{}; color:{}; }}",
            opts.color(0),
            opts.color(1)
        ),
    );
    push_line(&mut css, format_args!("a {{ color:{}; }}", opts.color(8)));
    push_line(&mut css, format_args!("p.wzf {{ }}"));
    push_line(
        &mut css,
        format_args!("table, tr, th, td {{ border:1px solid #ff8000; border-collapse:collapse; }}"),
    );
    push_line(&mut css, format_args!("table {{ margin-bottom:16px; }}"));
    push_line(&mut css, format_args!("th {{ text-align:left; }}"));
    push_line(&mut css, format_args!("table.lst0 {{ }}"));
    push_line(&mut css, format_args!("table.lst1 {{ }}"));
    push_line(&mut css, format_args!("table.lst2 {{ }}"));
    push_line(&mut css, format_args!("table.img {{ }}"));
    push_line(
        &mut css,
        format_args!(
            "table.img tr.r0 {{ background-color:{}; color:{}; }}",
            opts.color(2),
            opts.color(5)
        ),
    );
    push_line(
        &mut css,
        format_args!(
            "table.img tr.r1 {{ background-color:{}; color:{}; }}",
            opts.color(3),
            opts.color(6)
        ),
    );
    push_line(
        &mut css,
        format_args!(
            "table.img tr.r2 {{ background-color:{}; color:{}; }}",
            opts.color(4),
            opts.color(7)
        ),
    );
    push_line(
        &mut css,
        format_args!("table.img.noChange {{ display:none; }}"),
    );
    css
}

fn png_comparison_name(p: PngComparison) -> &'static str {
    match p {
        PngComparison::SizeOnly => "SizeOnly",
        PngComparison::SizeAndDataLength => "SizeAndDataLength",
        PngComparison::Pixel => "Pixel",
    }
}

/// .NET `ToString("N0")` (천 단위 쉼표).
fn format_number(v: i64) -> String {
    let neg = v < 0;
    let digits = v.unsigned_abs().to_string();
    let mut s = String::new();
    if neg {
        s.push('-');
    }
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            s.push(',');
        }
        s.push(ch);
    }
    s
}

fn write_text(path: &Path, text: &str) -> Result<(), EasyError> {
    fs::write(path, text.as_bytes()).map_err(io_err)
}

/// `Wz_File.DetectWzType` 포팅. 파일 루트 이름과 자식 이름으로 타입을 정한다.
pub fn detect_wz_type(root_name: &str, child_names: &[String]) -> String {
    let has = |n: &str| child_names.iter().any(|c| c == n);
    if has("smap.img") || has("zmap.img") {
        return "Base".into();
    }
    if has("00002000.img") || has("Accessory") || has("Weapon") {
        return "Character".into();
    }
    if has("BasicEff.img") || has("SetItemInfoEff.img") {
        return "Effect".into();
    }
    if has("Commodity.img") || has("Curse.img") {
        return "Etc".into();
    }
    if has("Cash") || has("Consume") {
        return "Item".into();
    }
    if has("Back") || has("Obj") || has("Physics.img") {
        return "Map".into();
    }
    if has("PQuest.img") || has("QuestData") {
        return "Quest".into();
    }
    if has("Attacktype.img") || has("Recipe_9200.img") {
        return "Skill".into();
    }
    if has("Bgm00.img") || has("BgmUI.img") {
        return "Sound".into();
    }
    if has("MonsterBook.img") || has("EULA.img") {
        return "String".into();
    }
    if has("CashShop.img") || has("UIWindow.img") {
        return "UI".into();
    }

    // 파일명 판정: `^([A-Za-z]+)_?(\d+)?(?:\.wz)?$` → 접두.
    if let Some(prefix) = file_name_prefix(root_name) {
        if let Some(k) = WZ_TYPES
            .iter()
            .find(|k| k.eq_ignore_ascii_case(prefix.as_str()))
        {
            return (*k).to_string();
        }
    }
    "Unknown".into()
}

/// 원본 `Wz_Type` 의 맨 위 타입 이름(`Unknown` 빼고).
pub const WZ_TYPES: &[&str] = &[
    "Base",
    "Character",
    "Effect",
    "Etc",
    "Item",
    "Language",
    "Map",
    "Mob",
    "Morph",
    "Npc",
    "Quest",
    "Reactor",
    "Skill",
    "Sound",
    "String",
    "TamingMob",
    "UI",
];

/// 폴더·팩 이름이 WZ 타입 이름인지(`^([A-Za-z]+)_?(\d+)?$`, 대소문자 무시: `Map`·`Map2`·`Skill001`·
/// `UI_000`·`map`). 타입이면 [`WZ_TYPES`] 의 이름.
#[must_use]
pub fn wz_type_name(name: &str) -> Option<&'static str> {
    let alpha_end = name
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(name.len());
    let (alpha, rest) = name.split_at(alpha_end);
    let digits = rest.strip_prefix('_').unwrap_or(rest);
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    WZ_TYPES
        .iter()
        .copied()
        .find(|ty| ty.eq_ignore_ascii_case(alpha))
}

/// WZ 타입 이름인 조각의 알파벳 부분을 [`WZ_TYPES`] 표기로 바꾼다(번호는 그대로: `map1` → `Map1`,
/// `skill001` → `Skill001`). 타입 이름이 아니면 그대로다. 대소문자를 구분하는 원본 정규식
/// (`^Map\\Map\\Map\d\\…`)이 소문자 폴더 배치에서도 맞게 한다.
#[must_use]
pub fn canonical_wz_type_segment(name: &str) -> std::borrow::Cow<'_, str> {
    let Some(ty) = wz_type_name(name) else {
        return name.into();
    };
    let alpha_end = name
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(name.len());
    if &name[..alpha_end] == ty {
        return name.into();
    }
    format!("{ty}{}", &name[alpha_end..]).into()
}

fn file_name_prefix(name: &str) -> Option<String> {
    let stem = name
        .strip_suffix(".wz")
        .or_else(|| name.strip_suffix(".WZ"))
        .unwrap_or(name);
    let alpha: String = stem
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    if alpha.is_empty() {
        None
    } else {
        Some(alpha)
    }
}

/// `EasyNode` 를 `wz_core::image::Node` 에서 만든다.
///
/// 이 경로는 CLI 처럼 원본 WZ 를 실제로 읽을 때 쓴다. 이미지 엔트리는
/// [`EasyValue::Image`] 로 두고, 내부 트리는 `image_root` 에 넣는다.
pub fn easy_node_from_wz(node: &wz_core::image::Node) -> EasyNode {
    let value = node.value.as_ref().and_then(easy_value_from_image_value);
    EasyNode {
        match_key: None,
        name: node.name.to_string(),
        value,
        link: None,
        image_root: None,
        children: node
            .object_children()
            .iter()
            .map(easy_node_from_wz)
            .collect(),
    }
}

fn easy_value_from_image_value(v: &ImageValue) -> Option<EasyValue> {
    Some(EasyValue::Value(match v {
        // C# WZ Null 노드의 Value 는 null 이다.
        ImageValue::Null => return None,
        ImageValue::Short(x) => NodeValue::Short(*x),
        ImageValue::Int(x) => NodeValue::Int(*x),
        ImageValue::Long(x) => NodeValue::Long(*x),
        ImageValue::Uint(x) => NodeValue::Uint(*x),
        ImageValue::Float(x) => NodeValue::Float(*x),
        ImageValue::Double(x) => NodeValue::Double(*x),
        ImageValue::Bool(x) => NodeValue::Bool(*x),
        ImageValue::Str(s) => NodeValue::Str(s.clone()),
        ImageValue::Uol(s) => NodeValue::Uol(s.clone()),
        ImageValue::Vector(v) => NodeValue::Vector(*v),
        ImageValue::Png(p) => NodeValue::Canvas(p.clone()),
        ImageValue::RawData(r) => NodeValue::RawData(wz_db::RawDataRef {
            offset: r.offset,
            len: r.len,
        }),
        ImageValue::Video(r) => NodeValue::Video(r.clone()),
        ImageValue::Sound(s) => NodeValue::Sound(s.clone()),
        ImageValue::Convex(points) => NodeValue::Convex(points.clone()),
        // 중첩 Property 는 자식으로 펴진다 (`object_children`).
        ImageValue::Property(_) => return None,
    }))
}

/// 디렉터리 트리에서 `.img` 엔트리를 [`EasyNode`] 로 만든다.
///
/// `parse` 는 이미지 오프셋을 받아 내부 트리를 돌려주는 콜백이다. CLI 는
/// `WzArchive::parse_image_at` 을 넘긴다. 파싱 실패는 원본 `TryExtract`
/// 실패와 같이 "내부 트리 없음"으로 처리한다.
pub fn easy_node_from_dir_entry<F>(entry: &wz_core::dirtree::RawEntry, parse: &F) -> EasyNode
where
    F: Fn(u64) -> Option<wz_core::image::Node>,
{
    let name = entry
        .name
        .clone()
        .map(|s| s.to_string())
        .unwrap_or_default();
    // 이미지 안 노드의 경로(`FullPathToFile`)는 이미지 이름부터 시작한다.
    let image_root = entry.offset.and_then(parse).map(|root| {
        let mut node = easy_node_from_wz(&root);
        node.name.clone_from(&name);
        Box::new(node)
    });
    EasyNode {
        match_key: None,
        name,
        value: Some(EasyValue::Image {
            size: entry.data_len as i64,
            checksum: entry.cs32,
        }),
        link: None,
        image_root,
        children: Vec::new(),
    }
}

/// 아카이브를 [`EasyFile`] 로 옮긴다 (CLI/GUI 공유).
///
/// `blocks` 는 하위 디렉터리 블록의 선형 목록이고, 전위 순회로 소비한다.
/// `.img` 내부 트리 파싱 실패는 원본 `TryExtract` 실패와 같이 메타만 남긴다.
pub fn load_easy_file(path: &Path) -> Result<(EasyFile, i32), String> {
    let archive = wz_core::WzArchive::open(path).map_err(|e| e.to_string())?;
    let tree = archive.read_tree().map_err(|e| e.to_string())?;
    let root_name = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "root".to_string());
    let mut cursor = 0;
    let children = build_children(&tree.root, &tree.blocks, &mut cursor, &archive);
    let child_names: Vec<String> = children.iter().map(|c| c.name.clone()).collect();
    let kind = detect_wz_type(&root_name, &child_names);
    let version = archive.detection().profile.wz_version as i32;
    let file_size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| root_name.clone());

    let mut node = EasyNode::new(root_name);
    node.children = children;
    Ok((
        EasyFile {
            kind,
            file_name,
            file_size,
            version,
            merged: Vec::new(),
            sub_files: Vec::new(),
            node,
        },
        version,
    ))
}

fn build_children(
    block: &DirBlock,
    blocks: &[DirBlock],
    cursor: &mut usize,
    archive: &wz_core::WzArchive,
) -> Vec<EasyNode> {
    let mut out = Vec::new();
    for entry in &block.entries {
        let name = entry
            .name
            .clone()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "<unnamed>".to_string());
        if entry.node_type == node_type::DIRECTORY {
            let mut node = EasyNode::new(name);
            if let Some(sub) = blocks.get(*cursor) {
                *cursor += 1;
                node.children = build_children(sub, blocks, cursor, archive);
            }
            out.push(node);
        } else {
            out.push(easy_node_from_dir_entry(entry, &|offset| {
                archive.parse_image_at(offset).ok()
            }));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> EasyOptions {
        EasyOptions::default()
    }

    #[test]
    fn numbers_use_thousands_separator() {
        assert_eq!(format_number(0), "0");
        assert_eq!(format_number(999), "999");
        assert_eq!(format_number(1000), "1,000");
        assert_eq!(format_number(1234567), "1,234,567");
        assert_eq!(format_number(-1234567), "-1,234,567");
    }

    #[test]
    fn wz_type_names_follow_the_original_enum() {
        for (name, ty) in [
            ("Map", Some("Map")),
            ("map", Some("Map")),
            ("Map2", Some("Map")),
            ("Skill001", Some("Skill")),
            ("UI_000", Some("UI")),
            ("UI001", Some("UI")),
            ("Language", Some("Language")),
            ("List", None),
            ("Map backup", None),
            ("Map1x", None),
            ("Mapx", None),
        ] {
            assert_eq!(wz_type_name(name), ty, "{name}");
        }
    }

    /// 인덱스 링크는 파일 이름을 경로 조각으로 인코딩한다(`#` 가 조각 시작이 되지 않게).
    #[test]
    fn page_links_are_path_segments() {
        assert_eq!(path_segment("Character.html"), "Character.html");
        assert_eq!(path_segment("Map#Test.html"), "Map%23Test.html");
        assert_eq!(path_segment("a b&c?.html"), "a%20b%26c%3F.html");
        assert_eq!(path_segment("가.html"), "가.html");
        // `#` 든 분류: 쓴 파일 이름과 인덱스 링크가 맞는다.
        let tree = |w: i32| {
            let mut root = EasyNode::new("Map#Test");
            root.children = vec![dir_with_image("A", w)];
            EasyFile::new("Map#Test", "Map#Test.wz", root)
        };
        let dir = std::env::temp_dir().join(format!(
            "wz_easy_hash_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut report = EasyReport::default();
        easy_compare_files(
            &tree(5),
            &tree(2),
            &dir,
            &mut report,
            &opts(),
            &FixedClock(String::new()),
            None,
        )
        .unwrap();
        let written = report.pages[0].path.clone();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(
            written.file_name().and_then(|n| n.to_str()),
            Some("Map#Test.html")
        );
        assert!(
            report
                .index_rows
                .contains("<a href=\"Map%23Test.html\">Map#Test.wz</a>")
                && report
                    .index_rows
                    .contains("<a href=\"Map%23Test.html#m_0\">"),
            "{}",
            report.index_rows
        );
    }

    /// 같은 이름 형제는 차례로 짝지어, 뒤쪽 것만 바뀌어도 찾는다.
    #[test]
    fn same_named_siblings_pair_in_order() {
        let tree = |second: i32| {
            let mut root = EasyNode::new("Etc");
            root.children = vec![
                EasyNode::with_value("Mob.img", EasyValue::Value(NodeValue::Int(1))),
                EasyNode::with_value("Mob.img", EasyValue::Value(NodeValue::Int(second))),
            ];
            root
        };
        let diffs = compare_nodes(&tree(3), &tree(2), PngComparison::default());
        assert_eq!(diffs.len(), 1, "{diffs:?}");
        assert_eq!(diffs[0].diff_type, EasyDiffType::Changed);
        assert_eq!(
            diffs[0].new_value,
            Some(EasyValue::Value(NodeValue::Int(3)))
        );
        // 한쪽에만 둘째가 있으면 그 하나가 더한 것이다.
        let mut one = tree(2);
        one.children.pop();
        let diffs = compare_nodes(&tree(2), &one, PngComparison::default());
        assert_eq!(diffs.len(), 1, "{diffs:?}");
        assert_eq!(diffs[0].diff_type, EasyDiffType::Append);
    }

    #[test]
    fn type_segments_take_the_original_spelling() {
        assert_eq!(canonical_wz_type_segment("map1"), "Map1");
        assert_eq!(canonical_wz_type_segment("SKILL001"), "Skill001");
        assert_eq!(canonical_wz_type_segment("ui_000"), "UI_000");
        assert_eq!(canonical_wz_type_segment("Map"), "Map");
        assert_eq!(canonical_wz_type_segment("Weapon"), "Weapon");
    }

    #[test]
    fn paths_and_names_are_text_not_markup() {
        assert_eq!(markup_text(r"a\b.img"), r"a\b.img");
        assert_eq!(markup_text(r#"x.img\<b>"&"#), r"x.img\&lt;b&gt;&quot;&amp;");
    }

    #[test]
    fn html_encode_matches_webutility() {
        assert_eq!(
            html_encode("a&b<c>d\"e'f"),
            "a&amp;b&lt;c&gt;d&quot;e&#39;f"
        );
        assert_eq!(html_encode("é"), "&#233;");
        assert_eq!(html_encode("가"), "가");
    }

    #[test]
    fn url_encode_matches_webutility() {
        assert_eq!(url_encode("a b"), "a+b");
        assert_eq!(url_encode("a/b-c_d.e!f*g(h)"), "a%2Fb-c_d.e!f*g(h)");
        assert_eq!(url_encode("가.png"), "%EA%B0%80.png");
    }

    #[test]
    fn md5_hex_matches_known_vector() {
        assert_eq!(md5_hex(""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex("abc"), "900150983cd24fb0d6963f7d28e17f72");
    }

    #[test]
    fn style_sheet_is_exact() {
        let css = style_sheet(&opts());
        // NL은 플랫폼 종속(StreamWriter.WriteLine 동일)이라 expected도 NL 기준이다.
        let mut expected = String::from("\u{feff}");
        expected.push_str("body { font-size:12px; background-color:#FFFFFF; color:#000000; }");
        expected.push_str(NL);
        expected.push_str("a { color:#0000FF; }");
        expected.push_str(NL);
        expected.push_str("p.wzf { }");
        expected.push_str(NL);
        expected
            .push_str("table, tr, th, td { border:1px solid #ff8000; border-collapse:collapse; }");
        expected.push_str(NL);
        expected.push_str("table { margin-bottom:16px; }");
        expected.push_str(NL);
        expected.push_str("th { text-align:left; }");
        expected.push_str(NL);
        expected.push_str("table.lst0 { }");
        expected.push_str(NL);
        expected.push_str("table.lst1 { }");
        expected.push_str(NL);
        expected.push_str("table.lst2 { }");
        expected.push_str(NL);
        expected.push_str("table.img { }");
        expected.push_str(NL);
        expected.push_str("table.img tr.r0 { background-color:#FFF4C4; color:#000000; }");
        expected.push_str(NL);
        expected.push_str("table.img tr.r1 { background-color:#EBF2F8; color:#000000; }");
        expected.push_str(NL);
        expected.push_str("table.img tr.r2 { background-color:#FFFFFF; color:#000000; }");
        expected.push_str(NL);
        expected.push_str("table.img.noChange { display:none; }");
        expected.push_str(NL);
        assert_eq!(css, expected);
    }

    #[test]
    fn virtual_group_merges_files_of_same_type() {
        let mut a = EasyFile::new("Character", "Character_000.wz", EasyNode::new("Character"));
        a.node.children.push(EasyNode::with_value(
            "00002000.img",
            EasyValue::Image {
                size: 1,
                checksum: 2,
            },
        ));
        let mut b = EasyFile::new("Character", "Character_001.wz", EasyNode::new("Character"));
        b.node.children.push(EasyNode::with_value(
            "00002001.img",
            EasyValue::Image {
                size: 3,
                checksum: 4,
            },
        ));

        let groups = build_virtual_groups(&EasyStructure::new(vec![a, b])).unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].1.children.len(), 2);
    }

    #[test]
    fn compare_reports_append_remove_changed() {
        let mut new = EasyNode::new("Character");
        new.children.push(EasyNode::with_value(
            "00002000.img",
            EasyValue::Value(NodeValue::Int(2)),
        ));
        new.children.push(EasyNode::with_value(
            "00002001.img",
            EasyValue::Value(NodeValue::Int(3)),
        ));
        let mut old = EasyNode::new("Character");
        old.children.push(EasyNode::with_value(
            "00002000.img",
            EasyValue::Value(NodeValue::Int(1)),
        ));
        old.children.push(EasyNode::with_value(
            "00002002.img",
            EasyValue::Value(NodeValue::Int(4)),
        ));

        let diffs = compare_nodes(&new, &old, PngComparison::SizeAndDataLength);
        assert_eq!(diffs.len(), 3);
        assert_eq!(diffs[0].diff_type, EasyDiffType::Changed);
        assert_eq!(diffs[0].menu_path, "Character\\00002000.img");
        assert_eq!(diffs[1].diff_type, EasyDiffType::Append);
        assert_eq!(diffs[2].diff_type, EasyDiffType::Remove);
    }

    #[test]
    fn detect_type_from_child_names() {
        assert_eq!(
            detect_wz_type("Character", &["00002000.img".to_string()]),
            "Character"
        );
        assert_eq!(detect_wz_type("003", &["Bgm00.img".to_string()]), "Sound");
        // 파일명 접두가 Wz_Type 이름일 때만 인식한다 (원본과 동일).
        assert_eq!(detect_wz_type("Character_000.wz", &[]), "Character");
        assert_eq!(detect_wz_type("Weapon_000.wz", &[]), "Unknown");
        assert_eq!(detect_wz_type("zzz", &[]), "Unknown");
    }

    #[test]
    fn clock_formats_fixed_value() {
        let c = FixedClock("2026-11-08 12:34:56.789".into());
        assert_eq!(c.now(), "2026-11-08 12:34:56.789");
    }

    #[test]
    fn timestamp_is_injectable() {
        let file_new = EasyFile::new("Map", "Map_000.wz", EasyNode::new("Map"));
        let file_old = EasyFile::new("Map", "Map_000.wz", EasyNode::new("Map"));
        let dir = std::env::temp_dir().join(format!(
            "wz_easy_clock_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut report = EasyReport::default();
        let clock = FixedClock("2026-11-08 12:34:56.789".into());
        easy_compare_files(
            &file_new,
            &file_old,
            &dir,
            &mut report,
            &opts(),
            &clock,
            None,
        )
        .unwrap();
        let html = fs::read_to_string(dir.join("Map.html")).unwrap();
        assert!(
            html.contains("<tr><td>현재시각</td><td colspan='3'>2026-11-08 12:34:56.789</td></tr>")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// 저장 경로·신구를 모으는 [`AssetSink`].
    #[derive(Default)]
    struct Recorder(std::cell::RefCell<Vec<(PathBuf, AssetSide, i32)>>);

    impl AssetSink for Recorder {
        fn save_png(&self, path: &Path, side: AssetSide, png: &PngRef) {
            self.0
                .borrow_mut()
                .push((path.to_path_buf(), side, png.width));
        }
        fn save_sound(&self, path: &Path, side: AssetSide, sound: &SoundRef) {
            self.0
                .borrow_mut()
                .push((path.to_path_buf(), side, sound.duration));
        }
    }

    /// 길이가 `duration` ms 인 소리.
    fn sound(duration: i32) -> SoundRef {
        SoundRef {
            offset: 0,
            data_len: 10,
            duration,
            sound_decl: 0,
            major_type: [0; 16],
            sub_type: [0; 16],
            fixed_size_samples: false,
            temporal_compression: false,
            format_type: [0; 16],
            fmt_ex: Vec::new(),
        }
    }

    /// `dir_with_image` 로 만든 폴더의 각 이미지 안에 `name` 소리(`duration` ms)를 더한다.
    fn with_sound(mut folder: EasyNode, name: &str, duration: i32) -> EasyNode {
        for image in &mut folder.children {
            let root = image.image_root.as_mut().unwrap();
            let mut bgm = EasyNode::new(name);
            bgm.value = Some(EasyValue::Value(NodeValue::Sound(sound(duration).into())));
            root.children.push(bgm);
        }
        folder
    }

    fn png(width: i32) -> PngRef {
        PngRef {
            width,
            height: 1,
            format: 2,
            scale: 0,
            pages: 0,
            unknown1: 0,
            data_len: 10,
            offset: 0,
            sub_property: None,
        }
    }

    /// `dir/common.img` 의 `icon` 이 `width` 인 노드.
    fn dir_with_image(dir: &str, width: i32) -> EasyNode {
        let mut icon = EasyNode::new("icon");
        icon.value = Some(EasyValue::Value(NodeValue::Canvas(png(width))));
        let mut root = EasyNode::new("common.img");
        root.children.push(icon);
        let mut image = EasyNode::new("common.img");
        image.value = Some(EasyValue::Image {
            size: i64::from(width),
            checksum: width,
        });
        image.image_root = Some(Box::new(root));
        let mut folder = EasyNode::new(dir);
        folder.children.push(image);
        folder
    }

    /// `Mob` 파일: `0100100.img` 의 `info/level` 이 `level`, `added` 면 `0100101.img` 도 있다.
    fn mob_file(level: i32, added: bool) -> EasyFile {
        let image = |name: &str, level: i32| {
            let mut value = EasyNode::new("level");
            value.value = Some(EasyValue::Value(NodeValue::Int(level)));
            let mut info = EasyNode::new("info");
            info.children.push(value);
            let mut root = EasyNode::new(name);
            root.children.push(info);
            let mut image = EasyNode::new(name);
            image.value = Some(EasyValue::Image {
                size: i64::from(level),
                checksum: level,
            });
            image.image_root = Some(Box::new(root));
            image
        };
        let mut root = EasyNode::new("Mob");
        root.children.push(image("0100100.img", level));
        if added {
            root.children.push(image("0100101.img", 1));
        }
        EasyFile::new("Mob", "Mob.wz", root)
    }

    /// 툴팁 ID 는 원본처럼 비교한 이미지와 펼친 이미지의 행에서 모은다(#174).
    #[test]
    fn tooltip_ids_come_from_compared_and_expanded_images() {
        let run = |output_added_img: bool| {
            let dir = std::env::temp_dir().join(format!(
                "wz_easy_tooltip_{}_{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let mut report = EasyReport::default();
            let options = EasyOptions {
                output_added_img,
                tooltips: Some(TooltipOptions {
                    kinds: crate::TooltipKinds::ALL,
                    ..TooltipOptions::default()
                }),
                ..opts()
            };
            let clock = FixedClock("2026-11-08 12:34:56.789".into());
            easy_compare_files(
                &mob_file(2, true),
                &mob_file(1, false),
                &dir,
                &mut report,
                &options,
                &clock,
                None,
            )
            .unwrap();
            let _ = fs::remove_dir_all(&dir);
            report.tooltip_ids
        };
        let ids = run(false);
        assert_eq!(ids.mob.ids(), [100100], "펼치지 않은 이미지는 보지 않는다");
        assert_eq!(ids.mob_tags[&100100].iter().collect::<Vec<_>>(), ["level"]);
        let ids = run(true);
        assert_eq!(ids.mob.ids(), [100100, 100101]);
        // 펼친 이미지의 `info` 아래 행도 꼬리표가 된다(원본 `OutputImg` 도 행마다 `GetMobID`).
        assert_eq!(ids.mob_tags[&100101].iter().collect::<Vec<_>>(), ["level"]);

        // 끄면 모으지 않는다.
        let mut report = EasyReport::default();
        let dir = std::env::temp_dir().join(format!("wz_easy_tooltip_off_{}", std::process::id()));
        easy_compare_files(
            &mob_file(2, true),
            &mob_file(1, false),
            &dir,
            &mut report,
            &opts(),
            &FixedClock(String::new()),
            None,
        )
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
        assert!(report.tooltip_ids.is_empty());
    }

    /// 분류·파일 이름(Unity 카탈로그 폴더 그대로)이 페이지 제목·파일 행·인덱스 행에 글자로 들어간다.
    /// 분류 이름은 페이지 파일 이름도 되므로 Windows 에서 쓸 수 있는 `&` 만 넣는다.
    #[test]
    fn kind_and_file_names_are_text_in_every_page_spot() {
        let tree = |w: i32| {
            let mut root = EasyNode::new("a&b");
            root.children = vec![dir_with_image("A", w)];
            EasyFile::new("a&b", "x\"<i>.wz", root)
        };
        let dir = std::env::temp_dir().join(format!(
            "wz_easy_markup_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut report = EasyReport::default();
        easy_compare_files(
            &tree(5),
            &tree(2),
            &dir,
            &mut report,
            &opts(),
            &FixedClock(String::new()),
            None,
        )
        .unwrap();
        let page = fs::read_to_string(&report.pages[0].path).unwrap();
        let _ = fs::remove_dir_all(&dir);
        assert!(page.contains("<title>a&amp;b "), "{page}");
        assert!(page.contains("<td>x&quot;&lt;i&gt;.wz</td>"), "{page}");
        assert!(!page.contains("<i>"), "{page}");
        assert!(
            report
                .index_rows
                .contains("<a href=\"a%26b.html\">a&amp;b.wz</a>"),
            "{}",
            report.index_rows
        );
    }

    /// 붙여 만든 이름이 원래 `icon~1` 인 마디와 겹치지 않는다(어느 차례로 나와도).
    #[test]
    fn asset_names_never_hand_out_a_taken_name() {
        let dir = Path::new("out");
        for order in [["icon", "icon", "icon~1"], ["icon", "icon~1", "icon"]] {
            let mut names = AssetNames::default();
            let got: Vec<String> = order
                .iter()
                .map(|stem| names.reserve(dir, stem, "_new.png", String::new))
                .collect();
            let unique: std::collections::HashSet<&String> = got.iter().collect();
            assert_eq!(unique.len(), 3, "{order:?} -> {got:?}");
            assert_eq!(got[0], "icon_new.png");
        }
        // 다른 폴더(`_Canvas`)의 같은 이름은 겹치지 않는다.
        let mut names = AssetNames::default();
        assert_eq!(
            names.reserve(dir, "a", "_new.png", String::new),
            "a_new.png"
        );
        assert_eq!(
            names.reserve(&dir.join("_Canvas"), "a", "_new.png", String::new),
            "a_new.png"
        );
        // 대소문자만 다른 이름은 Windows·macOS 에서 같은 파일이라 겹친 것으로 본다. 표기는 그대로다.
        let mut names = AssetNames::default();
        assert_eq!(
            names.reserve(dir, "Icon", "_new.png", String::new),
            "Icon_new.png"
        );
        assert_eq!(
            names.reserve(dir, "icon", "_new.png", String::new),
            "icon~1_new.png"
        );
        assert_eq!(
            names.reserve(dir, "ICON~1", "_new.png", String::new),
            "ICON~1~1_new.png"
        );
        // 유니코드 조합 방식만 다른 이름(NFC `é` 와 NFD `e`+`\u{301}`)도 APFS 에서 같은 파일이다.
        let mut names = AssetNames::default();
        assert_eq!(
            names.reserve(dir, "caf\u{e9}", "_new.png", String::new),
            "caf\u{e9}_new.png"
        );
        assert_eq!(
            names.reserve(dir, "cafe\u{301}", "_new.png", String::new),
            "cafe\u{301}~1_new.png"
        );
        // 대소문자 접기로만 같아지는 이름(`ß`·`ẞ`, `ſ`·`s`)도 겹친 것으로 본다.
        let mut names = AssetNames::default();
        assert_eq!(
            names.reserve(dir, "stra\u{df}e", "_new.png", String::new),
            "stra\u{df}e_new.png"
        );
        assert_eq!(
            names.reserve(dir, "stra\u{1e9e}e", "_new.png", String::new),
            "stra\u{1e9e}e~1_new.png"
        );
        assert_eq!(
            names.reserve(dir, "\u{17f}", "_new.png", String::new),
            "\u{17f}_new.png"
        );
        assert_eq!(
            names.reserve(dir, "s", "_new.png", String::new),
            "s~1_new.png"
        );
        // 255 바이트를 넘는 이름은 해시 줄기로 다시 예약한다.
        let mut names = AssetNames::default();
        let long = "x".repeat(247);
        assert_eq!(
            names.reserve(dir, &long, "_new.png", || "h".into()).len(),
            255
        );
        assert_eq!(
            names.reserve(dir, &long, "_new.png", || "h".into()),
            "h_new.png"
        );
    }

    /// 255 바이트에 딱 맞는 그림·소리 이름이 겹치면 `~1` 을 붙이는 대신 해시 이름을 쓴다(넘는 이름과
    /// 같은 길). Windows 옵션과 상관없다. 처음 것은 그대로다(#208 리뷰).
    #[test]
    fn a_full_length_duplicate_asset_name_falls_back_to_the_hash() {
        // `Etc.A.common.img.` 17 + 마디 230 + `_new.png`·`_new.mp3` 8 = 255.
        let leaf = "x".repeat(230);
        let sound_leaf = "y".repeat(230);
        let tree = |w: i32| {
            let mut folder = with_sound(dir_with_image("A", w), &sound_leaf, w);
            folder.children[0].image_root.as_mut().unwrap().children[0].name = leaf.clone();
            let mut second = with_sound(dir_with_image("A", w + 10), &sound_leaf, w + 10)
                .children
                .remove(0);
            second.image_root.as_mut().unwrap().children[0].name = leaf.clone();
            folder.children.push(second);
            let mut root = EasyNode::new("Etc");
            root.children = vec![folder];
            EasyFile::new("Etc", "Etc.wz", root)
        };
        for windows in [true, false] {
            let dir = temp_out("full_length");
            let sink = Recorder::default();
            let mut report = EasyReport::default();
            let options = EasyOptions {
                output_png: true,
                windows,
                ..opts()
            };
            let clock = FixedClock(String::new());
            easy_compare_files(
                &tree(5),
                &tree(2),
                &dir,
                &mut report,
                &options,
                &clock,
                Some(&sink),
            )
            .unwrap();
            let _ = fs::remove_dir_all(&dir);
            let saved: Vec<String> = sink
                .0
                .into_inner()
                .iter()
                .map(|(p, ..)| p.file_name().unwrap().to_string_lossy().into_owned())
                .collect();
            let png = format!("Etc.A.common.img.{leaf}");
            let mp3 = format!("Etc.A.common.img.{sound_leaf}");
            assert_eq!(
                saved,
                [
                    format!("{png}_new.png"),
                    format!("{png}_old.png"),
                    format!("{mp3}_new.mp3"),
                    format!("{mp3}_old.mp3"),
                    format!("{}_new.png", md5_hex(&png)),
                    format!("{}_old.png", md5_hex(&png)),
                    format!("{}_new.mp3", md5_hex(&mp3)),
                    format!("{}_old.mp3", md5_hex(&mp3)),
                ],
                "windows={windows}"
            );
            assert_eq!(saved[0].len(), 255);
            assert_eq!(saved[2].len(), 255);
        }
    }

    fn temp_out(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "wz_easy_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    /// 같은 폴더의 같은 이름 이미지 둘(WZ 형제)은 그림 파일이 서로 덮어쓰지 않는다. 처음 것은 원본과 같은
    /// 이름이고 두 번째는 `~1` 이 붙으며, 상세 표의 링크도 각자 제 파일을 가리킨다(#205 리뷰).
    #[test]
    fn same_named_image_siblings_get_their_own_files() {
        let tree = |w: i32| {
            let mut folder = with_sound(dir_with_image("A", w), "bgm", w);
            let second = with_sound(dir_with_image("A", w + 10), "bgm", w + 10)
                .children
                .remove(0);
            folder.children.push(second);
            let mut root = EasyNode::new("Etc");
            root.children = vec![folder];
            EasyFile::new("Etc", "Etc.wz", root)
        };
        let (old, new) = (tree(2), tree(5));
        let dir = temp_out("siblings");
        let sink = Recorder::default();
        let mut report = EasyReport::default();
        let options = EasyOptions {
            output_png: true,
            ..opts()
        };
        let clock = FixedClock("2026-11-08 12:34:56.789".into());
        easy_compare_files(&new, &old, &dir, &mut report, &options, &clock, Some(&sink)).unwrap();
        let html = fs::read_to_string(&report.pages[0].path).unwrap();
        let _ = fs::remove_dir_all(&dir);
        let names: Vec<String> = sink
            .0
            .into_inner()
            .iter()
            .map(|(p, side, w)| {
                format!("{}:{side:?}:{w}", p.file_name().unwrap().to_string_lossy())
            })
            .collect();
        assert_eq!(
            names,
            [
                "Etc.A.common.img.bgm_new.mp3:New:5",
                "Etc.A.common.img.bgm_old.mp3:Old:2",
                "Etc.A.common.img.icon_new.png:New:5",
                "Etc.A.common.img.icon_old.png:Old:2",
                "Etc.A.common.img.bgm~1_new.mp3:New:15",
                "Etc.A.common.img.bgm~1_old.mp3:Old:12",
                "Etc.A.common.img.icon~1_new.png:New:15",
                "Etc.A.common.img.icon~1_old.png:Old:12",
            ]
        );
        assert!(
            html.contains("src=\"Etc_files/Etc.A.common.img.icon_new.png\""),
            "{html}"
        );
        assert!(
            html.contains("src=\"Etc_files/Etc.A.common.img.icon%7E1_new.png\""),
            "{html}"
        );
        assert!(
            html.contains("src=\"Etc_files/Etc.A.common.img.bgm~1_new.mp3\""),
            "{html}"
        );
    }

    /// 그림 링크의 폴더·파일 조각도 경로 조각으로 인코딩한다. `#` 든 분류에서 `Map#Test_files` 의 `#` 가
    /// 조각 시작이 되지 않고, 파일 이름의 공백은 `+` 가 아니라 `%20` 이다(#205 리뷰).
    #[test]
    fn asset_links_are_path_segments() {
        let tree = |w: i32| {
            let mut root = EasyNode::new("Map#Test");
            root.children = vec![with_sound(dir_with_image("A B", w), "b#gm 1", w)];
            EasyFile::new("Map#Test", "Map#Test.wz", root)
        };
        let dir = temp_out("asset_links");
        let sink = Recorder::default();
        let mut report = EasyReport::default();
        let options = EasyOptions {
            output_png: true,
            ..opts()
        };
        let clock = FixedClock(String::new());
        easy_compare_files(
            &tree(5),
            &tree(2),
            &dir,
            &mut report,
            &options,
            &clock,
            Some(&sink),
        )
        .unwrap();
        let html = fs::read_to_string(&report.pages[0].path).unwrap();
        let _ = fs::remove_dir_all(&dir);
        let saved: Vec<String> = sink
            .0
            .into_inner()
            .iter()
            .map(|(p, ..)| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(saved[0], "Map#Test.A B.common.img.b#gm 1_new.mp3");
        assert_eq!(saved[2], "Map#Test.A B.common.img.icon_new.png");
        assert!(
            html.contains("src=\"Map%23Test_files/Map%23Test.A%20B.common.img.icon_new.png\""),
            "{html}"
        );
        assert!(
            html.contains(
                "src=\"Map%23Test_files/Map%23Test.A%20B.common.img.b%23gm%201_new.mp3\""
            ),
            "{html}"
        );
    }

    #[test]
    fn same_image_name_in_two_folders_gets_two_files() {
        let tree = |w: i32| {
            let mut root = EasyNode::new("Etc");
            root.children = vec![dir_with_image("A", w), dir_with_image("B", w + 1)];
            EasyFile::new("Etc", "Etc.wz", root)
        };
        let (old, new) = (tree(2), tree(5));
        let dir = std::env::temp_dir().join(format!(
            "wz_easy_dirs_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let sink = Recorder::default();
        let mut report = EasyReport::default();
        let options = EasyOptions {
            output_png: true,
            ..opts()
        };
        let clock = FixedClock("2026-11-08 12:34:56.789".into());
        easy_compare_files(&new, &old, &dir, &mut report, &options, &clock, Some(&sink)).unwrap();
        let saved = sink.0.into_inner();
        let names: Vec<String> = saved
            .iter()
            .map(|(p, side, w)| {
                format!("{}:{side:?}:{w}", p.file_name().unwrap().to_string_lossy())
            })
            .collect();
        // 원본 `FullPathToFile` 처럼 폴더까지 들어가 파일 이름이 겹치지 않는다.
        assert_eq!(
            names,
            [
                "Etc.A.common.img.icon_new.png:New:5",
                "Etc.A.common.img.icon_old.png:Old:2",
                "Etc.B.common.img.icon_new.png:New:6",
                "Etc.B.common.img.icon_old.png:Old:3",
            ]
        );
        assert!(saved
            .iter()
            .all(|(p, ..)| p.parent().unwrap().ends_with("Etc_files")));
        let _ = fs::remove_dir_all(&dir);
    }
}
