//! 원본 `UnitySerializedFile`: SerializedFile v22 의 헤더와 메타데이터 표.

use crate::error::{unity_err, Result};
use crate::reader::ByteReader;

pub const SUPPORTED_VERSION: u32 = 22;
pub const HEADER_SIZE: usize = 48;
const MAX_METADATA_SIZE: u32 = 256 * 1024 * 1024;
const MAX_TABLE_ENTRIES: i32 = 1_000_000;
const MONO_BEHAVIOUR: i32 = 114;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SerializedType {
    pub class_id: i32,
    pub is_stripped: bool,
    pub script_type_index: i16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectInfo {
    pub path_id: i64,
    /// `data_offset` 기준.
    pub byte_start: u64,
    pub byte_size: u32,
    pub type_index: usize,
    pub class_id: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptType {
    pub local_serialized_file_index: i32,
    pub local_identifier_in_file: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct External {
    pub guid: [u8; 16],
    pub kind: i32,
    pub path_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerializedFile {
    pub unity_version: String,
    pub target_platform: i32,
    pub is_little_endian: bool,
    pub data_offset: u64,
    pub types: Vec<SerializedType>,
    pub objects: Vec<ObjectInfo>,
    pub script_types: Vec<ScriptType>,
    pub externals: Vec<External>,
}

impl SerializedFile {
    /// 헤더 48바이트만 보고 메타데이터까지의 길이(헤더 포함)를 돌려준다.
    pub fn metadata_length(head: &[u8]) -> Result<usize> {
        if head.len() < HEADER_SIZE {
            return Err(unity_err!(
                "SerializedFile 헤더가 짧다: {} 바이트({HEADER_SIZE} 필요)",
                head.len()
            ));
        }
        let mut r = ByteReader::new(head, false);
        r.skip(8)?;
        let version = r.u32()?;
        if version != SUPPORTED_VERSION {
            return Err(unity_err!("지원하지 않는 SerializedFile(버전 = {version})"));
        }
        r.skip(8)?; // 옛 dataOffset, 엔디언, 예약
        let metadata_size = r.u32()?;
        if metadata_size > MAX_METADATA_SIZE {
            return Err(unity_err!(
                "metadataSize 가 한도를 넘는다: {metadata_size} > {MAX_METADATA_SIZE}"
            ));
        }
        Ok(HEADER_SIZE + metadata_size as usize)
    }

    /// 헤더와 메타데이터(최소 [`Self::metadata_length`] 바이트)를 읽는다.
    pub fn parse(head: &[u8]) -> Result<Self> {
        if head.len() < HEADER_SIZE {
            return Err(unity_err!(
                "SerializedFile 헤더가 짧다: {} 바이트({HEADER_SIZE} 필요)",
                head.len()
            ));
        }
        let mut h = ByteReader::new(&head[..HEADER_SIZE], false);
        h.u32()?; // 옛 metadataSize
        h.u32()?; // 옛 fileSize
        let version = h.u32()?;
        if version != SUPPORTED_VERSION {
            return Err(unity_err!("지원하지 않는 SerializedFile(버전 = {version})"));
        }
        h.u32()?; // 옛 dataOffset
        let endianness = h.u8()?;
        if endianness > 1 {
            return Err(unity_err!("엔디언 값이 이상하다: {endianness}"));
        }
        h.skip(3)?;
        let metadata_size = h.u32()?;
        if metadata_size > MAX_METADATA_SIZE || metadata_size as usize > head.len() - HEADER_SIZE {
            return Err(unity_err!(
                "metadataSize 가 이상하다: {metadata_size}({} 바이트 있음)",
                head.len() - HEADER_SIZE
            ));
        }
        let file_size = h.i64()?;
        if file_size < 0 {
            return Err(unity_err!("fileSize 가 음수다: {file_size}"));
        }
        let data_offset = h.i64()?;
        if data_offset < 0 {
            return Err(unity_err!("dataOffset 이 음수다: {data_offset}"));
        }
        if file_size != 0 && data_offset > file_size {
            return Err(unity_err!(
                "dataOffset {data_offset} 이 fileSize {file_size} 를 넘는다"
            ));
        }
        let (file_size, data_offset) = (file_size as u64, data_offset as u64);
        let little = endianness == 0;
        let mut r = ByteReader::new(
            &head[HEADER_SIZE..HEADER_SIZE + metadata_size as usize],
            little,
        );
        let unity_version = r.cstring()?;
        let target_platform = r.i32()?;
        let enable_type_tree = r.bool()?;

        let mut types = Vec::new();
        for _ in 0..table_count(&mut r, "types", 23)? {
            let class_id = r.i32()?;
            let is_stripped = r.bool()?;
            let script_type_index = r.i16()?;
            if class_id == MONO_BEHAVIOUR {
                r.skip(16)?; // scriptID 해시
            }
            r.skip(16)?; // oldTypeHash
            if enable_type_tree {
                // 옛 클라이언트(초기 Classic 베타)는 타입 트리를 다 담는다. 쓰지 않으니 건너뛴다.
                skip_type_tree(&mut r, version)?;
            }
            types.push(SerializedType {
                class_id,
                is_stripped,
                script_type_index,
            });
        }

        let mut objects = Vec::new();
        for _ in 0..table_count(&mut r, "objects", 24)? {
            r.align4()?;
            let path_id = r.i64()?;
            let byte_start = r.i64()?;
            if byte_start < 0 {
                return Err(unity_err!(
                    "오브젝트 {path_id} 의 byteStart 가 음수다: {byte_start}"
                ));
            }
            let byte_size = r.u32()?;
            let type_index = r.i32()?;
            let Some(ty) = usize::try_from(type_index).ok().and_then(|i| types.get(i)) else {
                return Err(unity_err!(
                    "오브젝트 형식 번호가 범위를 벗어났다: {type_index}"
                ));
            };
            if file_size != 0 {
                let end = data_offset
                    .checked_add(byte_start as u64)
                    .and_then(|v| v.checked_add(byte_size as u64));
                if end.is_none_or(|end| end > file_size) {
                    return Err(unity_err!(
                        "오브젝트 {path_id} 끝이 fileSize {file_size} 를 넘는다"
                    ));
                }
            }
            objects.push(ObjectInfo {
                path_id,
                byte_start: byte_start as u64,
                byte_size,
                type_index: type_index as usize,
                class_id: ty.class_id,
            });
        }

        let mut script_types = Vec::new();
        for _ in 0..table_count(&mut r, "scriptTypes", 12)? {
            let local_serialized_file_index = r.i32()?;
            r.align4()?;
            let local_identifier_in_file = r.i64()?;
            script_types.push(ScriptType {
                local_serialized_file_index,
                local_identifier_in_file,
            });
        }

        let mut externals = Vec::new();
        for _ in 0..table_count(&mut r, "externals", 22)? {
            r.cstring()?; // tempEmpty
            let mut guid = [0u8; 16];
            guid.copy_from_slice(r.take(16)?);
            let kind = r.i32()?;
            let path_name = r.cstring()?;
            externals.push(External {
                guid,
                kind,
                path_name,
            });
        }
        // 뒤에 userInformation 이 더 있을 수 있으나 쓰지 않는다(원본과 같다).
        Ok(Self {
            unity_version,
            target_platform,
            is_little_endian: little,
            data_offset,
            types,
            objects,
            script_types,
            externals,
        })
    }

    pub fn objects_by_class(&self, class_id: i32) -> impl Iterator<Item = &ObjectInfo> {
        self.objects.iter().filter(move |o| o.class_id == class_id)
    }
}

fn table_count(r: &mut ByteReader<'_>, label: &str, min_entry: usize) -> Result<usize> {
    let count = r.i32()?;
    if !(0..=MAX_TABLE_ENTRIES).contains(&count) {
        return Err(unity_err!("{label} 개수가 이상하다: {count}"));
    }
    if min_entry != 0 && count as usize > r.remaining() / min_entry {
        return Err(unity_err!(
            "{label} 개수가 메타데이터 남은 공간을 넘는다: {count}(남은 {} 바이트)",
            r.remaining()
        ));
    }
    Ok(count as usize)
}

fn skip_type_tree(r: &mut ByteReader<'_>, version: u32) -> Result<()> {
    const NODE_SIZE: u64 = 32;
    const MAX_NODES: i32 = 200_000;
    let node_count = r.i32()?;
    if !(0..=MAX_NODES).contains(&node_count) {
        return Err(unity_err!("타입 트리 노드 개수가 이상하다: {node_count}"));
    }
    let string_size = r.i32()?;
    if string_size < 0 {
        return Err(unity_err!(
            "타입 트리 문자열 크기가 이상하다: {string_size}"
        ));
    }
    let blob = node_count as u64 * NODE_SIZE + string_size as u64;
    if blob > r.remaining() as u64 {
        return Err(unity_err!(
            "타입 트리가 메타데이터 남은 공간을 넘는다: {blob} > {}",
            r.remaining()
        ));
    }
    r.skip(blob as usize)?;
    if version >= 21 {
        // m_TypeDependencies: i32 형식 번호 배열(AssetStudio `ReadInt32Array`). 원본은 항목마다
        // 12바이트를 건너뛰어 의존이 있는 파일을 잘못 읽는다. 바른 크기로 읽는다(리뷰 #153).
        let deps = r.i32()?;
        if !(0..=MAX_TABLE_ENTRIES).contains(&deps) {
            return Err(unity_err!("타입 트리 의존 개수가 이상하다: {deps}"));
        }
        let bytes = deps as u64 * 4;
        if bytes > r.remaining() as u64 {
            return Err(unity_err!("타입 트리 의존이 메타데이터 남은 공간을 넘는다"));
        }
        r.skip(bytes as usize)?;
    }
    Ok(())
}

#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod testing {
    //! 시험용 SerializedFile v22 만들기(리틀 엔디언).

    pub struct ObjSpec {
        pub path_id: i64,
        pub class_id: i32,
        pub data: Vec<u8>,
    }

    /// `type_tree` 면 형식마다 빈 타입 트리를 넣는다.
    pub fn build(objects: &[ObjSpec], type_tree: bool, externals: &[&str]) -> Vec<u8> {
        let mut class_ids: Vec<i32> = Vec::new();
        for o in objects {
            if !class_ids.contains(&o.class_id) {
                class_ids.push(o.class_id);
            }
        }
        let mut m = b"2022.3.0f1\0".to_vec();
        m.extend_from_slice(&19i32.to_le_bytes());
        m.push(type_tree as u8);
        m.extend_from_slice(&(class_ids.len() as i32).to_le_bytes());
        for &id in &class_ids {
            m.extend_from_slice(&id.to_le_bytes());
            m.push(0);
            m.extend_from_slice(&(-1i16).to_le_bytes());
            if id == 114 {
                m.extend_from_slice(&[0; 16]);
            }
            m.extend_from_slice(&[0; 16]);
            if type_tree {
                m.extend_from_slice(&1i32.to_le_bytes()); // 노드 1개
                m.extend_from_slice(&4i32.to_le_bytes()); // 문자열 4바이트
                m.extend_from_slice(&[0; 36]);
                // 의존 형식 번호 2개
                m.extend_from_slice(&2i32.to_le_bytes());
                m.extend_from_slice(&0i32.to_le_bytes());
                m.extend_from_slice(&1i32.to_le_bytes());
            }
        }
        m.extend_from_slice(&(objects.len() as i32).to_le_bytes());
        let mut data = Vec::new();
        let mut placed = Vec::new();
        for o in objects {
            placed.push(data.len());
            data.extend_from_slice(&o.data);
            while !data.len().is_multiple_of(8) {
                data.push(0);
            }
        }
        for (o, start) in objects.iter().zip(&placed) {
            while !(super::HEADER_SIZE + m.len()).is_multiple_of(4) {
                m.push(0);
            }
            m.extend_from_slice(&o.path_id.to_le_bytes());
            m.extend_from_slice(&(*start as i64).to_le_bytes());
            m.extend_from_slice(&(o.data.len() as u32).to_le_bytes());
            let ti = class_ids
                .iter()
                .position(|&c| c == o.class_id)
                .unwrap_or_default();
            m.extend_from_slice(&(ti as i32).to_le_bytes());
        }
        m.extend_from_slice(&0i32.to_le_bytes()); // scriptTypes
        m.extend_from_slice(&(externals.len() as i32).to_le_bytes());
        for e in externals {
            m.push(0);
            m.extend_from_slice(&[0xAB; 16]);
            m.extend_from_slice(&0i32.to_le_bytes());
            m.extend_from_slice(e.as_bytes());
            m.push(0);
        }
        let data_offset = (super::HEADER_SIZE + m.len()).div_ceil(16) * 16;
        let file_size = data_offset + data.len();
        let mut out = Vec::new();
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&22u32.to_be_bytes());
        out.extend_from_slice(&0u32.to_be_bytes());
        out.push(0); // 리틀 엔디언
        out.extend_from_slice(&[0; 3]);
        out.extend_from_slice(&(m.len() as u32).to_be_bytes());
        out.extend_from_slice(&(file_size as i64).to_be_bytes());
        out.extend_from_slice(&(data_offset as i64).to_be_bytes());
        out.extend_from_slice(&0i64.to_be_bytes());
        out.extend_from_slice(&m);
        out.resize(data_offset, 0);
        out.extend_from_slice(&data);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{build, ObjSpec};
    use super::*;

    fn sample(type_tree: bool) -> Vec<u8> {
        build(
            &[
                ObjSpec {
                    path_id: 1,
                    class_id: 28,
                    data: vec![1; 10],
                },
                ObjSpec {
                    path_id: -5,
                    class_id: 213,
                    data: vec![2; 3],
                },
                ObjSpec {
                    path_id: 9,
                    class_id: 28,
                    data: vec![3; 5],
                },
                ObjSpec {
                    path_id: 10,
                    class_id: 114,
                    data: vec![4; 2],
                },
            ],
            type_tree,
            &["archive:/CAB-other/CAB-other"],
        )
    }

    #[test]
    fn parses_tables_with_and_without_type_trees() {
        for tree in [false, true] {
            let bytes = sample(tree);
            let meta_len = SerializedFile::metadata_length(&bytes[..HEADER_SIZE]).unwrap();
            let file = SerializedFile::parse(&bytes[..meta_len]).unwrap();
            assert_eq!(file.unity_version, "2022.3.0f1");
            assert!(file.is_little_endian);
            assert_eq!(file.types.len(), 3);
            assert_eq!(file.objects.len(), 4);
            assert_eq!(file.objects_by_class(28).count(), 2);
            let o = file.objects[2];
            assert_eq!((o.path_id, o.class_id, o.byte_size), (9, 28, 5));
            let start = (file.data_offset + o.byte_start) as usize;
            assert_eq!(bytes[start..start + 5], [3; 5]);
            assert_eq!(file.objects[1].path_id, -5);
            assert_eq!(file.externals[0].path_name, "archive:/CAB-other/CAB-other");
            assert_eq!(file.externals[0].guid, [0xAB; 16]);
        }
    }

    #[test]
    fn rejects_other_versions_and_bad_tables() {
        let mut bytes = sample(false);
        bytes[11] = 21;
        assert!(SerializedFile::metadata_length(&bytes)
            .unwrap_err()
            .message()
            .contains("버전"));
        assert!(SerializedFile::parse(&bytes).is_err());
        assert!(SerializedFile::parse(&bytes[..20]).is_err());
        // 메타데이터가 잘림
        let good = sample(false);
        let meta_len = SerializedFile::metadata_length(&good).unwrap();
        assert!(SerializedFile::parse(&good[..meta_len - 4]).is_err());
        // 오브젝트가 fileSize 를 넘음: fileSize 를 줄인다.
        let mut short = good.clone();
        let file_size_at = 24;
        let fs = i64::from_be_bytes(short[file_size_at..file_size_at + 8].try_into().unwrap());
        short[file_size_at..file_size_at + 8].copy_from_slice(&(fs - 10).to_be_bytes());
        assert!(SerializedFile::parse(&short)
            .unwrap_err()
            .message()
            .contains("fileSize"));
    }
}
