//! End-to-end tests against synthetic WZ files.
//!
//! These assemble real `PKG1` archives byte by byte — header, directory tree,
//! hashed offsets, and payloads — then dump them and inspect the output. That
//! exercises the whole chain: header parsing, key detection, version detection,
//! property parsing, texture decoding, sound extraction, and both serialisers.
//!
//! Fixtures are unencrypted (`BMS`), which keeps them readable; the obfuscation
//! paths are covered by the unit tests in `crypto`.

use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::write::ZlibEncoder;
use flate2::Compression;
use wz_core::dumper::{DumpOptions, Dumper, Format, LinkType, Stats};
use wz_core::{png, sound, KeyType, Structure};

/// Client version used by the fixtures.
///
/// 776 is chosen because the key derived from it is *odd*, which makes the
/// directory-offset transform invertible — see `pkg1::pkg1_calc_offset`.
const CLIENT_VERSION: u32 = 776;
const HEADER_LEN: u32 = 60;

// ---------------------------------------------------------------------------
// Byte-level helpers
// ---------------------------------------------------------------------------

/// Emit a WZ variable-length integer.
///
/// Always using the wide `-128` escape costs four extra bytes but makes every
/// field a fixed size, so the builder can compute offsets before writing them.
fn vint(v: i32, out: &mut Vec<u8>) {
    out.push(0x80);
    out.extend_from_slice(&v.to_le_bytes());
}

fn mask_ascii(text: &str, out: &mut Vec<u8>) {
    out.push((text.len() as i8).wrapping_neg() as u8);
    for (i, b) in text.bytes().enumerate() {
        out.push(b ^ (0xAAu8).wrapping_add(i as u8));
    }
}

/// A `0x73`-tagged object type name.
fn tag(name: &str, out: &mut Vec<u8>) {
    out.push(0x73);
    mask_ascii(name, out);
}

/// A `0x00`-flagged property name.
fn key(name: &str, out: &mut Vec<u8>) {
    out.push(0x00);
    mask_ascii(name, out);
}

/// The WZ image checksum: the sum of every byte.
fn checksum(bytes: &[u8]) -> i32 {
    bytes.iter().map(|&b| b as i64).sum::<i64>() as i32
}

/// Solve for the `hashed` field that makes an offset field decode to `target`.
///
/// A directory entry stores two fields: an offset position and a hash. The
/// transform complements, multiplies by the version key, rotates, and only then
/// XORs the hash in:
///
/// ```text
/// decoded = (ROL(d, d & 31) ^ hashed) + header_len * 2
/// ```
///
/// Because the hash is applied last, XORing it shifts the decoded value by the
/// same amount — so a fixture can place payloads wherever it likes by choosing
/// the hash instead. Solving for the *offset position* would not work: the
/// rotation amount is derived from the value being rotated, which leaves the
/// forward map with holes and makes inversion impossible.
fn compute_pkg1_hash_version(version: u32) -> u32 {
    let mut sum: u32 = 0;
    for ch in version.to_string().chars() {
        sum = sum
            .wrapping_shl(5)
            .wrapping_add((ch as u32).wrapping_add(1));
    }
    sum
}

fn pkg1_calc_offset(header_len: u32, hash_version: u32, file_pos: u64, hashed: u32) -> u64 {
    let mut o = (file_pos.wrapping_sub(header_len as u64)) as u32;
    o = !o;
    o = o.wrapping_mul(hash_version);
    o = o.wrapping_sub(0x581C3F6D);
    let distance = o & 0x1F;
    o = o.rotate_left(distance);
    o ^= hashed;
    o = o.wrapping_add(header_len.wrapping_mul(2));
    o as u64
}

fn solve_hashed(header_len: u32, hash_version: u32, offset_pos: u64, target: u64) -> u32 {
    // Decode once with hash 0 to recover the pre-XOR value.
    let base = pkg1_calc_offset(header_len, hash_version, offset_pos, 0);
    let pre = base.wrapping_sub(header_len as u64 * 2);
    (pre ^ target.wrapping_sub(header_len as u64 * 2)) as u32
}

// ---------------------------------------------------------------------------
// Property payload builders
// ---------------------------------------------------------------------------

/// Builds a `"Property"` object payload.
struct Prop {
    out: Vec<u8>,
    entries: usize,
    /// Where the 5 byte entry count lives, so `finish` can patch it.
    count_at: usize,
}

impl Prop {
    fn new() -> Self {
        let mut out = Vec::new();
        tag("Property", &mut out);
        out.extend_from_slice(&[0, 0]); // two reserved bytes
        let count_at = out.len();
        // Reserve the entry count; the wide -128 form is a fixed 5 bytes.
        out.push(0x80);
        out.extend_from_slice(&[0, 0, 0, 0]);
        Prop {
            out,
            entries: 0,
            count_at,
        }
    }

    fn scalar(&mut self, name: &str, flag: u8, payload: &[u8]) -> &mut Self {
        key(name, &mut self.out);
        self.out.push(flag);
        self.out.extend_from_slice(payload);
        self.entries += 1;
        self
    }

    fn text(&mut self, name: &str, value: &str) -> &mut Self {
        let mut payload = Vec::new();
        payload.push(0x00); // ReadImageString flag (0x00 = inline string)
        mask_ascii(value, &mut payload);
        self.scalar(name, 0x08, &payload)
    }

    fn int(&mut self, name: &str, value: i32) -> &mut Self {
        let mut payload = Vec::new();
        vint(value, &mut payload);
        self.scalar(name, 0x03, &payload)
    }

    fn float(&mut self, name: &str, value: f32) -> &mut Self {
        // A float payload is a compressed int holding the bit pattern.
        let mut payload = Vec::new();
        vint(value.to_bits() as i32, &mut payload);
        self.scalar(name, 0x04, &payload)
    }

    fn bool(&mut self, name: &str, value: bool) -> &mut Self {
        self.scalar(name, 0x0B, &[i16::from(value) as u8, 0])
    }

    /// A nested sub-property.
    fn child(&mut self, name: &str, inner: Prop) -> &mut Self {
        let body = inner.finish();
        self.object(name, |o| o.extend_from_slice(&body))
    }

    /// A `Canvas`.
    fn canvas(&mut self, name: &str, w: i32, h: i32, payload: &[u8]) -> &mut Self {
        let (w, h, payload) = (w, h, payload.to_vec());
        self.object(name, move |o| {
            tag("Canvas", o);
            o.push(0x00); // no sub-property
            o.push(0x00);
            vint(w, o);
            vint(h, o);
            vint(png::TextureFormat::Argb8888 as i32, o);
            o.push(0x00); // scale
            vint(0, o); // pages
            vint(0, o); // unknown1
            o.extend_from_slice(&[0, 0]); // reserved
            o.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            o.extend_from_slice(&payload);
        })
    }

    /// A `Shape2D#Vector2D`.
    fn vector(&mut self, name: &str, x: i32, y: i32) -> &mut Self {
        self.object(name, |o| {
            tag("Shape2D#Vector2D", o);
            vint(x, o);
            vint(y, o);
        })
    }

    /// A `Shape2D#Convex2D`.
    fn convex(&mut self, name: &str, points: &[(i32, i32)]) -> &mut Self {
        let points = points.to_vec();
        self.object(name, move |o| {
            tag("Shape2D#Convex2D", o);
            vint(points.len() as i32, o);
            for (x, y) in &points {
                tag("Shape2D#Vector2D", o);
                vint(*x, o);
                vint(*y, o);
            }
        })
    }

    /// A `UOL` pointing at a sibling node.
    fn uol(&mut self, name: &str, target: &str) -> &mut Self {
        let target = target.to_string();
        self.object(name, move |o| {
            tag("UOL", o);
            o.push(0x00); // reserved byte (skip(1))
            o.push(0x00); // ReadImageString flag (0x00 = inline string)
            mask_ascii(&target, o);
        })
    }

    /// A `Canvas` with an embedded link property (like `_inlink` or `_outlink`).
    fn canvas_with_link(&mut self, name: &str, link_type: &str, target: &str) -> &mut Self {
        let (link_type, target) = (link_type.to_string(), target.to_string());
        self.object(name, move |o| {
            tag("Canvas", o);
            o.push(0x00); // reserved
            o.push(0x01); // has sub-property
            o.extend_from_slice(&[0, 0]); // two reserved bytes
            vint(1, o); // 1 property
            key(&link_type, o);
            o.push(0x08); // string property
            o.push(0x00); // inline string
            mask_ascii(&target, o);

            // Canvas header with dummy payload (1 byte)
            vint(1, o); // width
            vint(1, o); // height
            vint(png::TextureFormat::Argb8888 as i32, o);
            o.push(0x00); // scale
            vint(0, o); // pages
            vint(0, o); // unknown1
            o.extend_from_slice(&[0, 0]); // reserved
            o.extend_from_slice(&1u32.to_le_bytes()); // data_len = 1
            o.push(0x00); // dummy byte
        })
    }

    /// A `RawData` blob.
    fn raw(&mut self, name: &str, blob: &[u8]) -> &mut Self {
        let blob = blob.to_vec();
        self.object(name, move |o| {
            tag("RawData", o);
            o.push(0x00); // version 0: no sub-property
            vint(blob.len() as i32, o);
            o.extend_from_slice(&blob);
        })
    }

