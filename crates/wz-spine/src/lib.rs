//! Spine 애니메이션 감지와 CPU 렌더(#111).
//!
//! 원본 WzComparerR2 는 `WzComparerR2.Common/SpineLoader.cs` 로 아틀라스(`*.atlas`)와 스켈레톤
//! (`*.json`·`*.skel`·이름만 있는 바이너리)을 짝짓고 버전을 읽은 뒤, 미리 빌드한
//! `spine-monogame.dll`(2.1 과 4.x 런타임)로 그린다.
//!
//! * [`detect`]: 버전 문자열 읽기(JSON `skeleton.spine`, 바이너리 머리). 이 저장소의 코드다.
//! * [`raster`]: 텍스처 삼각형을 RGBA 버퍼에 그리는 CPU 래스터라이저. 이 저장소의 코드다.
//! * `runtime`(기능 `runtime`): 공식 런타임(`rusty_spine` 0.7, Spine 4.1)으로 포즈를 계산한다.
//!   Spine Runtimes License 를 따르므로 기본으로 꺼져 있다. 2.1 데이터는 아직 그리지 못한다.

pub mod detect;
pub mod raster;
#[cfg(feature = "runtime")]
pub mod runtime;

pub use detect::{major_version, read_version_binary, read_version_json, SkelFormat, SpineVersion};

/// 이 빌드에 Spine 런타임이 들어 있는지.
#[must_use]
pub const fn runtime_available() -> bool {
    cfg!(feature = "runtime")
}

/// 공식 런타임(`rusty_spine` 0.7)이 읽는 Spine 버전(`major.minor`).
///
/// 실데이터(Windows 확인, #139)의 아틀라스 1813개는 4.1 바이너리 989개, 2.1 822개였고 4.2 는 없었다.
pub const RUNTIME_VERSION: &str = "4.1";

/// 이 빌드의 런타임이 읽는 Spine 버전(`major.minor`). 런타임이 없으면 `None`.
#[must_use]
pub const fn runtime_version() -> Option<&'static str> {
    if cfg!(feature = "runtime") {
        Some(RUNTIME_VERSION)
    } else {
        None
    }
}
