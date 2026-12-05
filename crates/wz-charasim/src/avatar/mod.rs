//! Character avatar simulation, assembly, and software rendering module.

pub mod action;
pub mod assembler;
pub mod character;
pub mod compositor;
pub mod part;

pub use action::{CharacterAction, Expression, WeaponActionMapper, WeaponType};
pub use assembler::{AssembledFrame, AssembledLayer, AvatarAssembler};
pub use character::CharacterModel;
pub use compositor::{AvatarCompositor, CompositedImage};
pub use part::{AvatarFrameData, AvatarPart, AvatarPartKind, EarType};
