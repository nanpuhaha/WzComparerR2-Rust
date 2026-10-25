//! `.img` payload parsing: turning one image's byte slice into a property tree.
//!
//! An image begins with an object type tag (`"Property"`, `"Canvas"`,
//! `"Sound_DX8"`, ...) followed by its payload. Inside a `"Property"` node each
//! entry is a name plus a one byte type discriminator.
//!
//! Ported from `Wz_Image.ExtractImg` / `ExtractValue` in WzComparerR2.

use crate::crypto::{self, KeyType, Keystream};
use crate::error::{Error, Result};
use crate::node::{BlobInfo, NodeId, Value, Vec2};
use crate::png::{PngInfo, TextureFormat};
use crate::reader::Slice;
use crate::sound::{self, SoundInfo};
use crate::tree::Tree;

/// Everything the image parser needs beyond the byte slice.
#[derive(Debug)]
pub struct ImageContext {
    /// Keystream used for property names and object type tags.
    pub keys: Keystream,
    /// Adjustment applied to internal string references. Zero inside images.
    pub string_ref_addend: i32,
}

impl ImageContext {
    pub fn new(key: KeyType) -> Self {
        ImageContext {
            keys: Keystream::new(key),
            string_ref_addend: 0,
        }
    }
}

/// Parse an image's payload, hanging its properties off `root`.
///
/// `root` is the node that represents the `.img` itself; children are added
/// directly to it. Callers must have seeked `img` to the start of the image.
pub fn parse_image(
    tree: &mut Tree,
    root: NodeId,
    img: &mut Slice,
    ctx: &mut ImageContext,
) -> Result<()> {
    img.seek(0);
    let tag = img.read_object_type_name(&mut ctx.keys, ctx.string_ref_addend)?;
    parse_object(tree, root, img, ctx, &tag)
}

/// Parse a Lua-bearing image (`.img` whose name ends in `lua`).
///
/// Lua payloads have no type tag: the image is a sequence of length-prefixed
/// encrypted chunks that concatenate into the script source.
pub fn parse_lua_image(tree: &mut Tree, root: NodeId, img: &mut Slice) -> Result<()> {
    let mut source = String::new();
    while img.pos() < img.file_len() {
        match img.read_u8()? {
            0x01 => {
                let len = img.read_compressed_i32()?.max(0) as usize;
                let mut buf = img.read_vec(len)?;
                // Each chunk picks its own key by whichever one yields the most
                // printable bytes, matching `TryDetectLuaEnc`.
                let key = crypto::detect_key_type_by_printability(&buf);
                Keystream::new(key).apply(&mut buf, 0);
                source.push_str(&String::from_utf8_lossy(&buf));
            }
            other => {
                return Err(Error::invalid(format!(
                    "unknown Lua chunk flag 0x{other:02X} at +{}",
                    img.pos()
                )))
            }
        }
    }
    tree.get_mut(root).value = Some(Value::Text(source));
    Ok(())
}

