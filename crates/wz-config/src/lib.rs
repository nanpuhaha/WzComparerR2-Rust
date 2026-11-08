//! WzComparerR2 `Setting.config` (System.Configuration) 읽기/쓰기.
//!
//! # 배경
//!
//! 원본은 `System.Configuration.ConfigurationManager` 로 `Setting.config` 를
//! 읽고 쓴다. macOS .NET 10 에서 `OpenMappedMachineConfiguration` 자체는
//! 정상 동작하지만(실측), 원본 `WzComparerR2.dll` 의 Config 타입은
//! DevComponents.DotNetBar2 / System.Windows.Forms 에 의존해 로딩할 수 없다.
//! 그래서 직렬화 규칙은 `tools/csharp-worldmap` 의 **참조 구현**(원본 소스에서
//! UI 의존성만 제거)으로 실제 ConfigurationManager 를 돌려 검증했다.
//!
//! # 직렬화 개요
//!
//! ```xml
//! <configuration>
//!   <configSections>
//!     <section name="WcR2" type="WzComparerR2.Config.WcR2Config, WzComparerR2" />
//!   </configSections>
//!   <WcR2>
//!     <mainStyle value="Office2007VistaGlass" />
//!     <recentDocuments>
//!       <clear />
//!       <add hash="..." value="a.wz" />
//!     </recentDocuments>
//!     <patcherSettings>
//!       <clear />
//!       <add serverName="srv" urlFormat="http://x/{0}" maxVersion="1" versions="1,2" />
//!     </patcherSettings>
//!   </WcR2>
//! </configuration>
//! ```
//!
//! - `ConfigItem<T>` 는 `<이름 value="..." />` 자식 요소
//! - `CustomCSSConfig` 의 9개 색은 섹션 요소의 **속성**
//! - 컬렉션은 항상 `<clear />` 로 시작
//! - `ConfigItem<int?>` 의 null 은 요소 자체를 생략
//! - 이름 있는 색(`Color.White`)과 `Color.FromArgb` 색은 다르게 저장된다
//!
//! Windows 전용 값(`eStyle`, WinForms 창 상태)은 값 모델로만 두고 문서화한다.
//! 자세한 내용은 `docs/config-parity.md` 참고.

pub mod color;
pub mod document;
pub mod schema;
pub mod uuid;
pub mod value;
pub mod xml;

pub use color::ConfigColor;
pub use document::{
    ConfigDocument, ConfigError, FieldValue, LoadOptions, Lookup, PatcherSettingEntry, PropValue,
    RecentDocument, SectionDeclaration, SectionValues,
};
pub use schema::{
    section, SectionSchema, DEFAULT_LEVEL, ESTYLE, IMAGE_BACKGROUND_TYPE, IMAGE_NAME_METHOD,
    SECTIONS,
};
pub use value::{format_dotnet_f32, ScalarKind, Value};
