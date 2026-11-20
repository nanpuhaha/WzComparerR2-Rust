//! WZ property serialization and PKG1 archive repacking pipeline.

pub mod data_dir_saver;
pub mod package_writer;
#[allow(clippy::module_inception)]
pub mod repacker;
pub mod serializer;

pub use data_dir_saver::{DataDirOptions, DataDirectorySaver, DataSaveReport};
pub use package_writer::{
    build_pkg1_archive, build_pkg1_archive_with_key, PackageNode, DEFAULT_HEADER_LEN,
};
pub use repacker::RePacker;
pub use serializer::{
    write_prop_key, write_prop_key_with_key, write_type_tag, write_type_tag_with_key, write_vint,
    write_wz_string, write_wz_string_with_key, PropertySerializer,
};