/// Parse one object whose type tag has already been read.
fn parse_object(
    tree: &mut Tree,
    parent: NodeId,
    r: &mut Slice,
    ctx: &mut ImageContext,
    tag: &str,
) -> Result<()> {
    match tag {
        "Property" => {
            r.skip(2);
            let n = r.read_compressed_i32()?;
            for _ in 0..n {
                parse_extended(tree, parent, r, ctx)?;
            }
        }
        "Shape2D#Vector2D" => {
            let x = r.read_compressed_i32()?;
            let y = r.read_compressed_i32()?;
            tree.get_mut(parent).value = Some(Value::Vector(Vec2 { x, y }));
        }
        "Canvas" => parse_canvas(tree, parent, r, ctx)?,
        "Shape2D#Convex2D" => {
            let n = r.read_compressed_i32()?;
            let mut points = Vec::with_capacity(n.max(0) as usize);
            for _ in 0..n {
                // Each entry is a full nested object; the C# reads it into a
                // throwaway node and insists it is a vector.
                let scratch = tree.alloc("");
                let tag = r.read_object_type_name(&mut ctx.keys, ctx.string_ref_addend)?;
                if tag != "Shape2D#Vector2D" {
                    return Err(Error::invalid(format!(
                        "Convex2D contains a '{tag}' where a vector was expected"
                    )));
                }
                let x = r.read_compressed_i32()?;
                let y = r.read_compressed_i32()?;
                points.push(Vec2 { x, y });
                // The scratch node is detached: never attached to a parent, so
                // it stays out of every tree walk.
                let _ = scratch;
            }
            tree.get_mut(parent).value = Some(Value::Convex(points));
        }
        "Sound_DX8" => parse_sound(tree, parent, r, ctx)?,
        "UOL" => {
            r.skip(1);
            let target = r.read_image_string(&mut ctx.keys, ctx.string_ref_addend)?;
            tree.get_mut(parent).value = Some(Value::Uol(target));
        }
        "RawData" => parse_raw(tree, parent, r, ctx)?,
        "Canvas#Video" => parse_video(tree, parent, r, ctx)?,
        other => return Err(Error::invalid(format!("unknown WZ object tag '{other}'"))),
    }
    Ok(())
}

/// Parse one `Extended` entry: a name, a type discriminator, and a payload.
fn parse_extended(
    tree: &mut Tree,
    parent: NodeId,
    r: &mut Slice,
    ctx: &mut ImageContext,
) -> Result<()> {
    let name = r.read_image_string(&mut ctx.keys, ctx.string_ref_addend)?;
    let node = tree.add_child(parent, name);
    let flag = r.read_u8()?;
    match flag {
        0x00 => {}
        0x02 => {
            let v = r.read_i16()?;
            tree.get_mut(node).value = Some(Value::Short(v));
        }
        0x03 => {
            let v = r.read_compressed_i32()?;
            tree.get_mut(node).value = Some(Value::Int(v));
        }
        0x0B => {
            let v = r.read_i16()? != 0;
            tree.get_mut(node).value = Some(Value::Bool(v));
        }
        0x04 => {
            let v = r.read_compressed_f32()?;
            tree.get_mut(node).value = Some(Value::Float(v));
        }
        0x05 => {
            let v = r.read_f64()?;
            tree.get_mut(node).value = Some(Value::Double(v));
        }
        0x08 => {
            let v = r.read_image_string(&mut ctx.keys, ctx.string_ref_addend)?;
            tree.get_mut(node).value = Some(Value::Text(v));
        }
        0x09 => {
            let len = r.read_i32()?;
            if len < 0 {
                return Err(Error::invalid(format!("negative object length {len}")));
            }
            let end = r.pos() + len as u64;
            let tag = r.read_object_type_name(&mut ctx.keys, ctx.string_ref_addend)?;
            parse_object(tree, node, r, ctx, &tag)?;
            if r.pos() != end {
                return Err(Error::invalid(format!(
                    "object not fully consumed: expected to stop at +{end}, stopped at +{}",
                    r.pos()
                )));
            }
        }
        0x13 => {
            // Stored as an unsigned 32-bit int; surfaced as `Int` to match the
            // C# `uint` -> "int" tag mapping.
            let v = r.read_compressed_u32()?;
            tree.get_mut(node).value = Some(Value::Int(v as i32));
        }
        0x14 => {
            let v = r.read_compressed_i64()?;
            tree.get_mut(node).value = Some(Value::Long(v));
        }
        other => {
            return Err(Error::invalid(format!(
                "unknown property type 0x{other:02X} at +{}",
                r.pos()
            )))
        }
    }
    Ok(())
}

/// Several headers (canvas, sound, raw data) start with a version byte and an
/// optional embedded sub-property. Read both.
fn read_versioned_subproperty(
    tree: &mut Tree,
    parent: NodeId,
    r: &mut Slice,
    ctx: &mut ImageContext,
) -> Result<()> {
    r.skip(1);
    if r.read_u8()? == 0x01 {
        r.skip(2);
        let n = r.read_compressed_i32()?;
        for _ in 0..n {
            parse_extended(tree, parent, r, ctx)?;
        }
    }
    Ok(())
}

