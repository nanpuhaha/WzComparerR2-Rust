//! 메이플스토리 Classic World 의 Unity 데이터 읽기(원본 `WzComparerR2.UnityLib`, #105).
//!
//! 이 크레이트는 바닥 계층이다(#148): UnityFS 번들, Addressable Shield, SerializedFile.
//! 오브젝트 파서·텍스처(#149), WZJS(#150), Classic 카탈로그와 "Unity 폴더 열기"(#151)는
//! 이 위에 쌓는다.

pub mod bundle;
pub mod error;
pub mod reader;
pub mod serialized;
pub mod stream;

pub use bundle::{BundleNode, UnityFsBundle};
pub use error::{Result, UnityError};
pub use reader::ByteReader;
pub use serialized::{External, ObjectInfo, ScriptType, SerializedFile, SerializedType};
pub use stream::{wrap_if_shielded, DataStream, FileStream, MemoryStream};
