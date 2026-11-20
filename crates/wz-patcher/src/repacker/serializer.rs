//! WZ property tree binary serializer.

use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::io::Write;
use wz_core::crypto::{self, KeyType, Keystream};
use wz_core::node::{NodeData, NodeId, Value};
use wz_core::Structure;

use crate::error::Result;

/// Emit a WZ variable-length integer.
pub fn write_vint(v: i32, out: &mut Vec<u8>) {
    if (-127..=127).contains(&v) {
        out.push(v as i8 as u8);
    } else {
        out.push(0x80);
        out.extend_from_slice(&v.to_le_bytes());
    }
}

/// Emit a WZ encoded string with region encryption key (ASCII single-byte or UTF-16 double-byte).
pub fn write_wz_string_with_key(text: &str, key: KeyType, out: &mut Vec<u8>) {
    if text.is_empty() {
        out.push(0x00);
        return;
    }
    if text.is_ascii() {
        let mut masked = crypto::encode_ascii_string(text);
        if key != KeyType::Bms && key != KeyType::Unknown {
            Keystream::new(key).apply(&mut masked, 0);
        }
        if masked.len() <= 127 {
            out.push((masked.len() as i8).wrapping_neg() as u8);
        } else {
            out.push(0x80); // -128 escape
            out.extend_from_slice(&(masked.len() as i32).to_le_bytes());
        }
        out.extend_from_slice(&masked);
    } else {
        let char_count = text.encode_utf16().count();
        let mut masked = crypto::encode_utf16_string(text);
        if key != KeyType::Bms && key != KeyType::Unknown {
            Keystream::new(key).apply(&mut masked, 0);
        }
        if char_count < 127 {
            out.push(char_count as u8);
        } else {
            out.push(127);
            out.extend_from_slice(&(char_count as i32).to_le_bytes());
        }
        out.extend_from_slice(&masked);
    }
}

/// Emit a standard WZ encoded string (defaulting to BMS / no AES encryption).
pub fn write_wz_string(text: &str, out: &mut Vec<u8>) {
    write_wz_string_with_key(text, KeyType::Bms, out);
}

/// Emit WZ masked ASCII string (used for PKG1 directory headers and unencrypted tags).
pub fn write_masked_ascii(text: &str, out: &mut Vec<u8>) {
    if text.len() <= 127 {
        out.push((text.len() as i8).wrapping_neg() as u8);
    } else {
        out.push(0x80); // -128 escape
        out.extend_from_slice(&(text.len() as i32).to_le_bytes());
    }
    for (i, b) in text.bytes().enumerate() {
        out.push(b ^ (0xAAu8).wrapping_add(i as u8));
    }
}

/// A `0x73`-tagged object type name with encryption key (e.g. `Property`, `Canvas`, `Shape2D#Vector2D`).
pub fn write_type_tag_with_key(name: &str, key: KeyType, out: &mut Vec<u8>) {
    out.push(0x73);
    write_wz_string_with_key(name, key, out);
}

/// A `0x73`-tagged object type name (default BMS).
pub fn write_type_tag(name: &str, out: &mut Vec<u8>) {
    write_type_tag_with_key(name, KeyType::Bms, out);
}

/// A `0x00`-flagged property key/name with encryption key.
pub fn write_prop_key_with_key(name: &str, key: KeyType, out: &mut Vec<u8>) {
    out.push(0x00);
    write_wz_string_with_key(name, key, out);
}

/// A `0x00`-flagged property key/name (default BMS).
pub fn write_prop_key(name: &str, out: &mut Vec<u8>) {
    write_prop_key_with_key(name, KeyType::Bms, out);
}

/// The WZ image checksum: the sum of every byte modulo 2^32.
pub fn compute_image_checksum(bytes: &[u8]) -> i32 {
    bytes.iter().map(|&b| b as i64).sum::<i64>() as i32
}

/// Serializes an in-memory WZ image or sub-property tree into standard WZ binary payload.
pub struct PropertySerializer<'a> {
    structure: &'a Structure,
    key: KeyType,
}