fn parse_canvas(
    tree: &mut Tree,
    parent: NodeId,
    r: &mut Slice,
    ctx: &mut ImageContext,
) -> Result<()> {
    read_versioned_subproperty(tree, parent, r, ctx)?;

    let width = r.read_compressed_i32()?;
    let height = r.read_compressed_i32()?;
    let form = r.read_compressed_i32()?;
    let scale = r.read_u8()? as u32;
    let pages = r.read_compressed_i32()?;
    let unknown1 = r.read_compressed_i32()?;
    r.skip(2); // two reserved bytes
    let data_len = r.read_u32()?;
    let offset = r.pos();

    let format = TextureFormat::from_i32(form)
        .ok_or_else(|| Error::unsupported(format!("unknown canvas format {form}")))?;

    tree.get_mut(parent).value = Some(Value::Canvas(PngInfo {
        width,
        height,
        data_len,
        format,
        scale,
        pages: pages.max(0) as u32,
        unknown1,
        offset: offset as u32,
    }));
    r.skip(data_len as u64);
    Ok(())
}

fn parse_raw(tree: &mut Tree, parent: NodeId, r: &mut Slice, ctx: &mut ImageContext) -> Result<()> {
    let ver = r.read_u8()?;
    if ver == 1 && r.read_u8()? == 0x01 {
        r.skip(2);
        let n = r.read_compressed_i32()?;
        for _ in 0..n {
            parse_extended(tree, parent, r, ctx)?;
        }
    }
    let len = r.read_compressed_i32()?.max(0);
    let offset = r.pos();
    tree.get_mut(parent).value = Some(Value::Raw(BlobInfo {
        offset: offset as u32,
        data_len: len as u32,
    }));
    r.skip(len as u64);
    Ok(())
}

fn parse_video(
    tree: &mut Tree,
    parent: NodeId,
    r: &mut Slice,
    ctx: &mut ImageContext,
) -> Result<()> {
    r.skip(1);
    if r.read_u8()? == 0x01 {
        r.skip(2);
        let n = r.read_compressed_i32()?;
        for _ in 0..n {
            parse_extended(tree, parent, r, ctx)?;
        }
    }
    r.skip(1); // unknown
    let len = r.read_compressed_i32()?.max(0);
    let offset = r.pos();
    tree.get_mut(parent).value = Some(Value::Video(BlobInfo {
        offset: offset as u32,
        data_len: len as u32,
    }));
    r.skip(len as u64);
    Ok(())
}

fn parse_sound(
    tree: &mut Tree,
    parent: NodeId,
    r: &mut Slice,
    ctx: &mut ImageContext,
) -> Result<()> {
    let ver = r.read_u8()?;
    if ver == 1 && r.read_u8()? == 0x01 {
        r.skip(2);
        let n = r.read_compressed_i32()?;
        for _ in 0..n {
            parse_extended(tree, parent, r, ctx)?;
        }
    }

    let data_len = r.read_compressed_i32()?.max(0);
    let ms = r.read_compressed_i32()?.max(0);
    let decl = r.read_u8()?;
    let major_type = r.read_guid()?;
    let subtype = r.read_guid()?;
    r.skip(1); // FixedSizeSamples
    r.skip(1); // TemporalCompression
    let _format_type = r.read_guid()?;

    let mut info = SoundInfo {
        offset: 0,
        data_len: data_len as u32,
        ms: ms as u32,
        major_type,
        subtype,
        has_format: false,
        format: None,
        is_mpeg_layer3_format: false,
    };

    // `soundDecl == 2` means a format block follows. Its length tells us whether
    // it is a bare WAVEFORMATEX or a full MPEGLAYER3WAVEFORMAT.
    if decl == 2 {
        let fmt_len = r.read_compressed_i32()?.max(0) as usize;
        let mut fmt_bytes = r.read_vec(fmt_len)?;
        if let Some((f, mpeg)) = decode_format_block(&mut fmt_bytes) {
            info.format = Some(f);
            info.is_mpeg_layer3_format = mpeg;
            info.has_format = true;
        }
    }

    info.offset = r.pos() as u32;
    tree.get_mut(parent).value = Some(Value::Sound(info));
    r.skip(data_len as u64);
    Ok(())
}

