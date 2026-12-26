//! `wz` — 헤드리스 CLI.
//!
//! 리포트 §4.1 원칙 9: **헤드리스 CLI 가 진짜 제품**이고 GUI 는 얇은 뷰다.
//! 모든 기능은 CLI 에서도 가능해야 한다. 덕분에:
//!
//! - GUI 이전에 로직 완성도를 올릴 수 있다
//! - 자동화/스크립팅이 된다
//! - 서버/컨테이너 환경에서도 동작한다 (GUI 불가)
//!
//! 현재 구현: `version`, `fmt` (간격), `probe` (암호 상수/키스트림 진단),
//! `corpus` (합성 코퍼스 생성).

use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Parser, Debug)]
#[command(
    name = "wz",
    version,
    about = "WzComparerR2 — WZ 아카이브 도구 (헤드리스)",
    long_about = "MapleStory WZ 파일을 읽고 비교하는 도구.\nGUI 없이 모든 기능을 수행한다."
)]
struct Cli {
    /// 데몬 사용: auto(떠 있으면 사용), require(데몬만, 없으면 종료 코드 4), off. 기본은 `WZ_DAEMON` 또는 auto.
    /// call·mcp·gui 와, `wz ops` 의 연산과 결과가 같은 데이터 명령(detect·tree --json·export-png·
    /// export-xml·character·map-render·unity-ls 등)이 따른다. 그 밖의 데이터 명령은 늘 프로세스 안에서
    /// 돌므로 require 면 실행하지 않고 종료 코드 4(데몬으로 돌리려면 `wz call <연산>`)
    #[arg(long, global = true, value_enum)]
    daemon: Option<commands::daemon::DaemonMode>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// 버전과 빌드 정보
    Version,