    /// A `Sound_DX8` carrying headerless 8-bit mono PCM.
    fn sound_pcm(&mut self, name: &str, rate: u32, samples: &[u8]) -> &mut Self {
        let (rate, samples) = (rate, samples.to_vec());
        self.object(name, move |o| {
            tag("Sound_DX8", o);
            o.push(0x01); // version 1
            o.push(0x00); // no sub-property
            vint(samples.len() as i32, o); // data length
            vint(500, o); // duration, ms
            o.push(0x02); // a format block follows
                          // The DirectShow media type, in wire order.
            o.extend_from_slice(&sound::MEDIATYPE_STREAM);
            o.extend_from_slice(&sound::MEDIASUBTYPE_WAVE);
            o.push(0x01); // FixedSizeSamples
            o.push(0x00); // TemporalCompression
            o.extend_from_slice(&[0u8; 16]); // FormatType
                                             // ...then the format block itself.
            vint(18, o); // packed WAVEFORMATEX size
            o.extend_from_slice(&wave_format_ex_pcm(rate));
            o.extend_from_slice(&samples);
        })
    }

    /// Wrap a type-tagged object in an `Extended` entry (`0x09`).
    fn object<F: FnOnce(&mut Vec<u8>)>(&mut self, name: &str, f: F) -> &mut Self {
        key(name, &mut self.out);
        self.out.push(0x09);
        let start = self.out.len();
        self.out.extend_from_slice(&[0, 0, 0, 0]); // length, patched below
        f(&mut self.out);
        let len = (self.out.len() - start - 4) as i32;
        self.out[start..start + 4].copy_from_slice(&len.to_le_bytes());
        self.entries += 1;
        self
    }

    fn finish(mut self) -> Vec<u8> {
        let at = self.count_at + 1; // skip the 0x80 escape byte
        self.out[at..at + 4].copy_from_slice(&(self.entries as i32).to_le_bytes());
        self.out
    }
}

/// A packed `WAVEFORMATEX` describing 8-bit mono PCM.
fn wave_format_ex_pcm(rate: u32) -> [u8; 18] {
    let mut f = [0u8; 18];
    f[0..2].copy_from_slice(&sound::WAVE_FORMAT_PCM.to_le_bytes());
    f[2..4].copy_from_slice(&1u16.to_le_bytes()); // channels
    f[4..8].copy_from_slice(&rate.to_le_bytes());
    f[8..12].copy_from_slice(&rate.to_le_bytes()); // avg bytes per sec
    f[12..14].copy_from_slice(&1u16.to_le_bytes()); // block align
    f[14..16].copy_from_slice(&8u16.to_le_bytes()); // bits per sample
    f[16..18].copy_from_slice(&0u16.to_le_bytes()); // cbSize
    f
}

/// A 2x2 RGBA canvas: a version byte followed by a zlib stream.
fn canvas_payload(pixels: &[u8; 16]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(pixels).unwrap();
    let zlib = enc.finish().unwrap();

    let mut out = vec![0x00u8]; // format / version byte
    out.extend_from_slice(&zlib);
    out
}

// ---------------------------------------------------------------------------
// Archive builder
// ---------------------------------------------------------------------------

enum Node {
    /// A sub-directory (`0x03`).
    Dir(String, Vec<Node>),
    /// An image (`0x04`).
    Img(String, Vec<u8>),
}

impl Node {
    /// Bytes this entry occupies in its own level's listing:
    /// node type, masked name, data length, checksum, offset and hash.
    ///
    /// Both variable-length integers use the wide `-128` form, so they are a
    /// fixed 5 bytes each.
    fn listing_len(&self) -> usize {
        let name_len = match self {
            Node::Img(n, _) | Node::Dir(n, _) => n.len(),
        };
        1 + 1 + name_len + 5 + 5 + 4
    }

    /// Total bytes this subtree's listings occupy, including every level's
    /// entry count.
    fn listing_len_recursive(nodes: &[Node]) -> usize {
        // 5 bytes for this level's entry count.
        let mut total = 5;
        for n in nodes {
            total += n.listing_len();
        }
        for n in nodes {
            if let Node::Dir(_, kids) = n {
                total += Node::listing_len_recursive(kids);
            }
        }
        total
    }
}

const TYPE_DIRECTORY: u8 = 0x03;
const TYPE_IMAGE: u8 = 0x04;

/// Emit one directory level, then recurse into each sub-directory.
///
/// `slots` walks the pre-assigned `(offset_pos, hashed, target)` triples in the
/// same order the search produced them.
fn emit_level(
    nodes: &[Node],
    dir_slots: &[Slot],
    image_slots: &[Slot],
    dir_idx: &mut usize,
    img_idx: &mut usize,
    bytes: &mut Vec<u8>,
) {
    vint(nodes.len() as i32, bytes);
    for n in nodes {
        match n {
            Node::Dir(name, _) => {
                bytes.push(TYPE_DIRECTORY);
                mask_ascii(name, bytes);
                vint(0, bytes); // data length
                vint(0, bytes); // checksum
                let s = &dir_slots[*dir_idx];
                assert_eq!(bytes.len() as u64, s.offset_pos);
                bytes.extend_from_slice(&s.hashed.to_le_bytes());
                *dir_idx += 1;
            }
            Node::Img(name, payload) => {
                bytes.push(TYPE_IMAGE);
                mask_ascii(name, bytes);
                vint(payload.len() as i32, bytes);
                vint(checksum(payload), bytes);
                let s = &image_slots[*img_idx];
                assert_eq!(bytes.len() as u64, s.offset_pos);
                bytes.extend_from_slice(&s.hashed.to_le_bytes());
                *img_idx += 1;
            }
        }
    }
    for n in nodes {
        if let Node::Dir(_, kids) = n {
            emit_level(kids, dir_slots, image_slots, dir_idx, img_idx, bytes);
        }
    }
}

fn plan_positions(
    nodes: &[Node],
    cursor: &mut u64,
    dir_positions: &mut Vec<u64>,
    image_positions: &mut Vec<u64>,
) {
    let mut temp = Vec::new();
    vint(nodes.len() as i32, &mut temp);
    *cursor += temp.len() as u64;

    for n in nodes {
        match n {
            Node::Dir(name, _) => {
                let mut entry = Vec::new();
                entry.push(TYPE_DIRECTORY);
                mask_ascii(name, &mut entry);
                vint(0, &mut entry);
                vint(0, &mut entry);
                *cursor += entry.len() as u64;
                dir_positions.push(*cursor);
                *cursor += 4; // hashed u32
            }
            Node::Img(name, payload) => {
                let mut entry = Vec::new();
                entry.push(TYPE_IMAGE);
                mask_ascii(name, &mut entry);
                vint(payload.len() as i32, &mut entry);
                vint(checksum(payload), &mut entry);
                *cursor += entry.len() as u64;
                image_positions.push(*cursor);
                *cursor += 4; // hashed u32
            }
        }
    }
    for n in nodes {
        if let Node::Dir(_, kids) = n {
            plan_positions(kids, cursor, dir_positions, image_positions);
        }
    }
}

/// A pre-assigned offset field: where it sits and what hash it carries.
struct Slot {
    offset_pos: u64,
    hashed: u32,
}

/// Assemble a `PKG1` archive from a directory tree.
fn build_wz(nodes: &[Node]) -> Vec<u8> {
    let header_len = HEADER_LEN as usize;
    let hv = compute_pkg1_hash_version(CLIENT_VERSION);
    let encver = {
        let mut e = 0xFFu32;
        for shift in [24, 16, 8, 0] {
            e ^= (hv >> shift) & 0xFF;
        }
        e as u16
    };

    let dir_start = header_len as u64 + 2; // header + encver
    let dir_end = dir_start + Node::listing_len_recursive(nodes) as u64;

    let mut dir_positions = Vec::new();
    let mut image_positions = Vec::new();
    let mut cursor_plan = dir_start;
    plan_positions(
        nodes,
        &mut cursor_plan,
        &mut dir_positions,
        &mut image_positions,
    );
    assert_eq!(cursor_plan, dir_end);

    // Sub-directory entries must decode to distinct offsets inside the listing.
    let dir_slots: Vec<Slot> = dir_positions
        .iter()
        .enumerate()
        .map(|(i, &pos)| {
            let target = dir_start + i as u64;
            Slot {
                offset_pos: pos,
                hashed: solve_hashed(HEADER_LEN, hv, pos, target),
            }
        })
        .collect();

    // Images are laid out contiguously right after the listing.
    let images = all_images(nodes);
    let mut cursor = dir_end;
    let mut image_slots = Vec::with_capacity(images.len());
    for (i, (_, payload)) in images.iter().enumerate() {
        let pos = image_positions[i];
        image_slots.push(Slot {
            offset_pos: pos,
            hashed: solve_hashed(HEADER_LEN, hv, pos, cursor),
        });
        cursor += payload.len() as u64;
    }
    let data_end = cursor;

    // Header.
    let mut bytes: Vec<u8> = vec![0u8; header_len];
    bytes[0..4].copy_from_slice(b"PKG1");
    bytes[4..12].copy_from_slice(&((data_end - dir_start) as i64).to_le_bytes());
    bytes[12..16].copy_from_slice(&(header_len as i32).to_le_bytes());
    bytes.extend_from_slice(&encver.to_le_bytes());

    // Directory listing.
    {
        let mut dir_idx = 0usize;
        let mut img_idx = 0usize;
        emit_level(
            nodes,
            &dir_slots,
            &image_slots,
            &mut dir_idx,
            &mut img_idx,
            &mut bytes,
        );
        assert_eq!(dir_idx, dir_slots.len());
        assert_eq!(img_idx, image_slots.len());
    }
    assert_eq!(
        bytes.len() as u64,
        dir_end,
        "the listing must end exactly where the directory area ends"
    );

    // Payloads, which are contiguous because the slots were assigned that way.
    for (_, payload) in &images {
        bytes.extend_from_slice(payload);
    }
    assert_eq!(bytes.len() as u64, data_end);
    bytes
}

