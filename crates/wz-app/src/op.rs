//! 연산 하나의 타입 정의.

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::{AppError, Engine, OpContext};

/// 연산 하나. 입력·출력 구조체에서 CLI 인자, MCP 도구 스키마, IPC 메시지가 모두 나온다.
pub trait Operation: 'static {
    /// 점으로 구분한 안정 이름(`"engine.stats"`, `"node.get"` …). 바깥이 의존하므로 바꾸지 않는다.
    const NAME: &'static str;
    /// 입력. JSON 으로 받는다.
    type Input: DeserializeOwned + schemars::JsonSchema;
    /// 출력. JSON 으로 낸다.
    type Output: Serialize + schemars::JsonSchema;

    /// 입력 중 실제 파일·폴더 경로인 최상위 필드. 나머지(`node.get` 의 `path` 같은 가상 경로,
    /// 오프셋)는 파일 시스템 경로가 아니다. 대부분의 연산은 데이터 루트 `root` 하나라 그것이 기본이다.
    ///
    /// 데몬 중계는 이 필드를 호출한 프로세스 기준 절대 경로로 바꿔 보내고(작업 디렉터리가 다르다),
    /// 원격 MCP 는 이 필드가 허용한 데이터 폴더 아래인지 본다(#182, #185).
    const FILESYSTEM_FIELDS: &'static [&'static str] = &["root"];

    /// 설명·효과·비용·노출 표면.
    fn meta() -> OpMeta;

    /// 실행. 패닉은 [`crate::Registry::dispatch`] 가 [`crate::ErrorCode::Internal`] 로 바꾼다.
    ///
    /// # Errors
    ///
    /// 연산이 실패하면 [`AppError`] 를 돌려준다.
    fn run(engine: &Engine, input: Self::Input, cx: &OpContext) -> Result<Self::Output, AppError>;
}

/// 연산의 메타데이터.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct OpMeta {
    /// 한 줄 설명. MCP 도구 설명과 `--help` 첫 줄에 같이 쓴다.
    pub summary: &'static str,
    /// 바깥 세계에 미치는 효과.
    pub effect: Effect,
    /// 대략의 비용. 데몬·MCP 가 동시 실행 수를 정할 때 쓴다.
    pub cost: Cost,
    /// 이 연산을 내보내는 표면.
    pub surfaces: Surfaces,
    /// 필요한 선택 기능.
    pub needs: Needs,
}

/// 효과. MCP 에는 [`Effect::ReadOnly`] 와 산출물 디렉터리 쓰기만 나간다(ADR-0007).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// 읽기만 한다(산출물 디렉터리 쓰기 포함).
    ReadOnly,
    /// 호출자가 지정한 경로에 쓴다.
    WritesFiles,
    /// 네트워크를 쓴다.
    Network,
    /// 사용자 코드를 실행한다(Lua 등).
    ExecutesCode,
}

/// 비용 등급.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Cost {
    /// 밀리초 단위.
    Instant,
    /// 초 단위.
    Seconds,
    /// 큰 아카이브 전체를 훑는 작업. 동시 실행 수를 제한한다.
    Heavy,
}

/// 노출 표면.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[allow(clippy::struct_excessive_bools)]
pub struct Surfaces {
    /// `wz` CLI.
    pub cli: bool,
    /// MCP 도구.
    pub mcp: bool,
    /// 데몬 IPC.
    pub daemon: bool,
    /// `wz-gui`.
    pub gui: bool,
}

impl Surfaces {
    /// 모든 표면.
    pub const ALL: Self = Self {
        cli: true,
        mcp: true,
        daemon: true,
        gui: true,
    };
    /// MCP 를 뺀 표면(코드 실행·네트워크·임의 경로 쓰기 연산).
    pub const NOT_MCP: Self = Self {
        cli: true,
        mcp: false,
        daemon: true,
        gui: true,
    };
}

/// 필요한 선택 기능.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, schemars::JsonSchema)]
pub struct Needs {
    /// GPU 렌더러(`render` 기능).
    pub render: bool,
}