    /// 연산 목록 (CLI·MCP·데몬이 같은 이름과 스키마를 쓴다)
    ///
    /// `--json` 이면 연산마다 이름·설명·효과·입력/출력 JSON Schema 를 출력한다.
    Ops {
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// 연산을 이름과 JSON 입력으로 실행 (에이전트·스크립트용)
    ///
    /// 예: `wz call node.get --input '{"root":"Data","path":"Character/Weapon/01302000.img/info/icon"}'`.
    /// 결과는 JSON 이고, 실패하면 `{"error":{...}}` 와 함께 종료 코드 2(입력)·3(없음)·1(기타).
    Call {
        /// 연산 이름 (`wz ops` 참고)
        op: String,

        /// 입력 JSON. `@파일` 이면 파일에서, `-` 면 표준 입력에서 읽는다
        #[arg(long, default_value = "{}")]
        input: String,

        /// 큰 산출물(이미지 등)을 쓸 디렉터리 (기본: 임시 디렉터리/wzcr-artifacts)
        #[arg(long)]
        artifact_dir: Option<PathBuf>,
    },

    /// MCP 서버(stdio). AI 에이전트가 `wz` 연산을 도구로 쓴다
    ///
    /// stdout 은 MCP 프로토콜 전용이고 진단은 stderr 로만 나간다. 클라이언트 설정 예시는 README 참고.
    Mcp {
        /// 기본 데이터 루트. 주면 도구 입력의 `root` 를 생략할 수 있고 `wz://node/{path}` 리소스를 읽을 수 있다
        #[arg(long)]
        data_root: Option<PathBuf>,

        /// 큰 산출물(이미지 등)을 쓸 디렉터리 (기본: 임시 디렉터리/wzcr-artifacts)
        #[arg(long)]
        artifact_dir: Option<PathBuf>,
    },

    /// 선택적 데몬: 열린 아카이브·캐시를 프로세스 밖에 살려 두어 반복 호출을 빠르게 한다
    ///
    /// 데몬이 없어도 모든 명령이 동작한다. 사용자당 하나만 뜬다.
    Daemon {
        #[command(subcommand)]
        command: DaemonCommand,
    },

    /// GUI 를 띄운다: `wz` 와 같은 폴더의 `wz-gui`(또는 환경 변수 `WZ_GUI` 의 경로)
    ///
    /// GUI 는 데몬 없이 CLI·MCP 와 같은 연산을 프로세스 안에서 쓴다. `--` 뒤 인자는 GUI 에 그대로 넘긴다.
    Gui {
        /// GUI 가 끝날 때까지 기다리고 그 종료 코드로 끝난다
        #[arg(long)]
        wait: bool,

        /// GUI 에 넘길 인자
        #[arg(last = true)]
        args: Vec<std::ffi::OsString>,
    },

    /// 주어진 수의 포맷 정렬 (정렬이 결정적인지 확인)
    Fmt {
        /// 줄 수
        #[arg(short, long, default_value_t = 20)]
        n: usize,
    },

    /// 암호 계층 진단 — 키스트림을 hexdump 로 출력
    ///
    /// AES/SNOW2/ChaCha20/Pkg2DirStringKey 의 키스트림을 눈으로 검증한다.
    /// C# 오라클의 대응 출력과 나란히 놓고 비교하는 용도.
    Probe {
        /// 키 종류 (kms|gms|snow2|chacha20|chacha20-reset|pkg2key)
        #[arg(short, long, default_value = "kms")]
        which: String,

        /// JSON 으로 출력 (오라클 diff 용)
        ///
        /// 함정: 기본 출력은 사람이 읽는 hexdump 다. `WzComparerR2.Oracle` 와
        /// 기계적으로 diff 하려면 형식이 같아야 하므로 이 플래그가 필요하다.
        #[arg(long)]
        json: bool,
        /// 출력할 바이트 수
        #[arg(short, long, default_value_t = 64)]
        len: usize,
    },

    /// 합성 테스트 코퍼스 생성
    Corpus {
        /// 출력 디렉터리
        #[arg(short, long)]
        out: PathBuf,
    },

    /// 포맷 프로파일 감지
    Detect {
        /// WZ 파일 경로
        wz: PathBuf,

        /// JSON 으로 출력 (오라클 diff 용)
        #[arg(long)]
        json: bool,
    },

    /// 디렉터리 트리 출력
    ///
    /// `hashVersion` 을 자동 검출한 뒤 엔트리 테이블을 읽는다.
    /// `--hash-version` 을 주면 그 값을 강제한다 (오라클 대조용).
    Tree {
        /// WZ 파일 경로
        wz: PathBuf,

        /// `hashVersion` 을 강제 (0 이면 자동 검출)
        #[arg(long, default_value_t = 0)]
        hash_version: u64,

        /// 트리 전체가 아니라 루트 블록만 출력
        #[arg(long)]
        shallow: bool,

        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// 이미지 블록의 노드 트리 출력
    Image {
        /// WZ 파일 경로
        wz: PathBuf,

        /// 이미지 파일 절대 오프셋 (트리에서 얻은 값)
        #[arg(long)]
        offset: u64,

        /// `hashVersion` (트리 명령과 동일하게 자동 검출)
        #[arg(long, default_value_t = 0)]
        hash_version: u64,

        /// 최대 깊이 (0 이면 무제한)
        #[arg(long, default_value_t = 0)]
        max_depth: usize,
    },

    /// 두 WZ 파일 또는 이미지 비교 (Diff)
    Diff {
        /// 이전 버전 WZ 파일
        old_wz: PathBuf,

        /// 새 버전 WZ 파일
        new_wz: PathBuf,

        /// 이전 이미지 오프셋 (지정 시 단일 이미지 diff)
        #[arg(long)]
        old_offset: Option<u64>,

        /// 새 이미지 오프셋 (지정 시 단일 이미지 diff)
        #[arg(long)]
        new_offset: Option<u64>,

        /// JSON 출력
        #[arg(long)]
        json: bool,

        /// PNG 비교 정책 (size | size-and-data | pixel, 기본값: size-and-data)
        ///
        /// 원본 `WzFileComparer.PngComparison` 과 같다. `size` 는 width/height 만,
        /// `size-and-data` 는 width/height/DataLength 를 본다. `pixel` 은
        /// width/height/format/scale 이 같을 때 zlib 압축을 푼 **원시 픽셀
        /// 바이트**까지 비교한다 (pages 는 무시). `pixel` 은 이미지를 펼치는
        /// 아카이브 경로에서만 실제로 동작한다.
        #[arg(long, value_name = "MODE")]
        png_comparison: Option<String>,
    },

    /// EasyComparer 스타일 HTML 비교 페이지 생성 (이미지 산출 제외)
    ///
    /// 원본 `EasyComparer.EasyCompareWzFiles` 의 비-Base 경로를 옮겼다.
    /// `index.html`, `{type}.html`, `style.css` 를 만들고 변경/추가/제거
    /// 카운트를 출력한다. PNG/MP3 같은 실제 이미지 파일은 생성하지 않는다
    /// (`-OutputPng` 미이식). `.img` 내부 노드 비교 표는 HTML 로 출력된다.
    EasyCompare {
        /// 이전 버전 WZ 파일
        old_wz: PathBuf,

        /// 새 버전 WZ 파일
        new_wz: PathBuf,

        /// HTML 출력 디렉터리
        #[arg(long)]
        out: PathBuf,

        /// 바뀐 캔버스·사운드를 PNG·MP3 로 함께 쓴다 (원본 -OutputPng)
        #[arg(long)]
        output_png: bool,

        /// 더해진 이미지도 펼쳐 쓴다 (원본 -OutputAddedImg)
        #[arg(long)]
        output_added_img: bool,

        /// 빠진 이미지도 펼쳐 쓴다 (원본 -OutputRemovedImg)
        #[arg(long)]
        output_removed_img: bool,

        /// PNG 파일 이름을 노드 경로의 MD5 로 쓴다
        #[arg(long)]
        hash_png_file_name: bool,

        /// 바뀐 행에서 툴팁 ID 를 모을 종류, 쉼표로 (all·skill·item·gear·map·mob·npc·quest·achievement).
        /// 원본 "툴팁 출력"의 ID 모으기
        #[arg(long, value_delimiter = ',')]
        tooltips: Vec<wz_app::ops::TooltipKindName>,

        /// 툴팁 그림을 그릴 이전 버전 데이터 루트 폴더. `--new-root` 와 함께 주면 모은 ID 의 툴팁을
        /// `<out>/<종류> 툴팁/` PNG 로 낸다
        #[arg(long, requires = "new_root")]
        old_root: Option<PathBuf>,

        /// 툴팁 그림을 그릴 새 버전 데이터 루트 폴더
        #[arg(long, requires = "old_root")]
        new_root: Option<PathBuf>,
    },

    /// 이미지 내부 리소스 / 캔버스 덤프
    Dump {
        /// WZ 파일 경로
        wz: PathBuf,

        /// 이미지 오프셋
        #[arg(long)]
        offset: u64,

        /// JSON 구조 덤프
        #[arg(long)]
        json: bool,
    },

    /// 29개 아바타 슬롯 및 렌더 앵커 파이프라인 정보
    Avatar {
        /// 앵커/ZMap 정렬 합성 데모 실행
        #[arg(long)]
        demo: bool,

        /// 아바타 합성 배치 및 오프스크린 렌더링 실행 (선택적으로 출력 파일 경로 지정 가능: --render <output.png>)
        #[arg(long, num_args = 0..=1, default_missing_value = "")]
        render: Option<PathBuf>,

        /// 오프스크린 렌더링된 결과를 파일로 저장 (예: output.png 또는 output.rgba)
        #[arg(long, short = 'o')]
        output: Option<PathBuf>,
    },

    /// WZ 아카이브 노드 질의 검색 (이름 및 하위 속성 필터)
    Query {
        /// WZ 파일 경로
        wz: PathBuf,

        /// 대상 노드 이름 포함 패턴
        #[arg(long, default_value = "")]
        name: String,

        /// 하위 속성 조건 (예: info/reqLevel>=100, info/islot=Cp)
        #[arg(long = "prop")]
        props: Vec<String>,

        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// `Sound_DX8` 정보 확인/추출/재생
    Sound {
        /// Sound WZ 파일
        wz: PathBuf,

        /// 사운드 경로 (예: Bgm00.img/DragonDream)
        path: String,

        /// 추출 파일 경로 (확장자 생략 시 코덱에 맞춰 붙임)
        #[arg(long)]
        out: Option<PathBuf>,

        /// 추출 후 시스템 플레이어로 재생 (macOS afplay)
        #[arg(long)]
        play: bool,
    },

    /// WZ/MS 이미지 내 Canvas(PNG)를 파일로 저장
    ExportPng {
        /// WZ·MS 파일 또는 데이터 루트 폴더. `_outlink` 픽셀은 위 폴더의 데이터 루트에서 찾는다
        wz: PathBuf,
        /// 이미지/노드 경로 (예: Mob/0100000.img/stand/0)
        path: String,
        /// 이미지 내부 하위 노드 경로 (--node)
        #[arg(long)]
        node: Option<String>,
        /// 출력 PNG 경로
        #[arg(long)]
        out: PathBuf,
    },

    /// WZ/MS 애니메이션을 GIF, APNG 또는 PNG 프레임 시퀀스로 내보내기
    ExportAnim {
        /// WZ·MS 파일 또는 데이터 루트 폴더. `_outlink` 픽셀은 위 폴더의 데이터 루트에서 찾는다
        wz: PathBuf,
        /// 이미지/노드 경로 (예: Mob/0100000.img/stand)
        path: String,
        /// 이미지 내부 하위 노드 경로 (--node)
        #[arg(long)]
        node: Option<String>,
        /// 출력 포맷: gif(고정 팔레트) | index-gif(이 애니메이션 색으로 고른 팔레트, 원본 기본값) |
        /// apng | frames(PNG 프레임 폴더) | ffmpeg(외부 ffmpeg 로 동영상, `--out` 확장자대로)
        #[arg(long, default_value = "gif")]
        format: String,
        /// 출력 파일 또는 폴더 경로
        #[arg(long)]
        out: PathBuf,
        /// 시작 시각(ms). 원본 "애니메이션 잘라내기"의 시작
        #[arg(long)]
        start_ms: Option<u32>,
        /// 끝 시각(ms, 포함하지 않음)
        #[arg(long)]
        stop_ms: Option<u32>,
        /// 잘라낼 사각형 `왼쪽,위,오른쪽,아래` (원점 기준, 음수 가능). 없으면 모든 프레임을 덮는 사각형
        #[arg(long, allow_hyphen_values = true)]
        clip: Option<String>,
        /// 출력 크기 `너비x높이`. 잘라낸 사각형과 다르면 늘리거나 줄인다
        #[arg(long)]
        size: Option<String>,
        /// 배경: transparent | #RRGGBB | mosaic[:#RRGGBB,#RRGGBB,칸크기]
        #[arg(long, default_value = "transparent")]
        background: String,
        /// 이 시각(ms)의 한 프레임만 PNG 로 저장 (원본 "애니메이션 캡처")
        #[arg(long)]
        capture_ms: Option<u32>,
        /// ffmpeg 실행 파일 (원본 설정 FFmpegBinPath)
        #[arg(long, default_value = commands::ffmpeg::DEFAULT_FFMPEG)]
        ffmpeg: String,
        /// ffmpeg 인자 형식 (원본 설정 FFmpegArgument). %i 입력, %w·%h 크기, %t 프레임 간격(ms), %o 출력
        #[arg(long)]
        ffmpeg_args: Option<String>,
        /// 고정 프레임률 인코더(ffmpeg)의 프레임 간격(ms). 원본 설정 MinDelay 기본 30
        #[arg(long, default_value_t = 30)]
        min_delay: u32,
    },

    /// WZ/MS 이미지 또는 하위 노드를 WzComparerR2 XML로 내보내기
    ExportXml {
        /// WZ 또는 MS 파일
        wz: PathBuf,
        /// 이미지/노드 경로 (예: Mob/0100000.img)
        path: String,
        /// Canvas 노드에 base64 PNG 포함
        #[arg(long)]
        include_png: bool,
        /// 출력 XML 경로
        #[arg(long)]
        out: PathBuf,
    },

    /// 직업별 스킬 툴팁 일괄 내보내기 (FrmSkillTooltipExport 대응)
    SkillTooltipExport {
        /// Skill WZ 또는 MS 파일
        wz: PathBuf,
        /// String WZ 파일
        #[arg(long)]
        string: PathBuf,
        /// 특정 직업 코드 필터 (예: 100,112)
        #[arg(long, value_delimiter = ',')]
        jobs: Vec<i32>,
        /// 이름순 정렬 (기본: 코드순)
        #[arg(long)]
        sort_by_name: bool,
        /// 출력 디렉터리
        #[arg(long)]
        out_dir: PathBuf,
    },

    /// DB2 스타일 WZ 이미지 데이터 테이블
    Db2 {
        /// WZ 파일
        wz: PathBuf,
        /// 이미지 이름 (예: 01302000.img)
        image: String,
        /// path/value 부분 문자열 필터
        #[arg(long, default_value = "")]
        filter: String,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = 200)]
        limit: usize,
    },

    /// DB2 Item 그리드 (id/name/desc/icon)
    Db2Items {
        /// Item WZ 파일
        wz: PathBuf,
        /// 이미지 이름 (예: 0200.img)
        image: String,
        /// String_000.wz 경로
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = 1000)]
        limit: usize,
    },

    /// DB2 Map 그리드 (id/street/map/minimap/link)
    Db2Maps {
        /// Map WZ 파일
        wz: PathBuf,
        /// String_000.wz 경로
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = 1000)]
        limit: usize,
    },

    /// DB2 Map 탭 분할(1=Map0-3, 2=Map4-8, 3=Map9) 그리드
    Db2MapPart {
        /// Data 루트
        data_root: PathBuf,
        /// 분할 번호 (1~3)
        part: usize,
        /// String_000.wz 경로
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// DB2 Mob 탭 분할(1=8/9 제외, 2=8, 3=9) 그리드
    Db2MobPart {
        /// Data 루트
        data_root: PathBuf,
        /// 분할 번호 (1~3)
        part: usize,
        /// String_000.wz 경로
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// DB2 Mob 그리드 (id/name/stand/fly/move/hit/die/link)
    Db2Mobs {
        /// Mob WZ 파일
        wz: PathBuf,
        /// String_000.wz 경로
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = 1000)]
        limit: usize,
    },

    /// Nexon OpenAPI HTTP 요청 (OCID → character/basic, --equip 이면 장비창 기준 아바타)
    OpenApiFetch {
        /// API 키 (없으면 OPENAPI_KEY 환경변수)
        #[arg(long)]
        key: Option<String>,
        /// 캐릭터 이름
        #[arg(long)]
        name: Option<String>,
        /// OCID (지정 시 바로 basic 조회)
        #[arg(long)]
        ocid: Option<String>,
        /// 리전 (KMS/MSEA/TMS)
        #[arg(long, default_value = "KMS")]
        region: String,
        /// 기본 URL (목 서버 테스트용). https 는 시스템 curl 로 보낸다
        #[arg(long, default_value = "https://open.api.nexon.com")]
        base_url: String,
        /// 장비·캐시 장비·뷰티를 받아 원본 GetAvatarResult2 결과를 출력
        #[arg(long, conflicts_with = "look")]
        equip: bool,
        /// 캐릭터 이미지의 외형 코드를 풀어 원본 AvatarForm 외형 기준 코드를 출력
        #[arg(long)]
        look: bool,
        /// --equip 와 함께: String WZ 로 피부·얼굴·헤어 이름을 ID 로 바꿔 장비창 기준 코드를 출력
        #[arg(long, requires = "equip")]
        string: Option<PathBuf>,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// ItemTooltip 아이콘 픽셀 비교용 fixture 생성 (실제 WZ 캔버스)
    PixelFixture {
        /// Item WZ 파일
        wz: PathBuf,
        /// origin이 들어 있는 원본 아이템 WZ (분할 _Canvas에는 없음)
        #[arg(long)]
        origin_wz: Option<PathBuf>,
        /// 최대 아이콘 수
        #[arg(long, default_value_t = 6)]
        limit: usize,
    },

    /// ItemTooltip `#cosmetic_EULO#` 치환 결과
    ItemCosmeticEulo {
        /// Data 루트
        data_root: PathBuf,
        /// String_000.wz 경로
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// LuaConsole 샌드박스에서 스크립트 실행
    LuaRun {
        /// 실행할 Lua 스크립트
        script: PathBuf,
        /// `package.path`에 추가할 스크립트 기준 디렉터리 (기본: 스크립트 폴더)
        #[arg(long)]
        base_dir: Option<PathBuf>,
        /// `env` 전역으로 주입할 JSON 파일
        #[arg(long)]
        env: Option<PathBuf>,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// 스프라이트 샘플링/합성 fixture 생성 (실제 Character 캔버스 픽셀)
    SpriteComposeFixture {
        /// Data 루트
        data_root: PathBuf,
        /// Data 기준 하위 디렉터리
        #[arg(long, default_value = "Character")]
        dir: String,
        /// 캔버스 수
        #[arg(long, default_value_t = 6)]
        limit: usize,
    },

    /// 스프라이트 호출 기하 fixture 생성 (실제 Mob/Character 캔버스)
    FrameGeometryFixture {
        /// Data 루트
        data_root: PathBuf,
        /// Data 기준 하위 디렉터리
        #[arg(long, default_value = "Mob/_Canvas")]
        dir: String,
        /// 최대 프레임 수
        #[arg(long, default_value_t = 120)]
        limit: usize,
    },

    /// 아이템 툴팁 이미지를 PNG 로 저장 (`item.tooltip_image` 연산과 같다)
    ItemTooltipImage {
        /// 데이터 루트 폴더. 게임 폰트(`Etc/*.wz` 의 `Font.img`)도 여기서 읽는다
        data_root: PathBuf,
        /// 아이템 노드 경로 (예: Item/Consume/0200.img/02000000)
        path: String,
        /// `String` 이미지들이 있는 가상 경로
        #[arg(long, default_value = "String")]
        strings: String,
        /// 출력 PNG 경로
        #[arg(long)]
        out: PathBuf,
        /// 그린 문자열을 JSON 으로 출력
        #[arg(long)]
        json: bool,
    },

    /// 몹·맵·스킬·퀘스트·장비 툴팁을 여러 개 PNG 로 저장 (`tooltip.image` 연산과 같다)
    TooltipImages {
        /// 툴팁 종류: mob, map, skill, quest, gear
        #[arg(long, value_parser = ["mob", "map", "skill", "quest", "gear"])]
        kind: String,
        /// 데이터 루트 폴더. 게임 폰트(`Etc/*.wz` 의 `Font.img`)도 여기서 읽는다
        data_root: PathBuf,
        /// 가상 경로 1..=50 개 (예: Mob/8800000.img)
        #[arg(required = true)]
        paths: Vec<String>,
        /// `String` 이미지들이 있는 가상 경로
        #[arg(long, default_value = "String")]
        strings: String,
        /// PNG 를 쓸 폴더 (경로의 `/` 를 `_` 로 바꾼 이름)
        #[arg(long)]
        out: PathBuf,
        /// 결과를 JSON 으로 출력
        #[arg(long)]
        json: bool,
    },

    /// 아바타 한 프레임을 PNG 로 저장 (`avatar.render` 연산과 같다, GPU 불필요)
    AvatarRender {
        /// 데이터 루트 폴더 (`Character/_Canvas/_Canvas_000.wz` 를 읽는다)
        data_root: PathBuf,
        /// 피부 (몸 이미지 `0000<skin>.img`)
        #[arg(long, default_value_t = 2000)]
        skin: i32,
        /// 장비·머리·얼굴 ID. 슬롯을 정하려면 `ID:슬롯` (예: --item 1002000 --item 1702000:CashWeapon)
        #[arg(long = "item")]
        items: Vec<String>,
        /// 몸 동작 (예: walk1). 생략하면 stand1
        #[arg(long)]
        action: Option<String>,
        /// 동작의 프레임 번호
        #[arg(long)]
        frame: Option<usize>,
        /// 출력 PNG 경로
        #[arg(long)]
        out: PathBuf,
        /// 파트 목록을 JSON 으로 출력
        #[arg(long)]
        json: bool,
    },

    /// 메이플스토리 월드 Classic World(Unity) 폴더의 클라이언트 이름·버전과 색인 크기 (`unity.info`)
    UnityInfo {
        /// 클라이언트 폴더(`<Client>_Data`, `StreamingAssets/aa`, 번들 폴더 어느 것이든)
        root: PathBuf,
        /// 결과를 JSON 으로 출력
        #[arg(long)]
        json: bool,
    },

    /// Classic World(Unity) 논리 폴더나 WZJS 마디 목록 (`unity.list`)
    UnityLs {
        /// 클라이언트 폴더(`<Client>_Data`, `StreamingAssets/aa`, 번들 폴더 어느 것이든)
        root: PathBuf,
        /// 논리 경로 (예: Character, Character/00002000.img/stand1). 생략하면 맨 위
        #[arg(default_value = "")]
        path: String,
        /// 결과를 JSON 으로 출력
        #[arg(long)]
        json: bool,
    },

    /// Classic World(Unity) 캔버스·UOL 마디의 그림을 PNG 로 저장 (`unity.image`)
    UnityImage {
        /// 클라이언트 폴더(`<Client>_Data`, `StreamingAssets/aa`, 번들 폴더 어느 것이든)
        root: PathBuf,
        /// 논리 경로 (예: Character/00002000.img/stand1/0/body)
        path: String,
        /// 지역판 (KR, JP, TW, CN, Common). 생략하면 원본 우선순위
        #[arg(long)]
        region: Option<String>,
        /// 출력 PNG 경로
        #[arg(long)]
        out: PathBuf,
    },

    /// Classic World(Unity) 소리 조각을 Ogg Vorbis 로 저장 (`unity.sound`)
    UnitySound {
        /// 클라이언트 폴더(`<Client>_Data`, `StreamingAssets/aa`, 번들 폴더 어느 것이든)
        root: PathBuf,
        /// 소리 조각 논리 경로 (예: Sound/Bgm00.img/GoPicnic)
        path: String,
        /// 출력 Ogg 경로
        #[arg(long)]
        out: PathBuf,
    },

    /// 두 Classic World(Unity) 데이터의 이미지별 차이 (`unity.compare`)
    UnityCompare {
        /// 옛 클라이언트 폴더
        old: PathBuf,
        /// 새 클라이언트 폴더
        new: PathBuf,
        /// 캔버스를 그림 픽셀로 비교 (느리다)
        #[arg(long)]
        pixels: bool,
        /// 결과를 JSON 으로 출력
        #[arg(long)]
        json: bool,
    },

    /// 두 Classic World(Unity) 데이터의 EasyComparer HTML 보고서 (`unity.easy_compare`)
    UnityEasyCompare {
        /// 옛 클라이언트 폴더
        old: PathBuf,
        /// 새 클라이언트 폴더
        new: PathBuf,
        /// 보고서를 쓸 폴더 (index.html·style.css·분류 페이지)
        #[arg(long)]
        out: PathBuf,
        /// 캔버스를 그림 픽셀로 비교 (느리다, 원본 `-PngComparison Pixel`)
        #[arg(long)]
        pixels: bool,
        /// 더해진 이미지도 펼쳐 낸다 (원본 `-OutputAddedImg`)
        #[arg(long)]
        output_added_img: bool,
        /// 빠진 이미지도 펼쳐 낸다 (원본 `-OutputRemovedImg`)
        #[arg(long)]
        output_removed_img: bool,
        /// 바뀐 행에서 툴팁 ID 를 모을 종류, 쉼표로 (all·skill·item·gear·map·mob·npc·quest·achievement)
        #[arg(long, value_delimiter = ',')]
        tooltips: Vec<wz_app::ops::TooltipKindName>,
        /// 툴팁 문자열을 볼 `String` 아래 언어 폴더 (원본 `UnityTooltipLanguage`, 기본은 첫 언어 폴더)
        #[arg(long)]
        tooltip_language: Option<String>,
    },

    /// Spine 애니메이션 노드 정보: 아틀라스·스켈레톤 짝, 버전, 페이지 (`spine.info` 연산과 같다)
    SpineInfo {
        /// 데이터 루트 폴더나 WZ 파일
        data_root: PathBuf,
        /// 아틀라스·스켈레톤 노드나 둘을 담은 노드의 가상 경로 (예: Effect/x.img/spine/a.atlas)
        path: String,
        /// 결과를 JSON 으로 출력
        #[arg(long)]
        json: bool,
    },

    /// Spine 4.x 애니메이션을 프레임 PNG 들로 저장 (`spine.render` 연산과 같다).
    /// `spine` 기능으로 빌드해야 그린다(공식 Spine 런타임, docs/spine.md)
    SpineRender {
        /// 데이터 루트 폴더나 WZ 파일
        data_root: PathBuf,
        /// 아틀라스·스켈레톤 노드나 둘을 담은 노드의 가상 경로
        path: String,
        /// 애니메이션 이름 (생략하면 첫 애니메이션)
        #[arg(long)]
        animation: Option<String>,
        /// 스킨 이름 (생략하면 기본 스킨)
        #[arg(long)]
        skin: Option<String>,
        /// 초당 프레임 (기본 30)
        #[arg(long)]
        fps: Option<u32>,
        /// 최대 프레임 수 (기본 120, 최대 600)
        #[arg(long)]
        max_frames: Option<usize>,
        /// 출력 폴더 (`frame_000.png`… 와 `frames.json`)
        #[arg(long)]
        out: PathBuf,
        /// 결과를 JSON 으로 출력
        #[arg(long)]
        json: bool,
    },

    /// 말풍선 반지의 nw…se 멀티프레임을 원본 자리대로 겹쳐 저장 (`chat_balloon.ring` 연산과 같다,
    /// 원본 "말풍선 반지 합치기")
    ChatBalloonRing {
        /// 데이터 루트 폴더나 WZ 파일
        data_root: PathBuf,
        /// 번호 프레임 아래 nw…se 조각을 가진 노드의 가상 경로
        path: String,
        /// 출력 형식: apng | gif | frames(PNG 프레임 폴더와 frames.json)
        #[arg(long, default_value = "apng")]
        format: String,
        /// 출력 파일(apng·gif) 또는 폴더(frames)
        #[arg(long)]
        out: PathBuf,
    },

    /// 애니메이션·그림·범위 도형을 층으로 겹쳐 저장 (`anim.overlay` 연산과 같다, 원본 "오버레이")
    Overlay {
        /// 데이터 루트 폴더나 WZ 파일
        data_root: PathBuf,
        /// 장면 JSON 파일 (`{"layers": [{"path": "…"}, {"hitbox": {…}}], "frame_delay": 30,
        /// "background": "#RRGGBB"}`)
        spec: PathBuf,
        /// 출력 형식: apng | gif | frames(PNG 프레임 폴더와 frames.json)
        #[arg(long, default_value = "apng")]
        format: String,
        /// 출력 파일(apng·gif) 또는 폴더(frames)
        #[arg(long)]
        out: PathBuf,
    },

    /// 맵 미니맵 창(프레임·캔버스·아이콘·마크·제목)을 PNG 로 저장 (`map.minimap` 연산과 같다, GPU 불필요)
    MapMinimap {
        /// 데이터 루트 폴더 (`UI`·`Map/MapHelper.img`·`String`·`Npc`·`Mob` 과 게임 폰트를 함께 읽는다)
        data_root: PathBuf,
        /// 맵 이미지 가상 경로 (예: Map/Map/Map1/100000000.img)
        path: String,
        /// `MaxMapMirror` 프레임을 쓴다
        #[arg(long)]
        mirror: bool,
        /// 카메라 중심 월드 좌표 `x,y` (캔버스가 창보다 클 때). 생략하면 미니맵 가운데
        #[arg(long, allow_hyphen_values = true)]
        center: Option<String>,
        /// 출력 PNG 경로
        #[arg(long)]
        out: PathBuf,
        /// 결과를 JSON 으로 출력
        #[arg(long)]
        json: bool,
    },

    /// 맵 장면(배경·오브젝트·타일)을 PNG 로 저장 (`map.render` 연산과 같다, GPU 불필요)
    MapRender {
        /// 데이터 루트 폴더 (`Map/Tile`·`Map/Obj`·`Map/Back` 을 함께 읽는다)
        data_root: PathBuf,
        /// 맵 이미지 가상 경로 (예: Map/Map/Map1/100000000.img)
        path: String,
        /// 그릴 월드 사각형 `left,top,right,bottom`. 생략하면 맵의 VR 범위
        #[arg(long, allow_hyphen_values = true)]
        rect: Option<String>,
        /// 출력 PNG 경로
        #[arg(long)]
        out: PathBuf,
        /// 결과를 JSON 으로 출력
        #[arg(long)]
        json: bool,
    },

    /// ItemTooltip 오프스크린 렌더(파서→배치→아이콘→폰트) 해시 출력
    ItemTooltipRender {
        /// Data 루트
        data_root: PathBuf,
        /// 렌더 fixture JSON
        fixture: PathBuf,
        /// 결과를 PPM으로 저장
        #[arg(long)]
        out: Option<PathBuf>,
    },

    /// 잠재능력(`Potential`) fixture 생성 (실제 ItemOption.img)
    PotentialCases {
        /// Data 루트
        data_root: PathBuf,
        /// 코드당 최대 레벨 수
        #[arg(long, default_value_t = 2)]
        levels_per_code: usize,
    },

    /// 아이템 공통 속성(`GetItemPropString`) fixture 생성
    ItemPropCases {
        /// Data 루트
        data_root: PathBuf,
        /// 최대 케이스
        #[arg(long, default_value_t = 300)]
        limit: usize,
    },

    /// 서식 문자열(`Parser.Parse`) fixture 생성 (실제 아이템 desc/desc_leftalign)
    ItemFormatStrings {
        /// Data 루트
        data_root: PathBuf,
        /// String_000.wz 경로
        #[arg(long)]
        string: PathBuf,
        /// Item 하위 디렉터리
        #[arg(long, default_value = "Consume")]
        dir: String,
        /// 최대 문자열 수
        #[arg(long, default_value_t = 3000)]
        limit: usize,
    },

    /// ItemTooltip 세로 배치 fixture 생성 (실제 아이템 데이터)
    ItemLayoutFixture {
        /// Data 루트
        data_root: PathBuf,
        /// String_000.wz 경로
        #[arg(long)]
        string: PathBuf,
        /// Item 하위 디렉터리
        #[arg(long, default_value = "Consume")]
        dir: String,
        /// 최대 행
        #[arg(long, default_value_t = 400)]
        limit: usize,
    },

    /// SkillTooltipRender2 헤더 텍스트 (이름/마스터 레벨/설명)
    SkillTooltips {
        /// Data 루트
        data_root: PathBuf,
        /// String_000.wz 경로
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = 20000)]
        limit: usize,
    },

    /// DB2 Skill 그리드 (book/skill/icon/common/h)
    Db2Skills {
        /// Skill WZ 파일
        wz: PathBuf,
        /// String_000.wz 경로
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = 2000)]
        limit: usize,
    },

    /// DB2 NPC 그리드 (id/name/stand/default/link)
    Db2Npcs {
        /// Npc WZ 파일
        wz: PathBuf,
        /// String_000.wz 경로
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = 2000)]
        limit: usize,
    },

    /// DB2 Reactor 그리드 (id/icon/info/link)
    Db2Reactors {
        /// Reactor WZ 파일
        wz: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = 2000)]
        limit: usize,
    },

    /// DB2 Music 그리드 (Bgm/PL_* Sound 경로)
    Db2Music {
        /// Sound WZ 파일
        wz: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = 5000)]
        limit: usize,
    },

    /// DB2 DamageSkin 그리드
    Db2DamageSkins {
        /// Item/Consume WZ 파일
        wz: PathBuf,
        /// String_000.wz 경로
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = 2000)]
        limit: usize,
    },

    /// DB2 Morph 그리드
    Db2Morphs {
        /// Item/Consume WZ 파일
        wz: PathBuf,
        /// Morph WZ 파일
        #[arg(long)]
        morph: PathBuf,
        /// String_000.wz 경로
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = 2000)]
        limit: usize,
    },

    /// DB2 TamingMob 그리드
    Db2TamingMobs {
        /// Character/TamingMob WZ 파일
        wz: PathBuf,
        /// String_000.wz 경로
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = 2000)]
        limit: usize,
    },

    /// DB2 Character 장비 그리드
    Db2Characters {
        /// Character/<Dir> WZ 파일
        wz: PathBuf,
        /// String_000.wz 경로
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = 10000)]
        limit: usize,
    },

    /// 캐시샵 상품(`Commodity.img`) 목록
    Commodities {
        /// Etc/<Etc_NNN>.wz 경로
        etc_wz: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = usize::MAX)]
        limit: usize,
    },

    /// 캐시 패키지(`0910.img` + `CashPackage.img`) 목록
    CashPackages {
        /// Item/Special/<Special_NNN>.wz 경로
        item_wz: PathBuf,
        /// Etc/<Etc_NNN>.wz 경로
        etc_wz: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = usize::MAX)]
        limit: usize,
    },

    /// 캐시 패키지 툴팁 텍스트 조회
    ///
    /// 원본 `CashPackageTooltipRender.RenderCashPackage` 에서 GDI/레이아웃을
    /// 제외한 문자열만 출력한다(제목/판매기간/구매제한/설명/아이템/합계).
    CashPackageTooltip {
        /// Item/Special/<Special_NNN>.wz 경로
        item_wz: PathBuf,
        /// Etc/<Etc_NNN>.wz 경로
        etc_wz: PathBuf,
        /// String/<String_NNN>.wz 경로
        string_wz: PathBuf,
        /// 패키지 아이템 ID (예: 9101999)
        item_id: i32,
        /// 22주년/신 스타일(`Enable22AniStyle`)
        #[arg(long)]
        ani22: bool,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// 도움말 툴팁(`String/ToolTipHelp.img`) 텍스트 조회
    HelpTooltip {
        /// String/<String_NNN>.wz 경로
        string_wz: PathBuf,
        /// 슬래시 경로 (예: Game/UIWnd/Stat). 생략하면 전체 그룹
        #[arg(long)]
        path: Option<String>,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// 아이템 모델 전체 필드 (`Item.CreateFromNode`) — 항상 JSON
    ItemsModel {
        /// Item/<Category>/<...>.wz 또는 Item/Pet/Pet_000.wz
        wz: PathBuf,
        /// 이미지 이름 (예: 0200.img). 생략하면 아카이브 전체.
        #[arg(long)]
        image: Option<String>,
        /// 최대 아이템 수
        #[arg(long, default_value_t = usize::MAX)]
        limit: usize,
    },

    /// 장비 모델 전체 필드 (`Gear.CreateFromNode`) — 항상 JSON
    GearModel {
        /// Character/<Category>/<Category_NNN>.wz
        wz: PathBuf,
        /// 이미지 이름 (예: 01000000.img). 생략하면 아카이브 전체.
        #[arg(long)]
        image: Option<String>,
        /// 최대 장비 수
        #[arg(long, default_value_t = usize::MAX)]
        limit: usize,
    },

    /// 캐릭터 스탯 집계 (`Character.UpdateProps`/`CalcAttack`)
    ///
    /// `Data` 루트에서 장비 ID를 읽어 인벤토리에 넣고 순서대로 착용한다.
    Character {
        /// WZ 데이터 루트 (예: ./Data)
        data: PathBuf,
        /// 직업 코드
        #[arg(long, default_value_t = 0)]
        job: i32,
        /// 레벨
        #[arg(long, default_value_t = 1)]
        level: i32,
        /// 공식 버전 (bigbang|chaos|0|1)
        #[arg(long, default_value = "bigbang")]
        version: String,
        /// 착용할 장비 ID (반복)
        #[arg(long = "eq", value_name = "ITEM_ID")]
        equips: Vec<i32>,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// CharaSimLoader 통합 적재 (`set/astra/destiny/exclusive/commodity`)
    ///
    /// `Data` 루트에서 필요한 WZ 이미지를 한 번에 적재하고 컬렉션별
    /// 키/요약 SHA-256 을 출력한다. `--set`/`--action` 샘플을 함께 볼 수 있다.
    CharaIndex {
        /// WZ 데이터 루트 (예: ./Data)
        data: PathBuf,
        /// `LoadSetItem` 샘플 세트 ID (반복, `-1` 허용)
        #[arg(long = "set", value_name = "SET_ID", allow_hyphen_values = true)]
        sets: Vec<i32>,
        /// `GetActionDelay` 샘플 액션 이름 (반복)
        #[arg(long = "action", value_name = "NAME")]
        actions: Vec<String>,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// 장비 슬롯 규칙 (`CharaEquip.GetGearSlot`/`GetEmptySlotIndex`)
    CharaEquip {
        /// 장비 종류 숫자 값 (`GearType`, 예: 100=cap, 111=ring)
        #[arg(long)]
        gear_type: i32,
        /// 반지/펜던트/토템 슬롯 인덱스
        #[arg(long, default_value_t = 0)]
        index: i32,
        /// `-1..=7` × `0..=range` 전체 표 출력 (예: 2000)
        #[arg(long)]
        range: Option<i32>,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// 실제 스크롤 적용 (`Gear.Upgrade`) 과 툴팁 속성 병합 (`Gear.CombineProperties`)
    GearUpgrade {
        /// Character/<Category>/<Category_NNN>.wz
        wz: PathBuf,
        /// 스크롤이 들어 있는 Item/Consume/<...>.wz
        scroll_wz: PathBuf,
        /// 스크롤 이미지 (예: 0204.img)
        scroll_image: String,
        /// 스크롤 아이템 ID (예: 2040000)
        scroll_id: i32,
        /// 장비 이미지 이름 (생략하면 아카이브 전체)
        #[arg(long)]
        gear_image: Option<String>,
        /// 스크롤 적용 횟수
        #[arg(long, default_value_t = 1)]
        count: i32,
        /// `CombineProperties` 결과도 함께 출력
        #[arg(long)]
        combine: bool,
        /// 최대 장비 수
        #[arg(long, default_value_t = usize::MAX)]
        limit: usize,
    },

    /// 몬스터 모델 전체 필드 (`Mob.CreateFromNode`) — 항상 JSON
    MobModel {
        /// Mob/_Canvas/_Canvas_NNN.wz
        wz: PathBuf,
        /// 이미지 이름 (예: 8645262.img). 생략하면 아카이브 전체.
        #[arg(long)]
        image: Option<String>,
        /// 최대 몬스터 수
        #[arg(long, default_value_t = usize::MAX)]
        limit: usize,
    },

    /// NPC 모델 전체 필드 (`Npc.CreateFromNode`) — 항상 JSON
    NpcModel {
        /// Npc/Npc_000.wz
        wz: PathBuf,
        /// 이미지 이름 (예: 0002000.img). 생략하면 아카이브 전체.
        #[arg(long)]
        image: Option<String>,
        /// 최대 NPC 수
        #[arg(long, default_value_t = usize::MAX)]
        limit: usize,
    },

    /// 스킬 모델 전체 필드 (`Skill.CreateFromNode`) — 항상 JSON
    SkillModel {
        /// Skill/_Canvas/_Canvas_NNN.wz
        wz: PathBuf,
        /// 이미지 이름 (예: 100.img). 생략하면 아카이브 전체.
        #[arg(long)]
        image: Option<String>,
        /// 최대 스킬 수
        #[arg(long, default_value_t = usize::MAX)]
        limit: usize,
    },

    /// 퀘스트 모델 전체 필드 (`Quest.CreateFromNode`) — 항상 JSON
    ///
    /// GDI `Bitmap` 대신 `Check0Npc` 를 `Npc` 모델(id/링크/origin)로 담는다.
    QuestModel {
        /// Quest/QuestData/QuestData_NNN.wz
        wz: PathBuf,
        /// 이미지 이름 (예: 1000.img). 생략하면 아카이브 전체.
        #[arg(long)]
        image: Option<String>,
        /// 최대 퀘스트 수
        #[arg(long, default_value_t = usize::MAX)]
        limit: usize,
    },

    /// 맵 모델 전체 필드 (`Map.CreateFromNode`) — 항상 JSON
    MapModel {
        /// Map/Map/Map<N>/Map<N>_NNN.wz
        wz: PathBuf,
        /// 이미지 이름 (예: 000010000.img). 생략하면 아카이브 전체.
        #[arg(long)]
        image: Option<String>,
        /// 최대 맵 수
        #[arg(long, default_value_t = usize::MAX)]
        limit: usize,
    },

    /// 제작 레시피 모델 전체 필드 (`Recipe.CreateFromNode`) — 항상 JSON
    RecipeModel {
        /// Skill/Recipe_NNNN.wz (이 클라이언트에는 0건)
        wz: PathBuf,
        /// 이미지 이름 (예: Recipe_10000.img). 생략하면 아카이브 전체.
        #[arg(long)]
        image: Option<String>,
        /// 최대 레시피 수
        #[arg(long, default_value_t = usize::MAX)]
        limit: usize,
    },

    /// 스킬 `forceCon` 오버레이 경로/존재 여부 (`Skill.CreateFromNode` 블록)
    ///
    /// 이 클라이언트는 `Skill` 7,055개 중 `common` 0건이라 대부분
    /// `NotApplicable` 이다. 경로 계산/예외 분기는 합성 fixture 로 검증한다.
    SkillForce {
        /// Skill/_Canvas/_Canvas_NNN.wz
        wz: PathBuf,
        /// 이미지 이름 (예: 100.img). 생략하면 아카이브 전체.
        #[arg(long)]
        image: Option<String>,
        /// 최대 스킬 수
        #[arg(long, default_value_t = usize::MAX)]
        limit: usize,
        /// 데이터 루트 (UIWindow2.img 존재 확인). 생략하면 WZ 경로에서 추론.
        #[arg(long)]
        data: Option<PathBuf>,
    },

    /// 몬스터 툴팁 텍스트 (`MobTooltipRenderer` 의 문자열/등장 위치)
    MobTooltip {
        /// Mob/_Canvas/_Canvas_NNN.wz
        wz: PathBuf,
        /// 몬스터 ID (예: 100100)
        #[arg(long)]
        id: i32,
        /// 데이터 루트 (StringLinker/MobLocation). 생략하면 WZ 경로에서 추론.
        #[arg(long)]
        data: Option<PathBuf>,
    },

    /// 장비 성장/레벨업 정보 (`info/level`)
    GearLevels {
        /// Character/<Category>/<Category_NNN>.wz 또는 Item/<Category>/<...>.wz
        wz: PathBuf,
        /// 이미지 이름 (예: 01022262.img). 생략하면 아카이브 전체.
        #[arg(long)]
        image: Option<String>,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 이미지 수
        #[arg(long, default_value_t = usize::MAX)]
        limit: usize,
    },

    /// 장비 추가 속성 (`info/addition`)
    Additions {
        /// Character/<Category>/<Category_NNN>.wz 또는 Item/<Category>/<...>.wz
        wz: PathBuf,
        /// 이미지 이름 (생략하면 아카이브 전체)
        #[arg(long)]
        image: Option<String>,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 이미지 수
        #[arg(long, default_value_t = usize::MAX)]
        limit: usize,
    },

    /// 변신/몬스터 외형 (`Morph/<id>.img`)
    Morphs {
        /// Morph/Morph_NNN.wz
        wz: PathBuf,
        /// 이미지 이름 (예: 0001.img). 생략하면 아카이브 전체.
        #[arg(long)]
        image: Option<String>,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 이미지 수
        #[arg(long, default_value_t = usize::MAX)]
        limit: usize,
    },

    /// 배타 장비(`ExclusiveEquip.img`) 목록
    ExclusiveEquips {
        /// Etc/<Etc_NNN>.wz 경로
        etc_wz: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = usize::MAX)]
        limit: usize,
    },
    SkillSummary {
        /// String_000.wz 경로
        string: PathBuf,
        /// 최대 행
        #[arg(long, default_value_t = 1000)]
        limit: usize,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// ItemTooltip 이름/설명/속성 태그 출력
    ItemTooltip {
        /// Item WZ 파일
        wz: PathBuf,
        /// 이미지 이름 (예: 0200.img)
        image: String,
        /// 아이템 ID (예: 02000012)
        id: String,
        /// String_000.wz 경로
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// 장비 info 스탯 문자열 (`ItemStringHelper.GetGearPropString`)
    GearProps {
        /// Character WZ 파일
        wz: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// ItemTooltip 추가 텍스트 (레시피 유효일/사용횟수)
    ItemExtras {
        /// Data 루트
        data_root: PathBuf,
        /// Item 하위 디렉터리
        dir: String,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// ItemTooltip 캐시/기간/펫 제한 태그
    ItemCashLines {
        /// Data 루트
        data_root: PathBuf,
        /// Item 하위 디렉터리
        dir: String,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// ItemTooltip desc_leftalign/pointCost/cantAccountSharable
    ItemTextExtras {
        /// Data 루트
        data_root: PathBuf,
        /// Item 하위 디렉터리
        dir: String,
        /// String_000.wz
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// ItemTooltip 성향/tradeAvailable 라인
    ItemIncline {
        /// Data 루트
        data_root: PathBuf,
        /// Item 하위 디렉터리
        dir: String,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// ItemTooltip 사용기간(consumableFrom/endUseDate)
    ItemExpire {
        /// Data 루트
        data_root: PathBuf,
        /// Item 하위 디렉터리
        dir: String,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// ItemTooltip 레시피 사용 제한조건
    ItemRecipeReq {
        /// Data 루트
        data_root: PathBuf,
        /// Item 하위 디렉터리
        dir: String,
        /// String_000.wz
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// PluginBase 어셈블리 메타데이터/엔트리 타입
    PluginMetadata {
        /// 어셈블리 DLL 경로
        dll: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// PluginBase 플러그인 파일 탐색 (WzComparerR2.*.dll)
    PluginFiles {
        /// Plugin 디렉터리
        dir: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// Quest 툴팁 모델 (이름/설명/수요/보상)
    QuestTooltips {
        /// Quest/QuestData WZ 파일
        wz: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = 20000)]
        limit: usize,
    },

    /// Map 툴팁 텍스트 (마을/맵 이름, 설명, BGM, 몹/NPC)
    MapTooltips {
        /// Map WZ 파일
        wz: PathBuf,
        /// String_000.wz
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// OpenAPI 아바타 비트팩 해제
    AvatarUnpack {
        /// 코드 버전 (26~44, 없는 버전은 원본처럼 보정)
        version: i32,
        /// 팩 바이트 hex
        pack: String,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// Network 루프백 핸드셰이크/로그인 데모
    NetLoopback,

    /// Network 하트비트/재접속 루프백 데모
    NetReconnect,

    /// Network 계약 JSON ↔ 패킷 프레임
    NetPack {
        /// 계약 이름(인코드) 또는 프레임 hex/JSON(디코드)
        input: String,
        /// 계약 JSON (인코드)
        body: Option<String>,
        /// 디코드 모드
        #[arg(long)]
        decode: bool,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// DamageSkin 모델 (툴팁/아이템 연결 필드)
    DamageSkinModel {
        /// Etc_000.wz (DamageSkin.img 포함)
        wz: PathBuf,
        /// 이미지 이름
        #[arg(long, default_value = "DamageSkin.img")]
        image: String,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// NPC/Reactor 툴팁 텍스트
    CharaTooltips {
        /// Npc WZ 파일
        npc: PathBuf,
        /// Reactor WZ 파일
        reactor: PathBuf,
        /// String_000.wz
        #[arg(long)]
        string: PathBuf,
        /// Etc_002.wz (NpcLocation.img 포함)
        #[arg(long)]
        etc: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// PluginManager.FindWz 경로 조회 (type=path 등록 후 경로)
    FindWz {
        /// `Mob=Data/Mob/...wz` 형식. 여러 번 지정 가능.
        #[arg(long = "map", value_name = "TYPE=PATH")]
        maps: Vec<String>,
        /// 조회할 전체 경로 (예: `Mob/8645262.img/stand/0`)
        path: String,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// WorldArchive/몬스터북 툴팁 텍스트
    WorldArchive {
        /// String_000.wz 경로
        string: PathBuf,
        /// Etc_004.wz (worldArchive.img 포함) 경로
        etc: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// 업적 데이터/툴팁 텍스트
    Achievements {
        /// Etc/Achievement/AchievementData WZ 파일
        wz: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = 5000)]
        limit: usize,
    },

    /// 데이터 부재 항목 전수 스캔 (Skill common/level, WorldMap Fog, Familiar, BIN)
    ParityScan {
        /// Data 루트
        data_root: PathBuf,
    },

    /// DB2 Item 탭 그리드 (디렉터리 전체)
    Db2ItemTab {
        /// Data 루트
        data_root: PathBuf,
        /// Item 하위 디렉터리 (Cash/Consume/Etc/Install/Pet/Special)
        dir: String,
        /// String_000.wz 경로
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
        /// 최대 행
        #[arg(long, default_value_t = 20000)]
        limit: usize,
    },

    /// DB2 Item 탭 전체의 ItemTooltip 속성
    Db2ItemTabTooltips {
        /// Data 루트
        data_root: PathBuf,
        /// Item 하위 디렉터리 (Cash/Consume/Etc/Install/Pet/Special)
        dir: String,
        /// String_000.wz 경로
        #[arg(long)]
        string: PathBuf,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// DB2 아이콘/이미지 뷰어 (Canvas RGBA SHA-256)
    Db2Icons {
        /// WZ 파일
        wz: PathBuf,
        /// 이미지 이름
        image: String,
        /// path 부분 문자열 필터
        #[arg(long, default_value = "")]
        filter: String,
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// MapleStory `.patch` 레코드 확인/적용
    Patch {
        /// .patch 파일 경로
        patch: PathBuf,

        /// 적용할 원본 클라이언트 디렉터리
        #[arg(long)]
        old: Option<PathBuf>,

        /// 패치 결과를 쓸 디렉터리
        #[arg(long)]
        out: Option<PathBuf>,

        /// 적용하지 않고 레코드만 요약
        #[arg(long)]
        info: bool,
    },

    /// 업데이터 zip 을 적용하지 않고 계획/검증만 출력
    ///
    /// 원본 `WzComparerR2.Updater` 의 `GetTargetSubFolder`, zip 경로 탈출
    /// 검사, `Lib`/`Plugin`/`runtimes` 삭제, `<target>/` 이동 순서를 계산한다.
    /// Windows 전용 프로세스 종료/실행과 실제 파일 교체는 하지 않는다.
    UpdaterPlan {
        /// 업데이트 zip 경로
        zip: PathBuf,

        /// 현재 설치 디렉터리
        dest: PathBuf,

        /// .NET 버전 인자 (4 | 6 | 8)
        #[arg(long, default_value = "8")]
        dotnet_version: String,

        /// JSON 출력
        #[arg(long)]
        json: bool,
    },

    /// C# Oracle 호환 검증용 표준 JSON 출력 하네스
    Oracle {
        #[command(subcommand)]
        action: OracleAction,
    },

    /// WzComparerR2 Setting.config 조회/설정
    ///
    /// 원본의 System.Configuration 직렬화 형태(섹션/ConfigItem/컬렉션)를 그대로
    /// 읽고 쓴다. 파일이 없으면 기본값으로 만든다.
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
}

impl Command {
    /// `--daemon`/`WZ_DAEMON` 을 따르는 명령인지: 연산을 데몬에 맡길 수 있는 명령과, 데이터를 읽지 않는
    /// 관리 명령(version·ops·daemon·config). 나머지는 프로세스 안에서만 돌므로 `require` 면 실행하지
    /// 않는다. 연산이 만들지 못하는 형식(`overlay`·`chat-balloon-ring` 의 `--format frames`)도 나머지에 든다.
    fn uses_daemon_mode(&self) -> bool {
        match self {
            Self::Call { .. }
            | Self::Mcp { .. }
            | Self::Gui { .. }
            | Self::Version
            | Self::Ops { .. }
            | Self::Daemon { .. }
            | Self::Config { .. }
            | Self::Detect { .. }
            | Self::Tree { .. }
            | Self::ExportPng { .. }
            | Self::ExportXml { .. }
            | Self::ExportAnim { .. }
            | Self::Sound { .. }
            | Self::ItemTooltipImage { .. }
            | Self::TooltipImages { .. }
            | Self::AvatarRender { .. }
            | Self::Character { .. }
            | Self::MapRender { .. }
            | Self::MapMinimap { .. }
            | Self::SpineInfo { .. }
            | Self::SpineRender { .. }
            | Self::UnityInfo { .. }
            | Self::UnityLs { .. }
            | Self::UnityImage { .. }
            | Self::UnitySound { .. }
            | Self::UnityCompare { .. }
            | Self::Diff { .. }
            | Self::Query { .. }
            | Self::MobModel { .. }
            | Self::NpcModel { .. }
            | Self::MapModel { .. }
            | Self::SkillModel { .. }
            | Self::ItemsModel { .. }
            | Self::GearModel { .. } => true,
            Self::ChatBalloonRing { format, .. } | Self::Overlay { format, .. } => {
                format != "frames"
            }
            _ => false,
        }
    }
}

#[derive(Subcommand, Debug)]
enum DaemonCommand {
    /// 포그라운드로 실행 (서비스 관리자·디버깅용). 로그는 stderr 또는 --log-file
    Run {
        /// 이 초 동안 연결·호출이 없으면 끝낸다
        #[arg(long)]
        idle_exit: Option<u64>,
        /// 이 초 동안 연결·호출이 없으면 열린 WZ 파일을 닫는다(게임 패치가 파일을 바꿀 수 있게). 0 이면 닫지 않는다 [기본: 300]
        #[arg(long)]
        idle_release: Option<u64>,

        /// 호출이 산출물 위치를 주지 않을 때 쓸 디렉터리 (기본: 임시 디렉터리/wzcr-artifacts)
        #[arg(long)]
        artifact_dir: Option<PathBuf>,
        /// 로그를 이 파일에 덧붙인다(10 MiB 를 넘으면 <파일>.1 로 옮긴다). 없으면 stderr
        #[arg(long)]
        log_file: Option<PathBuf>,
        /// 로그 수준 [기본: info]
        #[arg(long, value_enum)]
        log_level: Option<commands::daemon_config::LogLevel>,
    },
    /// 백그라운드로 시작하고 응답할 때까지 기다린다 (로그: daemon.toml 의 log_file 또는 사용자 임시 폴더의 wzd.log)
    Start {
        /// 이 초 동안 연결·호출이 없으면 끝낸다
        #[arg(long)]
        idle_exit: Option<u64>,
        /// 이 초 동안 연결·호출이 없으면 열린 WZ 파일을 닫는다(게임 패치가 파일을 바꿀 수 있게). 0 이면 닫지 않는다 [기본: 300]
        #[arg(long)]
        idle_release: Option<u64>,
        /// 로그 파일 (기본: daemon.toml 의 log_file, 없으면 사용자 임시 폴더의 wzd.log)
        #[arg(long)]
        log_file: Option<PathBuf>,
        /// 로그 수준 [기본: info]
        #[arg(long, value_enum)]
        log_level: Option<commands::daemon_config::LogLevel>,
    },
    /// 실행 중인 데몬을 멈춘다
    Stop,
    /// 실행 중이면 pid·통계를 보여 준다 (없으면 종료 코드 3)
    Status {
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },
    /// `daemon.toml` 위치와 실제로 쓸 설정(파일 + 기본값)을 보여 준다
    Config {
        /// JSON 출력
        #[arg(long)]
        json: bool,
    },
    /// 로그온할 때 데몬이 뜨도록 현재 사용자 서비스로 등록 (systemd·launchd·HKCU Run 키)
    Install {
        /// 쓸 파일과 실행할 명령만 보여 주고 아무것도 바꾸지 않는다
        #[arg(long)]
        print: bool,
    },
    /// 서비스 등록을 푼다
    Uninstall {
        /// 지울 파일과 실행할 명령만 보여 주고 아무것도 바꾸지 않는다
        #[arg(long)]
        print: bool,
    },
}

#[derive(Subcommand, Debug)]
enum ConfigCommand {
    /// 전체 설정 출력 (파일이 없으면 기본값으로 생성)
    Show {
        /// Setting.config 경로
        file: PathBuf,

        /// JSON 출력 (C# 하네스와 같은 표현)
        #[arg(long)]
        json: bool,

        /// 알 수 없는 요소/속성을 무시
        #[arg(long)]
        lenient: bool,
    },

    /// 단일 항목 조회 (`섹션.항목` 또는 `섹션.요소.항목`)
    Get {
        /// Setting.config 경로
        file: PathBuf,

        /// 예: WcR2.sortWzOnOpened, WcR2.CharaSim.skill.showID
        key: String,

        /// 알 수 없는 요소/속성을 무시
        #[arg(long)]
        lenient: bool,
    },

    /// 단일 항목 설정 후 저장
    Set {
        /// Setting.config 경로
        file: PathBuf,

        /// 예: WcR2.sortWzOnOpened
        key: String,

        /// 새 값 (bool/enum/color/int/string 규칙은 원본과 동일)
        value: String,

        /// 알 수 없는 요소/속성을 무시
        #[arg(long)]
        lenient: bool,
    },
}

#[derive(Subcommand, Debug)]
enum OracleAction {
    /// 노드 트리 표준 JSON 덤프
    Tree {
        /// WZ 파일 경로
        #[arg(long)]
        wz: PathBuf,

        /// 노드 이름 정규식 필터
        #[arg(long)]
        filter: Option<String>,
    },

    /// 두 WZ 파일 간의 차이점 표준 JSON 덤프
    Diff {
        /// 기준 WZ 파일 경로
        #[arg(long)]
        base: PathBuf,

        /// 변경된 WZ 파일 경로
        #[arg(long)]
        r#mod: PathBuf,
    },

    /// 이미지 내부 Canvas 픽셀 해시(SHA-256) 표준 JSON 덤프
    Image {
        /// WZ 파일 경로
        #[arg(long)]
        wz: PathBuf,

        /// 이미지/캔버스 노드 경로 (예: Character/00002000.img 또는 00002000.img/0)
        #[arg(long)]
        path: String,

        /// 출력 포맷 (sha256 등)
        #[arg(long, default_value = "sha256")]
        format: String,
    },

    /// 아이템/장비/스킬 툴팁 문자열(StringLinker) 표준 JSON 덤프
    Tooltip {
        /// String.wz 파일 경로
        #[arg(long)]
        wz: PathBuf,

        /// Item.wz 파일 경로 (Special/0910.img 등)
        #[arg(long)]
        item_wz: Option<PathBuf>,

        /// Etc.wz 파일 경로 (SetItemInfo.img / worldArchive.img)
        #[arg(long)]
        etc_wz: Option<PathBuf>,

        /// 조회 도메인 (item/eqp/skill/map/mob/npc). 생략하면 편의 순서.
        #[arg(long)]
        domain: Option<String>,

        /// 아이템/장비/스킬 ID (예: 2000000)
        #[arg(long)]
        item: i32,
    },

    /// 장비(Gear) 스탯 프로퍼티 표준 JSON 덤프
    Stats {
        /// WZ 파일 경로
        #[arg(long)]
        wz: PathBuf,

        /// 장비 ID (예: 01000000)
        #[arg(long)]
        gear: String,

        /// 특정 스탯 프로퍼티 키 (예: incSTR, reqLevel)
        #[arg(long)]
        prop: Option<String>,
    },

    /// Calculator 수식 평가 표준 JSON 덤프
    Expr {
        /// 수식 문자열 (예: "u(x/2)+10")
        #[arg(long)]
        expr: String,

        /// 인자 목록 (쉼표 구분 f64: x,y,z,w)
        #[arg(long, default_value = "")]
        args: String,
    },

    /// 패치 파일(.patch) 헤더 및 체크섬 검증 표준 JSON 덤프
    Patch {
        /// 패치 파일 경로
        #[arg(long)]
        patch: PathBuf,
    },

    /// 애니메이션 프레임 병합(정규화) 및 알파 보간 표준 JSON 덤프 (#27)
    Timeline {
        /// WZ 파일 경로
        #[arg(long)]
        wz: PathBuf,

        /// 이미지 이름 (생략하면 첫 이미지 엔트리)
        #[arg(long)]
        path: Option<String>,

        /// img 내부 액션 노드 (예: walk1)
        #[arg(long)]
        node: String,

        /// 실캔버스 해석용 _Canvas 그룹 WZ (outlink 복호화)
        #[arg(long)]
        canvas_wz: Option<PathBuf>,

        /// 알파 보간 샘플 간격(ms). 0 이면 생략
        #[arg(long, default_value_t = 0)]
        interpol_ms: u32,
    },

    /// 아바타 프레임 합성 및 RGBA8 SHA-256 표준 JSON 덤프 (#26)
    Avatar {
        /// 본체(액션) WZ 파일 경로
        #[arg(long)]
        body_wz: PathBuf,

        /// 본체 이미지 이름 (생략하면 첫 이미지 엔트리, 예: 00002000.img)
        #[arg(long)]
        body: Option<String>,

        /// 실캔버스(_outlink) 해석용 _Canvas 그룹 WZ
        #[arg(long)]
        canvas_wz: PathBuf,

        /// zmap.img 를 가진 WZ 경로
        #[arg(long)]
        zmap_wz: PathBuf,

        /// zmap 이미지 이름 (생략하면 zmap.img)
        #[arg(long)]
        zmap: Option<String>,

        /// 액션 노드 이름 (예: walk1)
        #[arg(long)]
        action: String,

        /// 프레임 인덱스
        #[arg(long, default_value_t = 0)]
        frame: u32,

        /// 진행 플랫폼 보간 지점 (ms, 0..=delay). 생략하면 프레임 시작 a0
        #[arg(long, default_value_t = 0)]
        elapsed: u32,
    },

    /// 맵 씬 물리 구조 및 발판/포탈/라이프 표준 JSON 덤프
    MapScene {
        /// WZ 파일 경로
        #[arg(long)]
        wz: PathBuf,

        /// 맵 ID 또는 이미지 경로 (예: 100000000 또는 000010000.img)
        #[arg(long)]
        map: String,
    },
}

mod commands;

use commands::*;

fn main() {
    // Windows 기본 메인 스레드 스택은 1 MiB라서 디버그 빌드에서
    // 50+ 서브커맨드 clap::Parser::parse() 프레임이 스택 오버플로를 일으킨다.
    let handle = std::thread::Builder::new()
        .name("wz-main".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(run_cli)
        .expect("spawn wz-main thread");
    if let Err(e) = handle.join() {
        std::panic::resume_unwind(e);
    }
}

fn run_cli() {
    let cli = Cli::parse();
    // 데몬을 거치지 않는 데이터 명령이 `require` 를 받으면 조용히 프로세스 안에서 돌지 않고 멈춘다.
    if !cli.command.uses_daemon_mode() {
        if let Ok(commands::daemon::DaemonMode::Require) =
            commands::daemon::DaemonMode::resolve(cli.daemon)
        {
            eprintln!(
                "wz: 데몬이 필요하다(--daemon require): 이 명령(또는 이 출력 형식)은 데몬을 거치지 않고 프로세스 안에서만 돈다. \
                 데몬으로 돌리려면 `wz call <연산>` 을 쓰고, 아니면 --daemon 을 auto·off 로 둔다"
            );
            std::process::exit(commands::daemon::EXIT_DAEMON_REQUIRED);
        }
    }
    let mode = || -> Result<commands::daemon::DaemonMode, Box<dyn std::error::Error>> {
        commands::daemon::DaemonMode::resolve(cli.daemon).map_err(Into::into)
    };
    let result = match cli.command {
        Command::Version => cmd_version(),
        Command::Ops { json } => commands::cmd_ops(json),
        Command::Call {
            op,
            input,
            artifact_dir,
        } => match commands::daemon::DaemonMode::resolve(cli.daemon) {
            Ok(mode) => commands::cmd_call(&op, &input, artifact_dir.as_deref(), mode),
            Err(message) => Err(message.into()),
        },
        Command::Gui { wait, args } => match commands::gui::cmd_gui(
            args,
            wait,
            cli.daemon == Some(commands::daemon::DaemonMode::Off),
        ) {
            Ok(0) => Ok(()),
            Ok(code) => std::process::exit(code),
            Err(err) => Err(err),
        },
        Command::Daemon { command } => match command {
            DaemonCommand::Run {
                idle_exit,
                idle_release,
                artifact_dir,
                log_file,
                log_level,
            } => commands::daemon::cmd_daemon_run(&commands::daemon_config::Overrides {
                artifact_dir,
                idle_exit,
                idle_release,
                log_file,
                log_level,
            }),
            DaemonCommand::Start {
                idle_exit,
                idle_release,
                log_file,
                log_level,
            } => commands::daemon::cmd_daemon_start(&commands::daemon_config::Overrides {
                artifact_dir: None,
                idle_exit,
                idle_release,
                log_file,
                log_level,
            }),
            DaemonCommand::Stop => commands::daemon::cmd_daemon_stop(),
            DaemonCommand::Config { json } => commands::daemon_config::cmd_daemon_config(json),
            DaemonCommand::Status { json } => commands::daemon::cmd_daemon_status(json),
            DaemonCommand::Install { print } => commands::service::cmd_install(print),
            DaemonCommand::Uninstall { print } => commands::service::cmd_uninstall(print),
        },
        Command::Mcp {
            data_root,
            artifact_dir,
        } => match commands::daemon::DaemonMode::resolve(cli.daemon) {
            // `--daemon`/`WZ_DAEMON` 에 따라 도구 호출을 데몬에 맡긴다(기본 auto: 떠 있으면 쓴다).
            Ok(mode) => wz_mcp::run_stdio(wz_mcp::Config {
                data_root,
                artifact_dir: artifact_dir
                    .unwrap_or_else(|| std::env::temp_dir().join("wzcr-artifacts")),
                relay: (mode != commands::daemon::DaemonMode::Off).then(|| {
                    std::sync::Arc::new(commands::daemon::McpRelay { mode })
                        as std::sync::Arc<dyn wz_mcp::Relay>
                }),
                data_roots: None,
            })
            .map_err(Into::into),
            Err(message) => Err(message.into()),
        },
        Command::Config { command } => match command {
            ConfigCommand::Show {
                file,
                json,
                lenient,
            } => commands::cmd_config_show(&file, json, lenient),
            ConfigCommand::Get { file, key, lenient } => {
                commands::cmd_config_get(&file, &key, lenient)
            }
            ConfigCommand::Set {
                file,
                key,
                value,
                lenient,
            } => commands::cmd_config_set(&file, &key, &value, lenient),
        },
        Command::Fmt { n } => cmd_fmt(n),
        Command::Probe { which, len, json } => cmd_probe(&which, len, json),
        Command::Corpus { out } => cmd_corpus(&out),
        Command::Detect { wz, json } => mode().and_then(|mode| cmd_detect(&wz, json, mode)),
        Command::Tree {
            wz,
            hash_version,
            shallow,
            json,
        } => mode().and_then(|mode| cmd_tree(&wz, hash_version, shallow, json, mode)),
        Command::Image {
            wz,
            offset,
            hash_version,
            max_depth,
        } => cmd_image(&wz, offset, hash_version, max_depth),
        Command::Diff {
            old_wz,
            new_wz,
            old_offset,
            new_offset,
            json,
            png_comparison,
        } => mode().and_then(|mode| {
            cmd_diff(
                &old_wz,
                &new_wz,
                old_offset,
                new_offset,
                json,
                png_comparison.as_deref(),
                mode,
            )
        }),
        Command::EasyCompare {
            old_wz,
            new_wz,
            out,
            output_png,
            output_added_img,
            output_removed_img,
            hash_png_file_name,
            tooltips,
            old_root,
            new_root,
        } => cmd_easy_compare(
            &old_wz,
            &new_wz,
            &out,
            old_root
                .as_deref()
                .zip(new_root.as_deref())
                .map(|(old, new)| wz_app::ops::TooltipRoots { old, new }),
            &wz_app::ops::EasyImageOptions {
                output_png,
                output_added_img,
                output_removed_img,
                hash_png_file_name,
                tooltips: wz_app::ops::tooltip_kinds(&tooltips),
            },
        ),
        Command::Dump { wz, offset, json } => cmd_dump(&wz, offset, json),
        Command::Avatar {
            demo,
            render,
            output,
        } => cmd_avatar(demo, render, output),
        Command::Query {
            wz,
            name,
            props,
            json,
        } => mode().and_then(|mode| cmd_query(&wz, &name, &props, json, mode)),
        Command::Sound {
            wz,
            path,
            out,
            play,
        } => mode().and_then(|mode| cmd_sound(&wz, &path, out.as_deref(), play, mode)),
        Command::ExportPng {
            wz,
            path,
            node,
            out,
        } => mode().and_then(|mode| cmd_export_png(&wz, &path, node.as_deref(), &out, mode)),
        Command::ExportAnim {
            wz,
            path,
            node,
            format,
            out,
            start_ms,
            stop_ms,
            clip,
            size,
            background,
            capture_ms,
            ffmpeg,
            ffmpeg_args,
            min_delay,
        } => mode().and_then(|mode| {
            cmd_export_anim(
                &wz,
                &path,
                node.as_deref(),
                &AnimExportOptions {
                    format,
                    start_ms,
                    stop_ms,
                    clip,
                    size,
                    background,
                    capture_ms,
                    ffmpeg,
                    ffmpeg_args,
                    min_delay,
                },
                &out,
                mode,
            )
        }),
        Command::ExportXml {
            wz,
            path,
            include_png,
            out,
        } => mode().and_then(|mode| cmd_export_xml(&wz, &path, include_png, &out, mode)),
        Command::SkillTooltipExport {
            wz,
            string,
            jobs,
            sort_by_name,
            out_dir,
        } => cmd_skill_tooltip_export(&wz, &string, &jobs, sort_by_name, &out_dir),
        Command::Db2 {
            wz,
            image,
            filter,
            json,
            limit,
        } => cmd_db2(&wz, &image, &filter, json, limit),
        Command::Db2Items {
            wz,
            image,
            string,
            json,
            limit,
        } => cmd_db2_items(&wz, &image, &string, json, limit),
        Command::Db2Maps {
            wz,
            string,
            json,
            limit,
        } => cmd_db2_maps(&wz, &string, json, limit),
        Command::Db2MapPart {
            data_root,
            part,
            string,
            json,
        } => commands::cmd_db2_map_part(&data_root, part, &string, json),
        Command::Db2MobPart {
            data_root,
            part,
            string,
            json,
        } => commands::cmd_db2_mob_part(&data_root, part, &string, json),
        Command::Db2Mobs {
            wz,
            string,
            json,
            limit,
        } => cmd_db2_mobs(&wz, &string, json, limit),
        Command::OpenApiFetch {
            key,
            name,
            ocid,
            region,
            base_url,
            equip,
            look,
            string,
            json,
        } => commands::openapi::cmd_openapi_fetch(commands::openapi::OpenApiFetchArgs {
            key: key.as_deref(),
            name: name.as_deref(),
            ocid: ocid.as_deref(),
            region: &region,
            base_url: &base_url,
            equip,
            look,
            string: string.as_deref(),
            json,
        }),
        Command::PixelFixture {
            wz,
            origin_wz,
            limit,
        } => commands::cmd_pixel_fixture(&wz, origin_wz.as_deref(), limit),
        Command::ItemCosmeticEulo {
            data_root,
            string,
            json,
        } => commands::cmd_item_cosmetic_eulo(&data_root, &string, json),
        Command::LuaRun {
            script,
            base_dir,
            env,
            json,
        } => commands::cmd_lua_run(&script, base_dir.as_deref(), env.as_deref(), json),
        Command::SpriteComposeFixture {
            data_root,
            dir,
            limit,
        } => commands::cmd_sprite_compose_fixture(&data_root, &dir, limit),
        Command::FrameGeometryFixture {
            data_root,
            dir,
            limit,
        } => commands::cmd_frame_geometry_fixture(&data_root, &dir, limit),
        Command::ItemTooltipImage {
            data_root,
            path,
            strings,
            out,
            json,
        } => mode().and_then(|mode| {
            commands::cmd_item_tooltip_image(&data_root, &path, &strings, &out, json, mode)
        }),
        Command::TooltipImages {
            kind,
            data_root,
            paths,
            strings,
            out,
            json,
        } => mode().and_then(|mode| {
            commands::cmd_tooltip_images(&kind, &data_root, paths, &strings, &out, json, mode)
        }),
        Command::AvatarRender {
            data_root,
            skin,
            items,
            action,
            frame,
            out,
            json,
        } => mode().and_then(|mode| {
            commands::cmd_avatar_render(&data_root, skin, &items, action, frame, &out, json, mode)
        }),
        Command::UnityInfo { root, json } => {
            mode().and_then(|mode| commands::cmd_unity_info(&root, json, mode))
        }
        Command::UnityLs { root, path, json } => {
            mode().and_then(|mode| commands::cmd_unity_ls(&root, &path, json, mode))
        }
        Command::UnityImage {
            root,
            path,
            region,
            out,
        } => mode().and_then(|mode| {
            commands::cmd_unity_image(&root, &path, region.as_deref(), &out, mode)
        }),
        Command::UnitySound { root, path, out } => {
            mode().and_then(|mode| commands::cmd_unity_sound(&root, &path, &out, mode))
        }
        Command::UnityCompare {
            old,
            new,
            pixels,
            json,
        } => mode().and_then(|mode| commands::cmd_unity_compare(&old, &new, pixels, json, mode)),
        Command::UnityEasyCompare {
            old,
            new,
            out,
            pixels,
            output_added_img,
            output_removed_img,
            tooltips,
            tooltip_language,
        } => commands::cmd_unity_easy_compare(
            &old,
            &new,
            &out,
            &wz_app::ops::UnityEasyOptions {
                pixels,
                output_added_img,
                output_removed_img,
                tooltips: wz_app::ops::tooltip_kinds(&tooltips),
                tooltip_language,
            },
        ),
        Command::SpineInfo {
            data_root,
            path,
            json,
        } => mode().and_then(|mode| commands::cmd_spine_info(&data_root, &path, json, mode)),
        Command::ChatBalloonRing {
            data_root,
            path,
            format,
            out,
        } => mode().and_then(|mode| {
            commands::cmd_chat_balloon_ring(&data_root, &path, &format, &out, mode)
        }),
        Command::Overlay {
            data_root,
            spec,
            format,
            out,
        } => mode().and_then(|mode| commands::cmd_overlay(&data_root, &spec, &format, &out, mode)),
        Command::SpineRender {
            data_root,
            path,
            animation,
            skin,
            fps,
            max_frames,
            out,
            json,
        } => mode().and_then(|mode| {
            commands::cmd_spine_render(
                &data_root,
                wz_app::ops::SpineRenderInput {
                    root: data_root.display().to_string(),
                    path,
                    animation,
                    skin,
                    fps,
                    max_frames,
                },
                &out,
                json,
                mode,
            )
        }),
        Command::MapMinimap {
            data_root,
            path,
            mirror,
            center,
            out,
            json,
        } => mode().and_then(|mode| {
            commands::cmd_map_minimap(
                &data_root,
                &path,
                mirror,
                center.as_deref(),
                &out,
                json,
                mode,
            )
        }),
        Command::MapRender {
            data_root,
            path,
            rect,
            out,
            json,
        } => mode().and_then(|mode| {
            commands::cmd_map_render(&data_root, &path, rect.as_deref(), &out, json, mode)
        }),
        Command::ItemTooltipRender {
            data_root,
            fixture,
            out,
        } => commands::cmd_item_tooltip_render(&data_root, &fixture, out.as_deref()),
        Command::PotentialCases {
            data_root,
            levels_per_code,
        } => commands::cmd_potential_cases(&data_root, levels_per_code),
        Command::ItemPropCases { data_root, limit } => {
            commands::cmd_item_prop_cases(&data_root, limit)
        }
        Command::ItemFormatStrings {
            data_root,
            string,
            dir,
            limit,
        } => commands::cmd_item_format_strings(&data_root, &string, &dir, limit),
        Command::ItemLayoutFixture {
            data_root,
            string,
            dir,
            limit,
        } => commands::cmd_item_layout_fixture(&data_root, &string, &dir, limit),
        Command::SkillTooltips {
            data_root,
            string,
            json,
            limit,
        } => commands::cmd_skill_tooltips(&data_root, &string, json, limit),
        Command::Db2Skills {
            wz,
            string,
            json,
            limit,
        } => cmd_db2_skills(&wz, &string, json, limit),
        Command::Db2Npcs {
            wz,
            string,
            json,
            limit,
        } => cmd_db2_npcs(&wz, &string, json, limit),
        Command::Db2Reactors { wz, json, limit } => cmd_db2_reactors(&wz, json, limit),
        Command::Db2Music { wz, json, limit } => cmd_db2_music(&wz, json, limit),
        Command::Db2DamageSkins {
            wz,
            string,
            json,
            limit,
        } => cmd_db2_damage_skins(&wz, &string, json, limit),
        Command::Db2Morphs {
            wz,
            morph,
            string,
            json,
            limit,
        } => cmd_db2_morphs(&wz, &morph, &string, json, limit),
        Command::Db2TamingMobs {
            wz,
            string,
            json,
            limit,
        } => cmd_db2_taming_mobs(&wz, &string, json, limit),
        Command::Db2Characters {
            wz,
            string,
            json,
            limit,
        } => cmd_db2_characters(&wz, &string, json, limit),
        Command::Commodities {
            etc_wz,
            json,
            limit,
        } => cmd_commodities(&etc_wz, json, limit),
        Command::CashPackages {
            item_wz,
            etc_wz,
            json,
            limit,
        } => cmd_cash_packages(&item_wz, &etc_wz, json, limit),
        Command::CashPackageTooltip {
            item_wz,
            etc_wz,
            string_wz,
            item_id,
            ani22,
            json,
        } => cmd_cash_package_tooltip(&item_wz, &etc_wz, &string_wz, item_id, ani22, json),
        Command::HelpTooltip {
            string_wz,
            path,
            json,
        } => cmd_help_tooltip(&string_wz, path.as_deref(), json),
        Command::ItemsModel { wz, image, limit } => mode().and_then(|mode| {
            cmd_models(
                wz_app::ops::ModelKind::Item,
                &wz,
                image.as_deref(),
                limit,
                mode,
            )
        }),
        Command::GearModel { wz, image, limit } => mode().and_then(|mode| {
            cmd_models(
                wz_app::ops::ModelKind::Gear,
                &wz,
                image.as_deref(),
                limit,
                mode,
            )
        }),
        Command::Character {
            data,
            job,
            level,
            version,
            equips,
            json,
        } => mode().and_then(|mode| {
            commands::cmd_character(&data, job, level, &version, &equips, json, mode)
        }),
        Command::CharaIndex {
            data,
            sets,
            actions,
            json,
        } => commands::cmd_chara_index(&data, &sets, &actions, json),
        Command::CharaEquip {
            gear_type,
            index,
            range,
            json,
        } => commands::cmd_chara_equip(gear_type, index, range, json),
        Command::GearUpgrade {
            wz,
            scroll_wz,
            scroll_image,
            scroll_id,
            gear_image,
            count,
            combine,
            limit,
        } => cmd_gear_upgrade(
            &wz,
            &scroll_wz,
            &scroll_image,
            scroll_id,
            gear_image.as_deref(),
            count,
            combine,
            limit,
        ),
        Command::MobModel { wz, image, limit } => mode().and_then(|mode| {
            cmd_models(
                wz_app::ops::ModelKind::Mob,
                &wz,
                image.as_deref(),
                limit,
                mode,
            )
        }),
        Command::NpcModel { wz, image, limit } => mode().and_then(|mode| {
            cmd_models(
                wz_app::ops::ModelKind::Npc,
                &wz,
                image.as_deref(),
                limit,
                mode,
            )
        }),
        Command::SkillModel { wz, image, limit } => mode().and_then(|mode| {
            cmd_models(
                wz_app::ops::ModelKind::Skill,
                &wz,
                image.as_deref(),
                limit,
                mode,
            )
        }),
        Command::RecipeModel { wz, image, limit } => cmd_recipe_model(&wz, image.as_deref(), limit),
        Command::SkillForce {
            wz,
            image,
            limit,
            data,
        } => commands::cmd_skill_force(&wz, image.as_deref(), limit, data.as_deref()),
        Command::MobTooltip { wz, id, data } => commands::cmd_mob_tooltip(&wz, id, data.as_deref()),
        Command::QuestModel { wz, image, limit } => cmd_quest_model(&wz, image.as_deref(), limit),
        Command::MapModel { wz, image, limit } => mode().and_then(|mode| {
            cmd_models(
                wz_app::ops::ModelKind::Map,
                &wz,
                image.as_deref(),
                limit,
                mode,
            )
        }),
        Command::GearLevels {
            wz,
            image,
            json,
            limit,
        } => cmd_gear_levels(&wz, image.as_deref(), json, limit),
        Command::Additions {
            wz,
            image,
            json,
            limit,
        } => cmd_additions(&wz, image.as_deref(), json, limit),
        Command::Morphs {
            wz,
            image,
            json,
            limit,
        } => cmd_morphs(&wz, image.as_deref(), json, limit),
        Command::ExclusiveEquips {
            etc_wz,
            json,
            limit,
        } => cmd_exclusive_equips(&etc_wz, json, limit),
        Command::SkillSummary {
            string,
            limit,
            json,
        } => cmd_skill_summary(&string, limit, json),
        Command::ItemTooltip {
            wz,
            image,
            id,
            string,
            json,
        } => cmd_item_tooltip(&wz, &image, &id, &string, json),
        Command::GearProps { wz, json } => commands::cmd_gear_props(&wz, json),
        Command::Achievements { wz, json, limit } => commands::cmd_achievements(&wz, json, limit),
        Command::ItemExtras {
            data_root,
            dir,
            json,
        } => commands::cmd_item_extras(&data_root, &dir, json),
        Command::ItemCashLines {
            data_root,
            dir,
            json,
        } => commands::cmd_item_cash_lines(&data_root, &dir, json),
        Command::ItemTextExtras {
            data_root,
            dir,
            string,
            json,
        } => commands::cmd_item_text_extras(&data_root, &dir, &string, json),
        Command::ItemIncline {
            data_root,
            dir,
            json,
        } => commands::cmd_item_incline(&data_root, &dir, json),
        Command::ItemExpire {
            data_root,
            dir,
            json,
        } => commands::cmd_item_expire(&data_root, &dir, json),
        Command::ItemRecipeReq {
            data_root,
            dir,
            string,
            json,
        } => commands::cmd_item_recipe_req(&data_root, &dir, &string, json),
        Command::PluginMetadata { dll, json } => commands::cmd_plugin_metadata(&dll, json),
        Command::PluginFiles { dir, json } => commands::cmd_plugin_files(&dir, json),
        Command::QuestTooltips { wz, json, limit } => {
            commands::cmd_quest_tooltips(&wz, json, limit)
        }
        Command::MapTooltips { wz, string, json } => commands::cmd_map_tooltips(&wz, &string, json),
        Command::AvatarUnpack {
            version,
            pack,
            json,
        } => commands::cmd_avatar_unpack(version, &pack, json),
        Command::NetLoopback => commands::cmd_net_loopback(),
        Command::NetReconnect => commands::cmd_net_reconnect(),
        Command::NetPack {
            input,
            body,
            decode,
            json,
        } => commands::cmd_net_pack(&input, body.as_deref(), decode, json),
        Command::DamageSkinModel { wz, image, json } => {
            commands::cmd_damage_skin_model(&wz, &image, json)
        }
        Command::CharaTooltips {
            npc,
            reactor,
            string,
            etc,
            json,
        } => commands::cmd_chara_tooltips(&npc, &reactor, &string, &etc, json),
        Command::FindWz { maps, path, json } => commands::cmd_find_wz(&maps, &path, json),
        Command::WorldArchive { string, etc, json } => {
            commands::cmd_world_archive(&string, &etc, json)
        }
        Command::ParityScan { data_root } => commands::parity::cmd_parity_scan(&data_root),
        Command::Db2ItemTab {
            data_root,
            dir,
            string,
            json,
            limit,
        } => cmd_db2_item_tab(&data_root, &dir, &string, json, limit),
        Command::Db2ItemTabTooltips {
            data_root,
            dir,
            string,
            json,
        } => commands::cmd_db2_item_tab_tooltips(&data_root, &dir, &string, json),
        Command::Db2Icons {
            wz,
            image,
            filter,
            json,
        } => cmd_db2_icons(&wz, &image, &filter, json),
        Command::Patch {
            patch,
            old,
            out,
            info,
        } => cmd_patch(&patch, old.as_deref(), out.as_deref(), info),
        Command::UpdaterPlan {
            zip,
            dest,
            dotnet_version,
            json,
        } => commands::cmd_updater_plan(&zip, &dest, &dotnet_version, json),
        Command::Oracle { action } => cmd_oracle(action),
    };

    if let Err(e) = result {
        // `require` 인데 데몬으로 돌릴 수 없었다.
        if let Some(commands::relay::RelayError::DaemonRequired(_)) = e.downcast_ref() {
            eprintln!("wz: {e}");
            std::process::exit(commands::daemon::EXIT_DAEMON_REQUIRED);
        }
        eprintln!("오류: {e}");
        std::process::exit(1);
    }
}