/// Every image, in listing order, as `(name, payload)`.
fn all_images(nodes: &[Node]) -> Vec<(String, &Vec<u8>)> {
    let mut out = Vec::new();
    fn walk<'a>(nodes: &'a [Node], out: &mut Vec<(String, &'a Vec<u8>)>) {
        for n in nodes {
            match n {
                Node::Img(name, payload) => out.push((name.clone(), payload)),
                Node::Dir(_, kids) => walk(kids, out),
            }
        }
    }
    walk(nodes, &mut out);
    out
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn tmp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("wz-e2e-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// A two-image archive: one flat, one nested under a sub-directory.
fn sample_archive() -> Vec<u8> {
    let mut flat = Prop::new();
    flat.text("name", "hello")
        .int("count", 1234)
        .float("ratio", 0.5)
        .bool("flag", true)
        .vector("origin", -3, 7)
        .convex("hull", &[(0, 0), (10, 0), (10, 10)])
        .canvas("icon", 2, 2, &canvas_payload(&canvas_pixels()))
        .uol("alias", "icon")
        .raw("blob", b"\x01\x02\x03\x04")
        .sound_pcm("beep", 8000, &[0x80, 0x81, 0x82, 0x83])
        .child("nested", {
            let mut inner = Prop::new();
            inner.text("deep", "value").int("n", -7);
            inner
        });
    let flat = flat.finish();

    let mut sub = Prop::new();
    sub.text("title", "one hundred").int("price", 100);
    let sub = sub.finish();

    build_wz(&[
        Node::Img("Flat.img".into(), flat),
        Node::Dir("Item".into(), vec![Node::Img("100.img".into(), sub)]),
    ])
}

/// An archive with linked canvases (`_inlink`, `_outlink`, `UOL`) for transparent resolution tests.
fn linked_archive() -> Vec<u8> {
    let mut flat = Prop::new();
    flat.canvas("icon", 2, 2, &canvas_payload(&canvas_pixels()))
        .canvas_with_link("inlink_icon", "_inlink", "icon")
        .canvas_with_link("uol_child_icon", "UOL", "icon")
        .uol("alias", "icon");
    let flat = flat.finish();

    let mut sub = Prop::new();
    sub.text("title", "one hundred")
        .int("price", 100)
        .canvas_with_link("outlink_icon", "_outlink", "Flat.img/icon");
    let sub = sub.finish();

    build_wz(&[
        Node::Img("Flat.img".into(), flat),
        Node::Dir("Item".into(), vec![Node::Img("100.img".into(), sub)]),
    ])
}

/// Red, green, blue, white as a 2x2 RGBA image.
fn canvas_pixels() -> [u8; 16] {
    [
        255, 0, 0, 255, 0, 255, 0, 255, //
        0, 0, 255, 255, 255, 255, 255, 255,
    ]
}

fn write_fixture(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, sample_archive()).unwrap();
    p
}

fn write_linked_fixture(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, linked_archive()).unwrap();
    p
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn loads_an_archive_and_reports_its_shape() {
    let dir = tmp_dir("load");
    let path = write_fixture(&dir, "Sample.wz");

    let wz = Structure::load(&path).expect("archive should load");
    assert_eq!(wz.version, Some(CLIENT_VERSION));
    assert_eq!(wz.encryption, "None");
    assert_eq!(wz.image_count, 2);
    assert!(!wz.use_list_wz);

    // The directory tree is Flat.img plus an Item folder holding 100.img.
    let root = wz.root;
    assert!(wz.tree.child(root, "Flat.img").is_some());
    let item = wz.tree.child(root, "Item").expect("Item directory");
    assert!(wz.tree.child(item, "100.img").is_some());

    // Checksums should validate for the real payloads.
    for i in 0..wz.image_count {
        assert!(wz.verify_checksum(i).unwrap(), "image {i} checksum");
    }
}

#[test]
fn parses_properties_of_every_scalar_type() {
    let dir = tmp_dir("props");
    let path = write_fixture(&dir, "Sample.wz");
    let mut wz = Structure::load(&path).unwrap();

    let root = wz.root;
    let flat = wz.tree.child(root, "Flat.img").unwrap();
    wz.extract_image(wz.tree.get(flat).image.unwrap()).unwrap();

    assert_eq!(
        wz.tree.get(wz.tree.child(flat, "name").unwrap()).value,
        Some(wz_core::Value::Text("hello".into()))
    );
    assert_eq!(
        wz.tree.get(wz.tree.child(flat, "count").unwrap()).value,
        Some(wz_core::Value::Int(1234))
    );
    assert_eq!(
        wz.tree.get(wz.tree.child(flat, "ratio").unwrap()).value,
        Some(wz_core::Value::Float(0.5))
    );
    assert_eq!(
        wz.tree.get(wz.tree.child(flat, "flag").unwrap()).value,
        Some(wz_core::Value::Bool(true))
    );

    match &wz.tree.get(wz.tree.child(flat, "origin").unwrap()).value {
        Some(wz_core::Value::Vector(v)) => assert_eq!((v.x, v.y), (-3, 7)),
        other => panic!("expected a vector, got {other:?}"),
    }
    match &wz.tree.get(wz.tree.child(flat, "hull").unwrap()).value {
        Some(wz_core::Value::Convex(pts)) => assert_eq!(pts.len(), 3),
        other => panic!("expected a convex, got {other:?}"),
    }
    match &wz.tree.get(wz.tree.child(flat, "alias").unwrap()).value {
        Some(wz_core::Value::Uol(t)) => assert_eq!(t, "icon"),
        other => panic!("expected a UOL, got {other:?}"),
    }

    // A nested sub-property.
    let nested = wz.tree.child(flat, "nested").unwrap();
    assert!(wz.tree.get(nested).is_property());
    assert_eq!(
        wz.tree.get(wz.tree.child(nested, "deep").unwrap()).value,
        Some(wz_core::Value::Text("value".into()))
    );
    assert_eq!(
        wz.tree.get(wz.tree.child(nested, "n").unwrap()).value,
        Some(wz_core::Value::Int(-7))
    );
}

#[test]
fn decodes_a_canvas_to_png() {
    let dir = tmp_dir("canvas");
    let path = write_fixture(&dir, "Sample.wz");
    let mut wz = Structure::load(&path).unwrap();

    let root = wz.root;
    let flat = wz.tree.child(root, "Flat.img").unwrap();
    let img = wz.tree.get(flat).image.unwrap();
    wz.extract_image(img).unwrap();
    let canvas = wz.tree.child(flat, "icon").unwrap();

    match &wz.tree.get(canvas).value {
        Some(wz_core::Value::Canvas(info)) => {
            assert_eq!((info.width, info.height), (2, 2));
            assert_eq!(info.format, png::TextureFormat::Argb8888);
            assert_eq!(info.actual_pages(), 1);
        }
        other => panic!("expected a canvas, got {other:?}"),
    }

    let png_bytes = wz.canvas_png(img, canvas, 0).unwrap();
    // Validate that it's a valid PNG with 2x2 dimensions and correct PNG header
    assert_eq!(
        &png_bytes[0..8],
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
    );
    // Read PNG back with image/png decoder or check IHDR chunk
    // IHDR: 4 bytes len + "IHDR" + 4 bytes width (2) + 4 bytes height (2)
    assert_eq!(&png_bytes[12..16], b"IHDR");
    assert_eq!(&png_bytes[16..20], &2u32.to_be_bytes());
    assert_eq!(&png_bytes[20..24], &2u32.to_be_bytes());
}

#[test]
fn transparent_canvas_link_resolution_inlink_outlink_uol() {
    let dir = tmp_dir("canvas-links");
    let path = write_linked_fixture(&dir, "Linked.wz");
    let mut wz = Structure::load(&path).unwrap();

    let root = wz.root;
    let flat = wz.tree.child(root, "Flat.img").unwrap();
    let flat_img = wz.tree.get(flat).image.unwrap();
    wz.extract_image(flat_img).unwrap();

    let source_canvas = wz.tree.child(flat, "icon").unwrap();
    let inlink_canvas = wz.tree.child(flat, "inlink_icon").unwrap();
    let uol_canvas = wz.tree.child(flat, "alias").unwrap();

    // Direct extraction of source canvas
    let source_png = wz.canvas_png(flat_img, source_canvas, 0).unwrap();
    let (sw, sh, source_rgba) = wz.canvas_rgba8(flat_img, source_canvas, 0).unwrap();
    assert_eq!((sw, sh), (2, 2));

    // Transparent resolution via _inlink (same image)
    let inlink_png = wz.canvas_png(flat_img, inlink_canvas, 0).unwrap();
    assert_eq!(
        inlink_png, source_png,
        "inlink PNG bytes must match source canvas"
    );
    let (iw, ih, inlink_rgba) = wz.canvas_rgba8(flat_img, inlink_canvas, 0).unwrap();
    assert_eq!((iw, ih), (sw, sh));
    assert_eq!(
        inlink_rgba, source_rgba,
        "inlink RGBA pixels must match source canvas"
    );

    // Transparent resolution via UOL (same image)
    let uol_png = wz.canvas_png(flat_img, uol_canvas, 0).unwrap();
    assert_eq!(
        uol_png, source_png,
        "uol PNG bytes must match source canvas"
    );
    let (uw, uh, uol_rgba) = wz.canvas_rgba8(flat_img, uol_canvas, 0).unwrap();
    assert_eq!((uw, uh), (sw, sh));
    assert_eq!(
        uol_rgba, source_rgba,
        "uol RGBA pixels must match source canvas"
    );

    // Transparent resolution via UOL child string tag
    let uol_child_canvas = wz.tree.child(flat, "uol_child_icon").unwrap();
    let uol_child_png = wz.canvas_png(flat_img, uol_child_canvas, 0).unwrap();
    assert_eq!(
        uol_child_png, source_png,
        "uol child property PNG bytes must match source canvas"
    );
    let (cw, ch, uol_child_rgba) = wz.canvas_rgba8(flat_img, uol_child_canvas, 0).unwrap();
    assert_eq!((cw, ch), (sw, sh));
    assert_eq!(
        uol_child_rgba, source_rgba,
        "uol child property RGBA pixels must match source canvas"
    );

    // Transparent resolution via _outlink (cross image)
    let item_dir = wz.tree.child(root, "Item").unwrap();
    let sub = wz.tree.child(item_dir, "100.img").unwrap();
    let sub_img = wz.tree.get(sub).image.unwrap();
    wz.extract_image(sub_img).unwrap();
    let outlink_canvas = wz.tree.child(sub, "outlink_icon").unwrap();

    let outlink_png = wz.canvas_png(sub_img, outlink_canvas, 0).unwrap();
    assert_eq!(
        outlink_png, source_png,
        "outlink PNG bytes must match source canvas"
    );
    let (ow, oh, outlink_rgba) = wz.canvas_rgba8(sub_img, outlink_canvas, 0).unwrap();
    assert_eq!((ow, oh), (sw, sh));
    assert_eq!(
        outlink_rgba, source_rgba,
        "outlink RGBA pixels must match source canvas"
    );
}

#[test]
fn wraps_pcm_sounds_in_a_wav_container() {
    let dir = tmp_dir("sound");
    let path = write_fixture(&dir, "Sample.wz");
    let mut wz = Structure::load(&path).unwrap();

    let root = wz.root;
    let flat = wz.tree.child(root, "Flat.img").unwrap();
    let img = wz.tree.get(flat).image.unwrap();
    wz.extract_image(img).unwrap();
    let beep = wz.tree.child(flat, "beep").unwrap();

    let (bytes, ext) = wz.sound_bytes(img, beep).unwrap();
    assert_eq!(ext, ".wav");
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    // 44 byte header plus the four samples.
    assert_eq!(bytes.len(), 48);
    assert_eq!(&bytes[44..], &[0x80, 0x81, 0x82, 0x83]);
}

#[test]
fn dumps_xml_with_assets() {
    let dir = tmp_dir("xml");
    let path = write_fixture(&dir, "Sample.wz");
    let out = dir.join("out");

    let mut wz = Structure::load(&path).unwrap();
    let stats = dump(&mut wz, &out, Format::Xml, LinkType::Copy, true);

    let base = out.join("Sample.wz").join("Sample.wz");
    let flat_xml = base.join("Flat.img.xml");
    assert!(flat_xml.is_file(), "expected {}", flat_xml.display());
    let text = std::fs::read_to_string(&flat_xml).unwrap();

    // Element shapes, matching WzXmlExtractor.
    assert!(text.contains("<imgdir name=\"Flat.img\">"), "{text}");
    assert!(
        text.contains("<string name=\"name\" value=\"hello\""),
        "{text}"
    );
    assert!(
        text.contains("<int name=\"count\" value=\"1234\""),
        "{text}"
    );
    assert!(
        text.contains("<float name=\"ratio\" value=\"0.5\""),
        "{text}"
    );
    assert!(
        text.contains("<boolean name=\"flag\" value=\"True\""),
        "{text}"
    );
    assert!(
        text.contains("<vector name=\"origin\" x=\"-3\" y=\"7\""),
        "{text}"
    );
    assert!(text.contains("<convex name=\"hull\">"), "{text}");
    assert!(
        text.contains("<canvas name=\"icon\" width=\"2\" height=\"2\">"),
        "{text}"
    );
    assert!(
        text.contains("<uol name=\"alias\" value=\"icon\">"),
        "{text}"
    );
    assert!(text.contains("<raw name=\"blob\">"), "{text}");
    assert!(text.contains("<sound name=\"beep\">"), "{text}");
    assert!(text.contains("<imgdir name=\"nested\">"), "{text}");

    // Assets land next to the property tree, inside the image folder.
    let png_path = base.join("Flat.img").join("Flat.img").join("icon.png");
    assert!(png_path.is_file(), "expected {}", png_path.display());
    let png_bytes = std::fs::read(&png_path).unwrap();
    assert_eq!(&png_bytes[1..4], b"PNG", "written file must be a PNG");

    // Sounds use the running path, so they sit beside the property tree rather
    // than inside the image asset folder.
    let wav = base.join("Flat.img").join("beep.wav");
    assert!(wav.is_file(), "expected {}", wav.display());

    // The nested image lands under its directory.
    let nested = base.join("Item").join("100.img.xml");
    assert!(nested.is_file(), "expected {}", nested.display());

    assert_eq!(stats.images_dumped, 2);
    assert!(stats.assets_written >= 2);
    assert_eq!(stats.errors, 0);
}

#[test]
fn dumps_json_with_assets() {
    let dir = tmp_dir("json");
    let path = write_fixture(&dir, "Sample.wz");
    let out = dir.join("out");

    let mut wz = Structure::load(&path).unwrap();
    let stats = dump(&mut wz, &out, Format::Json, LinkType::Copy, true);

    let json_path = out
        .join("Sample.wz")
        .join("Sample.wz")
        .join("Flat.img.json");
    assert!(json_path.is_file(), "expected {}", json_path.display());
    let text = std::fs::read_to_string(&json_path).unwrap();

    // Integers are real JSON numbers; floats and booleans are strings, matching
    // WzJsonExtractor's use of C# numeric formatting.
    assert!(text.contains("\"name\": \"hello\""), "{text}");
    assert!(text.contains("\"count\": 1234"), "{text}");
    assert!(text.contains("\"ratio\": \"0.5\""), "{text}");
    assert!(text.contains("\"flag\": \"True\""), "{text}");
    assert!(text.contains("\"origin\": {\"x\": -3, \"y\": 7}"), "{text}");
    assert!(text.contains("\"alias\": \"icon\""), "{text}");
    assert!(text.contains("\"width\": 2, \"height\": 2"), "{text}");

    // Unlike the original, which emits a stream with trailing commas, this is a
    // well-formed document and can be parsed directly.
    let parsed: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("invalid JSON ({e}): {text}"));
    assert_eq!(parsed["Flat.img"]["name"], "hello");
    assert_eq!(parsed["Flat.img"]["count"], 1234);
    assert_eq!(parsed["Flat.img"]["ratio"], "0.5");
    assert_eq!(parsed["Flat.img"]["flag"], "True");
    assert_eq!(parsed["Flat.img"]["origin"]["x"], -3);
    assert_eq!(parsed["Flat.img"]["alias"], "icon");
    assert_eq!(parsed["Flat.img"]["hull"][2]["y"], 10);
    assert_eq!(parsed["Flat.img"]["nested"]["n"], -7);

    assert_eq!(stats.images_dumped, 2);
    assert_eq!(stats.errors, 0);
}