impl<'a> PropertySerializer<'a> {
    /// Create a new serializer with default (BMS) encryption.
    pub fn new(structure: &'a Structure) -> Self {
        Self {
            structure,
            key: KeyType::Bms,
        }
    }

    /// Create a new serializer with a specific regional encryption key (KMS, GMS, MSEA, BMS).
    pub fn with_key(structure: &'a Structure, key: KeyType) -> Self {
        Self { structure, key }
    }

    /// The encryption key configured for this serializer.
    pub fn key(&self) -> KeyType {
        self.key
    }

    /// Serialize an image root node (which typically contains a `Property` object) into binary payload.
    pub fn serialize_image_node(&self, node_id: NodeId) -> Result<Vec<u8>> {
        let node = self.structure.tree.get(node_id);

        let mut out = Vec::new();
        self.serialize_property_body(node, &mut out)?;
        Ok(out)
    }

    /// Serialize a Property object body: tag "Property" + [0, 0] + vint(child_count) + key/values
    pub fn serialize_property_body(&self, node: &NodeData, out: &mut Vec<u8>) -> Result<()> {
        write_type_tag_with_key("Property", self.key, out);
        out.extend_from_slice(&[0x00, 0x00]); // two reserved bytes

        let count_pos = out.len();
        // Reserve 5 bytes for count using fixed wide vint (0x80 + 4 bytes)
        out.push(0x80);
        out.extend_from_slice(&[0, 0, 0, 0]);

        let mut valid_entries = 0usize;

        for &child_id in &node.children {
            let child = self.structure.tree.get(child_id);
            self.serialize_child_entry(child, out)?;
            valid_entries += 1;
        }

        // Patch entry count
        let count_bytes = (valid_entries as i32).to_le_bytes();
        out[count_pos + 1..count_pos + 5].copy_from_slice(&count_bytes);

        Ok(())
    }

