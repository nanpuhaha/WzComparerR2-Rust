//! 메이플스토리 Classic World 의 Unity 데이터 읽기(원본 `WzComparerR2.UnityLib`, #105).
//!
//! 바닥 계층(#148): UnityFS 번들, Addressable Shield, SerializedFile.
//! 오브젝트·텍스처(#149): Texture2D·Sprite·SpriteAtlas·TextAsset·AudioClip 등 파서, 픽셀 풀기,
//! 스프라이트시트 에셋. WZJS(#150): WZ 트리를 담는 형식을 트리로. Classic 카탈로그와
//! "Unity 폴더 열기"(#151)는 이 위에 쌓는다.

pub mod audio;
pub mod bundle;
pub mod classic;
pub mod error;
pub mod objects;
pub mod reader;
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod sample;
pub mod serialized;
pub mod spritesheet;
pub mod stream;
pub mod texture;
pub mod wzjs;

pub use bundle::{BundleNode, UnityFsBundle};
pub use error::{Result, UnityError};
pub use objects::{class_id, PPtr, RectF, SpriteInfo, Texture2DInfo};
pub use reader::ByteReader;
pub use serialized::{External, ObjectInfo, ScriptType, SerializedFile, SerializedType};
pub use spritesheet::{SpriteSheetAsset, WzssRect, WzssSprite};
pub use stream::{wrap_if_shielded, DataStream, FileStream, MemoryStream};
pub use texture::{decode_pixels, fetch_pixels, fetch_pixels_flipped, RgbaImage};
pub use wzjs::{WzjsNode, WzjsValue};