#[test]
fn honours_the_link_type() {
    let dir = tmp_dir("links");
    let path = write_fixture(&dir, "Sample.wz");

    for kind in [LinkType::Copy, LinkType::Hard, LinkType::Symbolic] {
        let out = dir.join(format!("out-{}", kind.name()));
        let mut wz = Structure::load(&path).unwrap();
        let stats = dump(&mut wz, &out, Format::Xml, kind, true);
        assert_eq!(stats.errors, 0, "{} mode reported errors", kind.name());
        let icon = out
            .join("Sample.wz")
            .join("Sample.wz")
            .join("Flat.img")
            .join("Flat.img")
            .join("icon.png");
        assert!(
            icon.is_file(),
            "{} mode did not write the canvas",
            kind.name()
        );
    }
}

#[test]
fn version_suffix_and_overwrite_behaviour() {
    let dir = tmp_dir("layout");
    let path = write_fixture(&dir, "Sample.wz");

    // The client version can be appended to the folder name.
    let out = dir.join("out-versioned");
    let mut wz = Structure::load(&path).unwrap();
    let dumper = Dumper::new(
        &mut wz,
        DumpOptions {
            output_root: out.clone(),
            version_in_folder: true,
            ..Default::default()
        },
    );
    assert_eq!(dumper.folder_name(), format!("Sample.wz_v{CLIENT_VERSION}"));
    drop(dumper);

    // Without it, the plain name is used, and a second run adds a suffix rather
    // than clobbering the first.
    let out = dir.join("out-plain");
    let mut wz = Structure::load(&path).unwrap();
    Dumper::new(
        &mut wz,
        DumpOptions {
            output_root: out.clone(),
            ..Default::default()
        },
    )
    .dump_all()
    .unwrap();
    assert!(out.join("Sample.wz").is_dir());

    let mut wz = Structure::load(&path).unwrap();
    let mut dumper = Dumper::new(
        &mut wz,
        DumpOptions {
            output_root: out.clone(),
            ..Default::default()
        },
    );
    dumper.dump_all().unwrap();
    assert_eq!(dumper.folder_name(), "Sample.wz-1");
    drop(dumper);
    assert!(out.join("Sample.wz-1").is_dir());
}