/// Decode a `WAVEFORMATEX` / `MPEGLAYER3WAVEFORMAT` block.
///
/// The block is obfuscated, and since GMS v256 some clients use a *different*
/// key for it than for property names, so brute force the three legacy keys and
/// keep the first whose declared size matches the buffer.
fn decode_format_block(raw: &mut [u8]) -> Option<(sound::WaveFormatEx, bool)> {
    for key in KeyType::DETECTION_ORDER {
        let mut buf = raw.to_vec();
        Keystream::new(key).apply(&mut buf, 0);
        if let Some(f) = sound::parse_wave_format_ex(&buf) {
            if sound::looks_like_wave_format_ex(&buf, &f) {
                let mpeg = buf.len() == sound::MPEG_LAYER3_WAVE_FORMAT_SIZE;
                return Some((f, mpeg));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Materialise `bytes` as a throwaway `.img` and open it.
    fn tmp_slice(bytes: Vec<u8>) -> Slice {
        let dir = std::env::temp_dir().join(format!("wz-img-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(format!("{:p}.img", &bytes as *const _));
        std::fs::write(&p, &bytes).unwrap();
        Slice::open(&p).unwrap()
    }

    /// Emit a `0x73`-tagged object type name.
    fn push_inline_tag(out: &mut Vec<u8>, name: &str) {
        out.push(0x73);
        push_masked_string(out, name);
    }

    /// Emit a masked, length-prefixed single-byte string.
    fn push_masked_string(out: &mut Vec<u8>, text: &str) {
        out.push((text.len() as i8).wrapping_neg() as u8);
        for (i, b) in text.bytes().enumerate() {
            out.push(b ^ (0xAAu8).wrapping_add(i as u8));
        }
    }

    /// Build a `"Property"` image with the given `Extended` entries.
    ///
    /// Each entry is a `0x00` "inline string follows" flag, the masked key, the
    /// type byte, and the payload.
    fn build_property_image(entries: &[(&str, u8, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        push_inline_tag(&mut out, "Property");
        out.extend_from_slice(&[0, 0]); // reserved
        out.push(entries.len() as u8); // compressed count
        for (key, flag, payload) in entries {
            out.push(0x00);
            push_masked_string(&mut out, key);
            out.push(*flag);
            out.extend_from_slice(payload);
        }
        out
    }

    #[test]
    fn parses_a_property_with_scalars() {
        // A `float` payload is a compressed int holding its bit pattern, and
        // 0x3F000000 does not fit in one byte, so it needs the `-128` escape.
        let half_bits: i32 = 0.5f32.to_bits() as i32;
        let mut float_bytes = vec![0x80u8];
        float_bytes.extend_from_slice(&half_bits.to_le_bytes());

        let bytes = build_property_image(&[
            (
                "name",
                0x08,
                &[
                    0x00,
                    3u8.wrapping_neg(),
                    b'a' ^ 0xAA,
                    b'b' ^ 0xAB,
                    b'c' ^ 0xAC,
                ],
            ),
            ("count", 0x03, &[7]),
            ("ratio", 0x04, &float_bytes),
            ("flag", 0x0B, &[1, 0]),
        ]);
        let mut s = tmp_slice(bytes);
        let mut tree = Tree::new();
        let root = tree.alloc("Test.img");
        let mut ctx = ImageContext::new(KeyType::Bms);
        parse_image(&mut tree, root, &mut s, &mut ctx).unwrap();

        let name = tree.child(root, "name").unwrap();
        assert_eq!(tree.get(name).value, Some(Value::Text("abc".into())));
        let count = tree.child(root, "count").unwrap();
        assert_eq!(tree.get(count).value, Some(Value::Int(7)));
        let ratio = tree.child(root, "ratio").unwrap();
        assert_eq!(tree.get(ratio).value, Some(Value::Float(0.5)));
        let flag = tree.child(root, "flag").unwrap();
        assert_eq!(tree.get(flag).value, Some(Value::Bool(true)));
    }

    #[test]
    fn parses_a_nested_property() {
        let mut bytes = Vec::new();
        push_inline_tag(&mut bytes, "Property");
        bytes.extend_from_slice(&[0, 0]);
        bytes.push(1); // one entry

        bytes.push(0x00);
        push_masked_string(&mut bytes, "sub");
        bytes.push(0x09); // extended object
        let inner_len_pos = bytes.len();
        bytes.extend_from_slice(&[0, 0, 0, 0]); // length, patched below
        push_inline_tag(&mut bytes, "Property");
        bytes.extend_from_slice(&[0, 0]);
        bytes.push(1);
        bytes.push(0x00);
        push_masked_string(&mut bytes, "x");
        bytes.push(0x03);
        bytes.push(42);
        let inner_len = (bytes.len() - inner_len_pos - 4) as i32;
        bytes[inner_len_pos..inner_len_pos + 4].copy_from_slice(&inner_len.to_le_bytes());

        let mut s = tmp_slice(bytes);
        let mut tree = Tree::new();
        let root = tree.alloc("Test.img");
        let mut ctx = ImageContext::new(KeyType::Bms);
        parse_image(&mut tree, root, &mut s, &mut ctx).unwrap();

        let sub = tree.child(root, "sub").unwrap();
        assert!(tree.get(sub).is_property());
        let x = tree.child(sub, "x").unwrap();
        assert_eq!(tree.get(x).value, Some(Value::Int(42)));
    }

    #[test]
    fn parses_convex2d() {
        let mut bytes = Vec::new();
        push_inline_tag(&mut bytes, "Shape2D#Convex2D");
        bytes.push(3); // point count
        for (x, y) in [(1i32, 2i32), (3, 4), (5, 6)] {
            push_inline_tag(&mut bytes, "Shape2D#Vector2D");
            bytes.push(x as u8);
            bytes.push(y as u8);
        }

        let mut s = tmp_slice(bytes);
        let mut tree = Tree::new();
        let root = tree.alloc("Test.img");
        let mut ctx = ImageContext::new(KeyType::Bms);
        parse_image(&mut tree, root, &mut s, &mut ctx).unwrap();

        match tree.get(root).value {
            Some(Value::Convex(ref pts)) => {
                assert_eq!(pts.len(), 3);
                assert_eq!(pts[2], Vec2 { x: 5, y: 6 });
            }
            ref other => panic!("expected convex, got {other:?}"),
        }
        // The throwaway nodes used while reading points must not be attached.
        assert!(tree.get(root).children.is_empty());
    }

    #[test]
    fn unknown_tag_is_reported() {
        let mut bytes = Vec::new();
        push_inline_tag(&mut bytes, "Shape2D#Bogus");
        let mut s = tmp_slice(bytes);
        let mut tree = Tree::new();
        let root = tree.alloc("Test.img");
        let mut ctx = ImageContext::new(KeyType::Bms);
        let err = parse_image(&mut tree, root, &mut s, &mut ctx).unwrap_err();
        assert!(format!("{err}").contains("Shape2D#Bogus"), "{err}");
    }

    #[test]
    fn convex_rejects_non_vector_entries() {
        let mut bytes = Vec::new();
        push_inline_tag(&mut bytes, "Shape2D#Convex2D");
        bytes.push(1);
        // A Convex2D where a Vector2D was required.
        push_inline_tag(&mut bytes, "Shape2D#Convex2D");
        bytes.push(0);

        let mut s = tmp_slice(bytes);
        let mut tree = Tree::new();
        let root = tree.alloc("Test.img");
        let mut ctx = ImageContext::new(KeyType::Bms);
        assert!(parse_image(&mut tree, root, &mut s, &mut ctx).is_err());
    }
}