    /// Serialize a single child key-value entry.
    fn serialize_child_entry(&self, child: &NodeData, out: &mut Vec<u8>) -> Result<()> {
        write_prop_key_with_key(&child.text, self.key, out);

        if let Some(ref val) = child.value {
            match val {
                Value::Short(v) => {
                    out.push(0x02);
                    out.extend_from_slice(&v.to_le_bytes());
                }
                Value::Int(v) => {
                    out.push(0x03);
                    write_vint(*v, out);
                }
                Value::Long(v) => {
                    out.push(0x14);
                    // Long vint
                    if (-127..=127).contains(v) {
                        out.push(*v as i8 as u8);
                    } else {
                        out.push(0x80);
                        out.extend_from_slice(&v.to_le_bytes());
                    }
                }
                Value::Float(v) => {
                    out.push(0x04);
                    write_vint(v.to_bits() as i32, out);
                }
                Value::Double(v) => {
                    out.push(0x05);
                    out.extend_from_slice(&v.to_le_bytes());
                }
                Value::Bool(v) => {
                    out.push(0x0B);
                    out.extend_from_slice(&[i16::from(*v) as u8, 0]);
                }
                Value::Text(s) => {
                    out.push(0x08);
                    out.push(0x00); // inline string
                    write_wz_string_with_key(s, self.key, out);
                }
                Value::Vector(v) => {
                    self.wrap_extended_object(out, |body| {
                        write_type_tag_with_key("Shape2D#Vector2D", self.key, body);
                        write_vint(v.x, body);
                        write_vint(v.y, body);
                    });
                }
                Value::Convex(points) => {
                    self.wrap_extended_object(out, |body| {
                        write_type_tag_with_key("Shape2D#Convex2D", self.key, body);
                        write_vint(points.len() as i32, body);
                        for p in points {
                            write_type_tag_with_key("Shape2D#Vector2D", self.key, body);
                            write_vint(p.x, body);
                            write_vint(p.y, body);
                        }
                    });
                }
                Value::Uol(target) => {
                    self.wrap_extended_object(out, |body| {
                        write_type_tag_with_key("UOL", self.key, body);
                        body.push(0x00); // reserved
                        body.push(0x00); // inline string
                        write_wz_string_with_key(target, self.key, body);
                    });
                }
                Value::Canvas(png_info) => {
                    self.wrap_extended_object(out, |body| {
                        write_type_tag_with_key("Canvas", self.key, body);
                        body.push(0x00); // reserved

                        if !child.children.is_empty() {
                            body.push(0x01); // has sub-property
                            body.extend_from_slice(&[0x00, 0x00]); // 2 reserved bytes
                            let count_pos = body.len();
                            body.push(0x80);
                            body.extend_from_slice(&[0, 0, 0, 0]);
                            let mut valid = 0usize;
                            for &sub_id in &child.children {
                                let sub = self.structure.tree.get(sub_id);
                                let _ = self.serialize_child_entry(sub, body);
                                valid += 1;
                            }
                            let count_bytes = (valid as i32).to_le_bytes();
                            body[count_pos + 1..count_pos + 5].copy_from_slice(&count_bytes);
                        } else {
                            body.push(0x00); // no sub-property
                        }

                        write_vint(png_info.width, body);
                        write_vint(png_info.height, body);
                        write_vint(png_info.format as i32, body);
                        body.push(png_info.scale as u8); // scale
                        write_vint(png_info.pages as i32, body); // pages
                        write_vint(png_info.unknown1, body); // unknown1
                        body.extend_from_slice(&[0, 0]); // reserved

                        // Prepare compressed zlib data
                        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
                        let _ = encoder.write_all(&[0u8; 16]);
                        let zlib_data = encoder.finish().unwrap_or_default();

                        let mut payload = vec![0x00u8]; // format byte
                        if self.key == KeyType::Bms || self.key == KeyType::Unknown {
                            payload.extend_from_slice(&zlib_data);
                        } else {
                            // Apply chunked encryption
                            let mut encrypted = zlib_data.clone();
                            Keystream::new(self.key).apply(&mut encrypted, 0);
                            let chunk_len = encrypted.len() as i32;
                            payload.extend_from_slice(&chunk_len.to_le_bytes());
                            payload.extend_from_slice(&encrypted);
                        }

                        body.extend_from_slice(&(payload.len() as u32).to_le_bytes());
                        body.extend_from_slice(&payload);
                    });
                }
                Value::Raw(blob) => {
                    self.wrap_extended_object(out, |body| {
                        write_type_tag_with_key("RawData", self.key, body);
                        body.push(0x00); // version 0
                        write_vint(blob.data_len as i32, body);
                        body.extend_from_slice(&vec![0u8; blob.data_len as usize]);
                    });
                }
                Value::Sound(sound_info) => {
                    self.wrap_extended_object(out, |body| {
                        write_type_tag_with_key("Sound_DX8", self.key, body);
                        body.push(0x01); // version 1
                        body.push(0x00); // no sub-prop
                        write_vint(sound_info.data_len as i32, body);
                        write_vint(sound_info.ms as i32, body);
                        body.push(0x00); // no format block
                        body.extend_from_slice(&vec![0u8; sound_info.data_len as usize]);
                    });
                }
                Value::Video(blob) => {
                    self.wrap_extended_object(out, |body| {
                        write_type_tag_with_key("Canvas#Video", self.key, body);
                        write_vint(blob.data_len as i32, body);
                        body.extend_from_slice(&vec![0u8; blob.data_len as usize]);
                    });
                }
            }
        } else if !child.children.is_empty() {
            // Nested sub-property object
            self.wrap_extended_object(out, |body| {
                let _ = self.serialize_property_body(child, body);
            });
        }

        Ok(())
    }

    /// Wrap object in an `Extended` entry (`0x09`) with 4-byte patched length.
    fn wrap_extended_object<F: FnOnce(&mut Vec<u8>)>(&self, out: &mut Vec<u8>, f: F) {
        out.push(0x09);
        let start = out.len();
        out.extend_from_slice(&[0, 0, 0, 0]); // length placeholder
        f(out);
        let len = (out.len() - start - 4) as i32;
        out[start..start + 4].copy_from_slice(&len.to_le_bytes());
    }
}