#[test]
fn overwriting_replaces_the_output_folder() {
    let dir = tmp_dir("overwrite");
    let path = write_fixture(&dir, "Sample.wz");
    let out = dir.join("out");

    let mut wz = Structure::load(&path).unwrap();
    Dumper::new(
        &mut wz,
        DumpOptions {
            output_root: out.clone(),
            ..Default::default()
        },
    )
    .dump_all()
    .unwrap();

    let mut wz = Structure::load(&path).unwrap();
    Dumper::new(
        &mut wz,
        DumpOptions {
            output_root: out.clone(),
            overwrite: true,
            ..Default::default()
        },
    )
    .dump_all()
    .unwrap();

    assert!(out.join("Sample.wz").is_dir());
    assert!(
        !out.join("Sample.wz-1").exists(),
        "overwrite must not create a suffix"
    );
}

#[test]
fn cancellation_stops_the_dump() {
    let dir = tmp_dir("cancel");
    let path = write_fixture(&dir, "Sample.wz");
    let out = dir.join("out");

    struct CancelNow;
    impl wz_core::dumper::Reporter for CancelNow {
        fn status(&self, _m: &str) {}
        fn error(&self, m: &str) {
            // The first canvas error is enough to stop the run; instead we
            // cancel up front so the test does not depend on error handling.
            let _ = m;
        }
    }

    let mut wz = Structure::load(&path).unwrap();
    let ctx = wz_core::dumper::Context::new(std::sync::Arc::new(CancelNow));
    ctx.cancel();
    let mut dumper = Dumper::with_context(
        &mut wz,
        DumpOptions {
            output_root: out.clone(),
            ..Default::default()
        },
        ctx.clone(),
    );
    dumper.dump_all().unwrap();
    assert!(ctx.cancelled());
    assert_eq!(
        dumper.stats.images_dumped, 0,
        "nothing should have been written"
    );
}

#[test]
fn rejects_a_file_that_is_not_a_wz() {
    let dir = tmp_dir("garbage");
    let p = dir.join("nope.wz");
    std::fs::write(&p, b"this is definitely not a WZ archive").unwrap();
    assert!(Structure::load(&p).is_err());
}

#[test]
fn loads_a_standalone_img() {
    let dir = tmp_dir("img");
    let mut flat = Prop::new();
    flat.text("k", "v").int("n", 1);
    let payload = flat.finish();

    let p = dir.join("Solo.img");
    std::fs::write(&p, &payload).unwrap();

    let mut wz = Structure::load(&p).unwrap();
    assert_eq!(wz.image_count, 1);
    assert_eq!(wz.encryption, "None");
    let node = wz
        .image_node(0)
        .expect("a standalone img has one image node");
    assert_eq!(wz.tree.get(node).text, "Solo.img");

    wz.extract_image(0).unwrap();
    assert_eq!(
        wz.tree.get(wz.tree.child(node, "k").unwrap()).value,
        Some(wz_core::Value::Text("v".into()))
    );
    assert_eq!(
        wz.tree.get(wz.tree.child(node, "n").unwrap()).value,
        Some(wz_core::Value::Int(1))
    );
}

/// Run one dump and return its stats.
fn dump(wz: &mut Structure, out: &Path, format: Format, link: LinkType, assets: bool) -> Stats {
    let mut dumper = Dumper::new(
        wz,
        DumpOptions {
            output_root: out.to_path_buf(),
            format,
            link_type: link,
            extract_assets: assets,
            ..Default::default()
        },
    );
    dumper.dump_all().unwrap();
    Stats {
        images_dumped: dumper.stats.images_dumped,
        assets_written: dumper.stats.assets_written,
        links_created: dumper.stats.links_created,
        links_fallback: dumper.stats.links_fallback,
        errors: dumper.stats.errors,
        warnings: dumper.stats.warnings,
    }
}

#[test]
fn flattens_image_nodes_into_front_end_entries() {
    let dir = tmp_dir("flatten");
    let path = write_fixture(&dir, "Sample.wz");
    let mut wz = Structure::load(&path).unwrap();

    let flat_idx = wz
        .images()
        .find(|(_, m)| m.name == "Flat.img")
        .map(|(i, _)| i)
        .unwrap();

    let entries = wz.flatten_image_nodes(flat_idx).unwrap();
    assert_eq!(entries.len(), 14);

    let by_img_path: std::collections::HashMap<_, _> =
        entries.iter().map(|e| (e.image_path.as_str(), e)).collect();

    let name = by_img_path.get("Flat.img/name").unwrap();
    assert_eq!(name.name, "name");
    assert_eq!(name.value.as_deref(), Some("hello"));
    assert_eq!(name.value_type, "string");
    assert!(!name.is_property);

    let deep = by_img_path.get("Flat.img/nested/deep").unwrap();
    assert_eq!(deep.name, "deep");
    assert_eq!(deep.value.as_deref(), Some("value"));
    assert_eq!(deep.value_type, "string");

    let canvas = by_img_path.get("Flat.img/icon").unwrap();
    assert!(canvas.is_canvas());
    assert_eq!(canvas.value_type, "canvas");

    // Test node_entry on a single node
    let root = wz.images[flat_idx].root;
    let icon_node = wz.find_path(root, "icon").unwrap();
    let entry = wz.node_entry(icon_node);
    assert_eq!(entry.image_path, "Flat.img/icon");
    assert!(entry.is_canvas());
}

#[test]
fn dumps_only_assets_mode() {
    let dir = tmp_dir("only-assets");
    let path = write_fixture(&dir, "Sample.wz");
    let out = dir.join("out");

    let mut wz = Structure::load(&path).unwrap();
    let mut dumper = Dumper::new(
        &mut wz,
        DumpOptions {
            output_root: out.clone(),
            only_assets: true,
            ..Default::default()
        },
    );
    dumper.dump_all().unwrap();

    let xml = out.join("Sample.wz").join("Sample.wz").join("Flat.img.xml");
    assert!(
        !xml.exists(),
        "XML should not be written in only-assets mode"
    );

    let png = out
        .join("Sample.wz")
        .join("Sample.wz")
        .join("Flat.img")
        .join("Flat.img")
        .join("icon.png");
    assert!(
        png.is_file(),
        "PNG asset should be written in only-assets mode"
    );
    assert_eq!(dumper.stats.images_dumped, 2);
    assert!(dumper.stats.assets_written >= 1);
}

#[test]
fn skip_canvas_and_skip_sound_options() {
    let dir = tmp_dir("skip-assets");
    let path = write_fixture(&dir, "Sample.wz");
    let out = dir.join("out");

    let mut wz = Structure::load(&path).unwrap();
    let mut dumper = Dumper::new(
        &mut wz,
        DumpOptions {
            output_root: out.clone(),
            skip_canvas: true,
            skip_sound: true,
            extract_assets: true,
            ..Default::default()
        },
    );
    dumper.dump_all().unwrap();

    let xml = out.join("Sample.wz").join("Sample.wz").join("Flat.img.xml");
    assert!(xml.is_file(), "XML should be written");

    let png = out
        .join("Sample.wz")
        .join("Sample.wz")
        .join("Flat.img")
        .join("Flat.img")
        .join("icon.png");
    assert!(
        !png.exists(),
        "PNG should not be written when skip_canvas is set"
    );

    let wav = out
        .join("Sample.wz")
        .join("Sample.wz")
        .join("Flat.img")
        .join("Flat.img")
        .join("beep.wav");
    assert!(
        !wav.exists(),
        "WAV should not be written when skip_sound is set"
    );
}

#[test]
fn dumps_with_filter_and_avoids_empty_dirs() {
    let dir = tmp_dir("filter-test");
    let path = write_fixture(&dir, "Sample.wz");

    // 1. Filter matching only Item/100.img
    let out1 = dir.join("out1");
    let mut wz = Structure::load(&path).unwrap();
    let mut dumper1 = Dumper::new(
        &mut wz,
        DumpOptions {
            output_root: out1.clone(),
            filter: Some("100*".to_string()),
            ..Default::default()
        },
    );
    dumper1.dump_all().unwrap();

    let flat_xml = out1
        .join("Sample.wz")
        .join("Sample.wz")
        .join("Flat.img.xml");
    assert!(!flat_xml.exists(), "Flat.img should be filtered out");

    let item_xml = out1
        .join("Sample.wz")
        .join("Sample.wz")
        .join("Item")
        .join("100.img.xml");
    assert!(item_xml.is_file(), "100.img should match filter");
    assert_eq!(dumper1.stats.images_dumped, 1);

    // 2. Filter matching nothing: no empty Item folder should be created
    let out2 = dir.join("out2");
    let mut wz2 = Structure::load(&path).unwrap();
    let mut dumper2 = Dumper::new(
        &mut wz2,
        DumpOptions {
            output_root: out2.clone(),
            filter: Some("NoSuchFile*".to_string()),
            ..Default::default()
        },
    );
    dumper2.dump_all().unwrap();

    let item_dir = out2.join("Sample.wz").join("Sample.wz").join("Item");
    assert!(
        !item_dir.exists(),
        "Item dir should not be created when all images are filtered out"
    );
    assert_eq!(dumper2.stats.images_dumped, 0);
}

