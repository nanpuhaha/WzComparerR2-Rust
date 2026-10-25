# Glossary

Domain terms for WzDumper-Rust. Architecture vocabulary (module, interface, seam, …) lives in the `codebase-design` skill.

**PKG1 version**: The MapleStory client version of a PKG1 archive. Never stored directly; it is recovered by trying candidates until the decoded image offsets are self-consistent. Its decimal digits derive the *hash version* used to decode offsets. Resolved by [`pkg1::open`](crates/wz-core/src/pkg1.rs).

**encver**: The 2-byte checksum over the key derived from the PKG1 version, stored right after the header. Removed in KMST1132, and the header alone cannot always tell whether it is present, so both readings of the header are tried. When absent the version is pinned to 777.

**Canvas**: An image asset node inside a WZ property tree. Holds texture dimensions, format (ARGB8888, DXT1..5, BC7, RGBA32F, etc.), scale, and optional multi-page animation frames. Callers access it via [`Structure::canvas_png`](crates/wz-core/src/structure.rs) which inflates, decrypts, pixel-decodes, tone-maps HDR samples, and PNG-encodes behind a single interface.

**FormatAdapter**: The internal seam separating property tree walking and asset extraction from target serialization format (XML / JSON). Implemented by [`XmlAdapter`](crates/wz-core/src/dumper/xml.rs) and [`JsonAdapter`](crates/wz-core/src/dumper/json.rs).

**NodeEntry**: The shared front-end node summary struct [`NodeEntry`](crates/wz-core/src/node.rs) and traversal method [`Structure::flatten_image_nodes`](crates/wz-core/src/structure.rs). Provides standard path, scalar dump rendering, property classification via [`ValueKind`](crates/wz-core/src/node.rs), and child counts consumed uniformly by CLI, Python, and Wasm front ends.

**Session**: High-level archive facade alias [`Session`](crates/wz-core/src/structure.rs) over [`Structure`](crates/wz-core/src/structure.rs), providing unified archive opening, navigation, image flattening, asset extraction, and node summaries.

**Shard**: An auxiliary numeric split container (e.g. `Morph_000.wz`, `Base_000.wz`) in KMST1125 folder layouts. Its directory entries and images are merged transparently into the base archive's tree (`Structure::root`) so that callers navigate canonical WZ relative paths without synthetic shard container folder names.