#[test]
fn multi_shard_kmst1125_loading_and_attachment() {
    let dir = tmp_dir("multi-shard");
    let shard_dir = dir.join("Shard");
    std::fs::create_dir_all(&shard_dir).unwrap();

    // Shard.wz has directory "Sub" (no images directly in root), with Shard.ini
    let shard_wz_bytes = build_wz(&[Node::Dir("Sub".into(), vec![])]);
    std::fs::write(shard_dir.join("Shard.wz"), &shard_wz_bytes).unwrap();
    std::fs::write(
        shard_dir.join("Shard.ini"),
        b"[Directories]\r\nLastWzIndex=1\r\n",
    )
    .unwrap();

    // Shard_000.wz has directory "Sub" with "Shard0.img"
    let mut p0 = Prop::new();
    p0.text("msg", "hello shard 0");
    let img0_bytes = p0.finish();
    let shard_000_bytes = build_wz(&[Node::Dir(
        "Sub".into(),
        vec![Node::Img("Shard0.img".into(), img0_bytes)],
    )]);
    std::fs::write(shard_dir.join("Shard_000.wz"), &shard_000_bytes).unwrap();

    // Shard_001.wz also has directory "Sub" with "Shard1.img"
    let mut p1 = Prop::new();
    p1.text("msg", "hello shard 1");
    let img1_bytes = p1.finish();
    let shard_001_bytes = build_wz(&[Node::Dir(
        "Sub".into(),
        vec![Node::Img("Shard1.img".into(), img1_bytes)],
    )]);
    std::fs::write(shard_dir.join("Shard_001.wz"), &shard_001_bytes).unwrap();

    let mut wz = Structure::load(shard_dir.join("Shard.wz")).unwrap();
    assert_eq!(
        wz.files.len(),
        3,
        "must load base, Shard_000, and Shard_001"
    );
    assert_eq!(
        wz.images.len(),
        2,
        "must discover images across both shards"
    );

    // Must not create duplicate "Sub" directories under root
    let root_children = &wz.tree.get(wz.root).children;
    let sub_dirs: Vec<_> = root_children
        .iter()
        .filter(|&&c| wz.tree.get(c).text == "Sub")
        .collect();
    assert_eq!(
        sub_dirs.len(),
        1,
        "identical directories across shards must be merged into one, not duplicated"
    );

    // Path resolution must find both images under the single merged Sub
    let sub_node = *sub_dirs[0];
    assert!(wz.tree.child(sub_node, "Shard0.img").is_some());
    assert!(wz.tree.child(sub_node, "Shard1.img").is_some());

    wz.extract_image(1).unwrap();
    let node = wz.images[1].root;
    let msg_node = wz.tree.child(node, "msg").expect("msg prop");
    assert_eq!(
        wz.tree.get(msg_node).value,
        Some(wz_core::Value::Text("hello shard 1".into()))
    );
}

fn build_test_ms(file_name: &str, salt: &str, entry_names: &[&str]) -> Vec<u8> {
    use wz_core::snow2::Snow2;
    let lower = file_name.to_lowercase();
    let rand_byte_count = lower.chars().map(|c| c as usize).sum::<usize>() % 312 + 30;
    let rand_bytes: Vec<u8> = (0..rand_byte_count)
        .map(|i| (i as u8).wrapping_mul(7).wrapping_add(31))
        .collect();
    let salt_len = salt.len();
    let hashed_salt_len: i32 = i32::from(rand_bytes[0] ^ salt_len as u8);
    let salt_bytes: Vec<u8> = (0..salt_len)
        .flat_map(|i| [rand_bytes[i] ^ salt.as_bytes()[i], 0u8])
        .collect();

    let version: u8 = 2;
    let entry_count_field = entry_names.len() as i32;
    let hash: i32 = salt_bytes.as_chunks::<2>().0.iter().fold(
        hashed_salt_len
            .wrapping_add(version as i32)
            .wrapping_add(entry_count_field),
        |acc, pair| acc.wrapping_add(u16::from_le_bytes([pair[0], pair[1]]) as i32),
    );
    let mut header_block = [0u8; 9];
    header_block[0..4].copy_from_slice(&hash.to_le_bytes());
    header_block[4] = version;
    header_block[5..9].copy_from_slice(&entry_count_field.to_le_bytes());

    let hkey = {
        let combined: Vec<char> = format!("{lower}{salt}").chars().collect();
        let mut key = [0u8; 16];
        for (i, b) in key.iter_mut().enumerate() {
            *b = (combined[i % combined.len()] as u16).wrapping_add(i as u16) as u8;
        }
        key
    };
    Snow2::new(&hkey, None).encrypt(&mut header_block);

    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(&rand_bytes);
    out.extend_from_slice(&hashed_salt_len.to_le_bytes());
    out.extend_from_slice(&salt_bytes);
    out.extend_from_slice(&header_block);

    let pad = lower.chars().map(|c| (c as usize) * 3).sum::<usize>() % 212 + 33;
    out.extend(vec![0u8; pad]);

    let ekey = {
        let file_name_with_salt = format!("{lower}{salt}");
        let chars: Vec<u32> = file_name_with_salt.encode_utf16().map(u32::from).collect();
        let len = chars.len();
        let mut key = [0u8; 16];
        for (i, b) in key.iter_mut().enumerate() {
            *b = (i as u32 + ((i % 3 + 2) as u32) * chars[len - 1 - (i % len)]) as u8;
        }
        key
    };
    let mut cipher = Snow2::new(&ekey, None);
    for name in entry_names {
        let units: Vec<u16> = name.encode_utf16().collect();
        let mut name_bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
        let size = i32::try_from(units.len()).expect("test names are short");
        let mut rest = [0u8; 4 + 4 + 4 + 4 + 4 + 4 + 4 + 16];
        for (field, value) in [0i32, 0, 0, size, size, 0, 0].into_iter().enumerate() {
            let at = field * 4;
            rest[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        cipher.encrypt(&mut name_bytes);
        cipher.encrypt(&mut rest);
        out.extend_from_slice(&i32::try_from(units.len()).expect("short").to_le_bytes());
        out.extend_from_slice(&name_bytes);
        out.extend_from_slice(&rest);
    }
    out
}

#[test]
fn container_ingestion_and_kmst1125_discovery_with_ini_and_companion_packs() {
    let dir = tmp_dir("unified-container-kmst1125");
    let shard_dir = dir.join("Item");
    std::fs::create_dir_all(&shard_dir).unwrap();

    // Sibling .ini using pipe delimiter rather than equals delimiter
    std::fs::write(
        shard_dir.join("Item.ini"),
        b"[Directories]\r\nLastWzIndex|1\r\n",
    )
    .unwrap();

    // Base Item.wz with empty directory "Sub" and no images
    let base_wz_bytes = build_wz(&[Node::Dir("Sub".into(), vec![])]);
    std::fs::write(shard_dir.join("Item.wz"), &base_wz_bytes).unwrap();

    // Shard 0 with "Item0.img" under "Sub"
    let mut p0 = Prop::new();
    p0.text("tag", "item0");
    let shard_000_bytes = build_wz(&[Node::Dir(
        "Sub".into(),
        vec![Node::Img("Item0.img".into(), p0.finish())],
    )]);
    std::fs::write(shard_dir.join("Item_000.wz"), &shard_000_bytes).unwrap();

    // Shard 1 with "Item1.img" under "Sub"
    let mut p1 = Prop::new();
    p1.text("tag", "item1");
    let shard_001_bytes = build_wz(&[Node::Dir(
        "Sub".into(),
        vec![Node::Img("Item1.img".into(), p1.finish())],
    )]);
    std::fs::write(shard_dir.join("Item_001.wz"), &shard_001_bytes).unwrap();

    // Sibling Packs/ directory with Item_pack.ms containing "Sub/Companion.img"
    let packs_dir = dir.join("Packs");
    std::fs::create_dir_all(&packs_dir).unwrap();
    let ms_bytes = build_test_ms("Item_pack.ms", "salt", &["Sub/Companion.img"]);
    std::fs::write(packs_dir.join("Item_pack.ms"), &ms_bytes).unwrap();

    // Load base Item.wz through Structure::load
    let wz = Structure::load(shard_dir.join("Item.wz")).unwrap();

    assert_eq!(wz.files.len(), 4, "base + 2 shards + 1 companion pack");
    assert!(wz.files.iter().all(|file| file.root == wz.root));
    assert_eq!(
        wz.images.len(),
        3,
        "2 shard images + 1 companion pack image"
    );

    // All images must be reachable under tree
    let root_children = &wz.tree.get(wz.root).children;
    let sub_dirs: Vec<_> = root_children
        .iter()
        .filter(|&&c| wz.tree.get(c).text == "Sub")
        .collect();
    assert_eq!(
        sub_dirs.len(),
        1,
        "Sub directory must be merged, not duplicated"
    );

    let sub_node = *sub_dirs[0];
    assert!(wz.tree.child(sub_node, "Item0.img").is_some());
    assert!(wz.tree.child(sub_node, "Item1.img").is_some());

    // Companion MS bundle is merged transparently under Sub
    assert!(wz.tree.child(sub_node, "Companion.img").is_some());
    assert!(wz.images.iter().any(|im| im.name == "Sub/Companion.img"));
}

#[test]
fn loads_ms_bundle_from_memory_bytes() {
    let ms_bytes = build_test_ms("virtual_bundle.ms", "salt", &["Item/test.img"]);
    let wz = Structure::from_bytes(ms_bytes, "virtual_bundle.ms")
        .expect("should load MS bundle purely from in-memory bytes");
    assert_eq!(wz.files.len(), 1);
    assert_eq!(wz.images.len(), 1);
    assert_eq!(wz.images[0].name, "Item/test.img");
}

#[test]
fn loads_synthetic_pkg2_and_dumps_assets_and_xml() {
    let dir = tmp_dir("synthetic-pkg2");
    let wz_path = dir.join("SyntheticPkg2.wz");
    let out_dir = dir.join("out");

    let hash1 = 0x7FF9_ED95_DEAA_47A7u64;
    let hash_version = 0xB804_7BAB_2410_606Au64;

    let mut file_bytes = vec![0u8; 353];
    const KMST1206_HASH1: [usize; 8] = [0x4F, 0x4C, 0x15E, 0xE6, 0x155, 0x34, 0x51, 0x13F];
    const KMST1206_HASH2: [usize; 8] = [0xFF, 0x111, 0x98, 0x23, 0x1C, 0x39, 0xB0, 0x13D];
    const KMST1206_DATA: [usize; 4] = [0x27, 0x32, 0x1E, 0x12F];

    fn mask(offsets: &[usize]) -> Vec<u8> {
        offsets
            .iter()
            .map(|&o| (0x5Au8).wrapping_sub(0x65u8.wrapping_mul(o as u8)))
            .collect()
    }

    let m_h1 = mask(&KMST1206_HASH1);
    let m_h2 = mask(&KMST1206_HASH2);
    let m_data = mask(&KMST1206_DATA);

    let h1_bytes = hash1.to_le_bytes();
    for (i, &off) in KMST1206_HASH1.iter().enumerate() {
        file_bytes[off] = h1_bytes[i] ^ m_h1[i];
    }
    let h2_bytes = 0x1122_3344_5566_7788u64.to_le_bytes();
    for (i, &off) in KMST1206_HASH2.iter().enumerate() {
        file_bytes[off] = h2_bytes[i] ^ m_h2[i];
    }

    // Directory
    let mut dir_section = Vec::new();
    let count_key = wz_core::pkg2::compute_directory_count_key_1205(hash1, hash_version);
    let enc_count = ((1i64 << 16) as u64) ^ count_key;
    dir_section.push(0x80);
    dir_section.extend_from_slice(&(enc_count as i64).to_le_bytes());

    // Entry 1 (type 4):
    dir_section.push(0x04);

    // Payload: Property with Canvas using Prop builder
    let pixels: [u8; 16] = [
        0xFF, 0x00, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        0xFF,
    ];
    let canvas_data = canvas_payload(&pixels);
    let mut prop = Prop::new();
    prop.canvas("icon", 2, 2, &canvas_data);
    let payload = prop.finish();

    let payload_len = payload.len() as i32;
    let payload_cs = checksum(&payload);

    let len_key =
        wz_core::pkg2::compute_entry_field_key_1205(hash1, hash_version, dir_section.len() as u32);
    let enc_len = payload_len ^ (len_key as i32);
    dir_section.push(0x80);
    dir_section.extend_from_slice(&enc_len.to_le_bytes());

    let cs_key =
        wz_core::pkg2::compute_entry_field_key_1205(hash1, hash_version, dir_section.len() as u32);
    let enc_cs = payload_cs ^ (cs_key as i32);
    dir_section.push(0x80);
    dir_section.extend_from_slice(&enc_cs.to_le_bytes());

    let name_str = "CanvasItem.img";
    let rel_pos = dir_section.len() as u64;
    let keys = wz_core::pkg2::pkg2_dir_string_keys_v6(hash1, hash_version, rel_pos);
    let raw_len = -(name_str.len() as i16);
    dir_section.extend_from_slice(&raw_len.to_le_bytes());
    let mut encoded_name: Vec<u8> = name_str
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    for (i, b) in encoded_name.iter_mut().enumerate() {
        *b ^= keys[i % 16];
    }
    dir_section.extend_from_slice(&encoded_name);

    let target_payload_offset = 353 + dir_section.len() as u64 + 4;
    let offset_file_pos = 353 + dir_section.len() as u32;

    let mixed = wz_core::pkg2::compute_shared_hash_1205(hash1, hash_version) as u32;
    let hash1_low = hash1 as u32;
    let hash_version_low = hash_version as u32;
    let mut key = (mixed ^ 0x2545_F491u32).wrapping_add(hash1_low ^ hash_version_low);
    key = key
        .wrapping_mul(!offset_file_pos.wrapping_sub(353))
        .wrapping_add(0x2545_F491u32);
    key ^= 0xC2B2_AE3Du32.wrapping_mul(mixed) ^ 0x85EB_CA77u32.wrapping_mul(hash1_low);
    key = key.rotate_left((mixed ^ hash1_low ^ hash_version_low) & 0x1F);

    let delta = (target_payload_offset - 353) as u32;
    let hashed = !(delta ^ key);
    dir_section.extend_from_slice(&hashed.to_le_bytes());

    let total_data_len = (dir_section.len() + payload.len()) as u32;
    let enc_data_len = total_data_len ^ (u32::from_le_bytes(m_data.try_into().unwrap()));
    for (i, &off) in KMST1206_DATA.iter().enumerate() {
        file_bytes[off] = enc_data_len.to_le_bytes()[i];
    }

    file_bytes.extend_from_slice(&dir_section);
    file_bytes.extend_from_slice(&payload);

    std::fs::write(&wz_path, &file_bytes).unwrap();

    let mut wz = Structure::load(&wz_path).unwrap();
    assert_eq!(wz.version, Some(1206));
    assert_eq!(wz.images.len(), 1);
    assert_eq!(wz.images[0].name, "CanvasItem.img");

    let mut dumper = Dumper::new(
        &mut wz,
        DumpOptions {
            output_root: out_dir.clone(),
            extract_assets: true,
            format: Format::Xml,
            ..Default::default()
        },
    );
    dumper.dump_all().unwrap();

    let xml = out_dir
        .join("SyntheticPkg2.wz")
        .join("SyntheticPkg2.wz")
        .join("CanvasItem.img.xml");
    assert!(xml.is_file(), "XML must be written for PKG2 dump");

    let png = out_dir
        .join("SyntheticPkg2.wz")
        .join("SyntheticPkg2.wz")
        .join("CanvasItem.img")
        .join("CanvasItem.img")
        .join("icon.png");
    assert!(
        png.is_file(),
        "Decoded canvas PNG must be written for PKG2 dump"
    );
    assert_eq!(dumper.stats.images_dumped, 1);
    assert_eq!(dumper.stats.assets_written, 1);
    assert_eq!(dumper.stats.errors, 0);
}

#[test]
#[allow(deprecated)]
fn in_memory_image_xml_and_json_match_batch_dumper_output() {
    let dir = tmp_dir("in_memory_parity");
    let path = write_fixture(&dir, "Sample.wz");

    // Dump whole archive to disk via batch Dumper for both XML and JSON formats.
    let out_xml = dir.join("dump_xml");
    let mut wz_xml = Structure::load(&path).expect("archive should load");
    Dumper::new(
        &mut wz_xml,
        DumpOptions {
            output_root: out_xml.clone(),
            format: Format::Xml,
            ..Default::default()
        },
    )
    .dump_all()
    .expect("batch XML dump should succeed");

    let out_json = dir.join("dump_json");
    let mut wz_json = Structure::load(&path).expect("archive should load");
    Dumper::new(
        &mut wz_json,
        DumpOptions {
            output_root: out_json.clone(),
            format: Format::Json,
            ..Default::default()
        },
    )
    .dump_all()
    .expect("batch JSON dump should succeed");

    // Now verify that Structure::image_xml and Structure::image_json produce
    // byte-for-byte identical output to the files generated by the batch dumper.
    let mut wz = Structure::load(&path).expect("archive should load");
    let relative_paths = ["Flat.img", "Item/100.img"];

    for (img_idx, rel_path) in relative_paths.iter().enumerate() {
        let meta_name = wz.images[img_idx].name.clone();

        // 1. In-memory XML vs batch dumper on-disk XML
        let direct_xml = wz
            .image_xml(img_idx, None)
            .expect("image_xml should succeed");
        let disk_xml_path = out_xml
            .join("Sample.wz")
            .join("Sample.wz")
            .join(format!("{rel_path}.xml"));
        let disk_xml = std::fs::read_to_string(&disk_xml_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", disk_xml_path.display()));
        assert_eq!(
            direct_xml, disk_xml,
            "In-memory XML differs from batch dumper disk output for {meta_name}"
        );

        // 2. In-memory JSON vs batch dumper on-disk JSON
        let direct_json = wz
            .image_json(img_idx, None)
            .expect("image_json should succeed");
        let disk_json_path = out_json
            .join("Sample.wz")
            .join("Sample.wz")
            .join(format!("{rel_path}.json"));
        let disk_json = std::fs::read_to_string(&disk_json_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", disk_json_path.display()));
        assert_eq!(
            direct_json, disk_json,
            "In-memory JSON differs from batch dumper disk output for {meta_name}"
        );

        // 3. Backwards-compatibility: Dumper::render_image also matches for both formats
        let mut dumper_xml = Dumper::new(
            &mut wz,
            DumpOptions {
                format: Format::Xml,
                ..Default::default()
            },
        );
        let render_xml = dumper_xml.render_image(img_idx, "Dump").unwrap();
        assert_eq!(direct_xml, render_xml);

        let mut dumper_json = Dumper::new(
            &mut wz,
            DumpOptions {
                format: Format::Json,
                ..Default::default()
            },
        );
        let render_json = dumper_json.render_image(img_idx, "Dump").unwrap();
        assert_eq!(direct_json, render_json);
    }
}

#[test]
fn in_memory_serialization_errors_on_invalid_image() {
    let dir = tmp_dir("in_memory_err");
    let path = write_fixture(&dir, "Sample.wz");
    let mut wz = Structure::load(&path).expect("archive should load");

    assert!(wz.image_xml(999, None).is_err());
    assert!(wz.image_json(999, None).is_err());
}

fn malformed_property_image_with_partial_entry() -> Vec<u8> {
    let mut bytes = Vec::new();
    tag("Property", &mut bytes);
    bytes.extend_from_slice(&[0, 0]);
    vint(2, &mut bytes);
    key("first", &mut bytes);
    bytes.extend_from_slice(&[0x03, 42]);
    key("broken", &mut bytes);
    bytes.push(0xFF);
    bytes
}

#[test]
fn failed_image_extraction_rolls_back_and_is_safe_to_retry() {
    let bytes = build_wz(&[Node::Img(
        "Broken.img".into(),
        malformed_property_image_with_partial_entry(),
    )]);
    let mut wz = Structure::from_bytes(bytes, "Broken.wz").unwrap();
    assert_eq!(wz.key, KeyType::Bms);
    wz.images[0].key = KeyType::Gms;
    let root = wz.images[0].root;
    let before = wz.tree.get(root).clone();
    let node_count = wz.tree.len();

    for _ in 0..2 {
        assert!(wz.extract_image(0).is_err());
        assert_eq!(wz.tree.len(), node_count);
        assert_eq!(wz.tree.get(root), &before);
        assert!(!wz.images[0].extracted);
    }
}

#[test]
fn fallback_key_success_commits_one_image_tree() {
    let mut property = Prop::new();
    property.int("answer", 42);
    let bytes = build_wz(&[Node::Img("Fallback.img".into(), property.finish())]);
    let mut wz = Structure::from_bytes(bytes, "Fallback.wz").unwrap();
    assert_eq!(wz.key, KeyType::Bms);
    wz.images[0].key = KeyType::Gms;
    let root = wz.images[0].root;
    let node_count = wz.tree.len();

    wz.extract_image(0)
        .expect("file-wide key should parse the image");

    assert_eq!(wz.images[0].key, KeyType::Bms);
    assert_eq!(wz.tree.len(), node_count + 1);
    assert_eq!(
        wz.tree.get(wz.tree.child(root, "answer").unwrap()).value,
        Some(wz_core::Value::Int(42))
    );
}

#[test]
fn directory_loading_merges_multiple_archives_and_subdirectories() {
    let data_dir = tmp_dir("multi_archive_data");
    let base_dir = data_dir.join("Base");
    let char_dir = data_dir.join("Character");
    let cap_dir = char_dir.join("Cap");
    let item_dir = data_dir.join("Item");

    std::fs::create_dir_all(&base_dir).unwrap();
    std::fs::create_dir_all(&cap_dir).unwrap();
    std::fs::create_dir_all(&item_dir).unwrap();

    // 1. Base.wz: skeleton with Character, Item dirs and smap.img
    let mut smap = Prop::new();
    smap.text("name", "smap_val");
    let base_bytes = build_wz(&[
        Node::Dir("Character".into(), vec![]),
        Node::Dir("Item".into(), vec![]),
        Node::Img("smap.img".into(), smap.finish()),
    ]);
    std::fs::write(base_dir.join("Base.wz"), base_bytes).unwrap();

    // 2. Character.wz: Cap dir and char.img
    let mut char_prop = Prop::new();
    char_prop.int("body", 2000);
    let char_bytes = build_wz(&[
        Node::Dir("Cap".into(), vec![]),
        Node::Img("char.img".into(), char_prop.finish()),
    ]);
    std::fs::write(char_dir.join("Character.wz"), char_bytes).unwrap();

    // 3. Cap.wz: cap1.img
    let mut cap_prop = Prop::new();
    cap_prop.int("defense", 15);
    let cap_bytes = build_wz(&[Node::Img("cap1.img".into(), cap_prop.finish())]);
    std::fs::write(cap_dir.join("Cap.wz"), cap_bytes).unwrap();

    // 4. Item.wz: item1.img
    let mut item_prop = Prop::new();
    item_prop.text("desc", "red potion");
    let item_bytes = build_wz(&[Node::Img("item1.img".into(), item_prop.finish())]);
    std::fs::write(item_dir.join("Item.wz"), item_bytes).unwrap();

    // 5. Unnested intermediate sub-archive: Coat.wz directly inside Character/
    let mut coat_prop = Prop::new();
    coat_prop.int("defense", 25);
    let coat_bytes = build_wz(&[Node::Img("coat1.img".into(), coat_prop.finish())]);
    std::fs::write(char_dir.join("Coat.wz"), coat_bytes).unwrap();

    // Load data_dir directly via Structure::load
    let mut wz = Structure::load(&data_dir).expect("directory loading should succeed");

    assert_eq!(
        wz.image_count, 5,
        "all 5 images across 5 archives must be registered"
    );
    assert_eq!(wz.files.len(), 5, "all 5 container files must be opened");

    // Verify directory hierarchy
    let root = wz.root;
    let char_node = wz
        .tree
        .child_ignore_case(root, "Character")
        .expect("Character dir must exist");
    for file in &wz.files {
        let stem = file.path.file_stem().unwrap().to_str().unwrap();
        let expected_root = match stem {
            "Base" => root,
            "Character" => char_node,
            "Cap" => wz
                .tree
                .find_path(root, "Character/Cap")
                .expect("Cap archive owner must exist"),
            "Item" => wz.tree.child_ignore_case(root, "Item").unwrap(),
            "Coat" => wz
                .tree
                .find_path(root, "Character/Coat")
                .expect("Coat archive owner must exist"),
            other => panic!("unexpected archive {other}"),
        };
        assert_eq!(
            file.root,
            expected_root,
            "file root for {}",
            file.path.display()
        );
    }
    let item_node = wz
        .tree
        .child_ignore_case(root, "Item")
        .expect("Item dir must exist");
    let smap_node = wz
        .tree
        .child_ignore_case(root, "smap.img")
        .expect("smap.img must be under root");
    assert!(wz.tree.get(smap_node).image.is_some());

    let char_img = wz
        .tree
        .child_ignore_case(char_node, "char.img")
        .expect("char.img must be under Character");
    assert!(wz.tree.get(char_img).image.is_some());

    let cap_node = wz
        .tree
        .child_ignore_case(char_node, "Cap")
        .expect("Cap dir must be under Character");
    let cap_img = wz
        .tree
        .child_ignore_case(cap_node, "cap1.img")
        .expect("cap1.img must be under Cap");
    assert!(wz.tree.get(cap_img).image.is_some());

    let coat_node = wz
        .tree
        .child_ignore_case(char_node, "Coat")
        .expect("Coat dir must be under Character for unnested Coat.wz");
    let coat_img = wz
        .tree
        .child_ignore_case(coat_node, "coat1.img")
        .expect("coat1.img must be under Coat");
    assert!(wz.tree.get(coat_img).image.is_some());

    let item_img = wz
        .tree
        .child_ignore_case(item_node, "item1.img")
        .expect("item1.img must be under Item");
    assert!(wz.tree.get(item_img).image.is_some());

    // Verify payload extraction from sub-archives
    let cap_img_id = wz.tree.get(cap_img).image.unwrap();
    wz.extract_image(cap_img_id)
        .expect("extracting cap1.img should succeed");
    let def_node = wz
        .tree
        .child(cap_img, "defense")
        .expect("defense property must be extracted");
    assert_eq!(wz.tree.get(def_node).value, Some(wz_core::Value::Int(15)));
}

#[test]
fn default_maple_path_platform_and_override() {
    let p = wz_core::container::default_maple_path();
    #[cfg(target_os = "macos")]
    {
        let expected_suffix =
            "Library/Application Support/MapleStory/Bottles/maplestory/drive_c/Nexon/Maple/Data";
        assert!(p.is_some());
        assert!(p.unwrap().to_str().unwrap().ends_with(expected_suffix));
    }
    #[cfg(target_os = "windows")]
    {
        assert!(p.is_some());
        assert_eq!(p.unwrap(), std::path::PathBuf::from(r"C:\Nexon\Maple\Data"));
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    assert_eq!(
        p,
        std::env::var("HOME")
            .ok()
            .map(|home| std::path::PathBuf::from(home).join(".wine/drive_c/Nexon/Maple/Data"))
            .filter(|path| path.exists())
    );

    // Verify MAPLE_DATA_PATH override
    std::env::set_var("MAPLE_DATA_PATH", "/custom/maple/data");
    let custom_p = wz_core::container::default_maple_path();
    assert_eq!(
        custom_p,
        Some(std::path::PathBuf::from("/custom/maple/data"))
    );
    std::env::remove_var("MAPLE_DATA_PATH");
}

/// Write the sample archive to a fixed path so the CLI can be smoke tested.
///
/// Ignored by default; run with `--ignored` when changing the reader or dumper.
#[test]
#[ignore = "writes a fixture on demand"]
fn write_sample_archive_to_disk() {
    let dir = tmp_dir("fixture");
    write_fixture(&dir, "Sample.wz");
    println!("wrote {}", dir.join("Sample.wz").display());
}
