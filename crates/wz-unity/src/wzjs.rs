//! 원본 `Wzjs/WzjsParser`·`WzjsValue`·`WzjsTypeMap`: Classic World 가 WZ 트리를 담는 WZJS 형식.
//!
//! 배치(리틀 엔디언): 머리 u32 36개(0..144) | `"WZJS"`(144) | 버전 u32(148, 4·5·6) |
//! 노드 기록 32바이트 × nodeCount(152 부터). 머리: [0] nodeCount, [1] 8,
//! [2+2s]·[3+2s] 칸 s 의 개수·위치(144 기준), [26..29)·[29..32)·[32..35) 문자열 풀 A·B·C 의
//! (개수, 본문 위치, 위치표 위치), [35] 전체 길이 − 144.
//! 칸: 0 자식 순서표(u32), 1 u8, 3 u16, 4 i32, 5 i64(두 u32), 6 f32, 7 벡터(f32 두 개), 8 f64.
//! 2·9·10·11 은 비어 있어야 한다. 노드 기록: 형식 태그, 이름(A), 값 번호, ?, 자식 수, 부모,
//! 경로(B, 없으면 −1), 자식 순서표 시작.

use crate::error::{Result, UnityError};

pub const TYPE_SUB_TREE: i32 = 2;
pub const TYPE_UOL: i32 = 12;
pub const TYPE_CANVAS: i32 = 18;
pub const TYPE_CANVAS_LINKED: i32 = 19;
pub const MAGIC_OFFSET: usize = 144;
const HEADER_U32S: usize = 36;
const RECORD_SIZE: usize = 32;
const RECORDS_AT: usize = 152;
const MAX_POOL_STRINGS: u32 = 1_000_000;
/// 트리 깊이 한도. 소유 트리는 재귀로 해제되므로 깊은 입력이 스택을 넘기지 않게 막는다.
pub const MAX_DEPTH: usize = 512;
const SLOT_ENTRY_SIZE: [usize; 12] = [4, 1, 0, 2, 4, 8, 4, 8, 8, 0, 0, 0];

pub fn is_canvas_tag(tag: i32) -> bool {
    tag == TYPE_CANVAS || tag == TYPE_CANVAS_LINKED
}

/// 노드 값(원본 `WzjsValue` 중 파서가 만드는 것).
#[derive(Debug, Clone, PartialEq)]
pub enum WzjsValue {
    SubTree,
    /// 그림은 따로(스프라이트시트·이미지 인덱스에서) 찾는다.
    Canvas,
    U8(u8),
    U16(u16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    String(String),
    Uol(String),
    Vector(f32, f32),
}

impl WzjsValue {
    pub fn has_value(&self) -> bool {
        !matches!(self, Self::SubTree | Self::Canvas)
    }
}

/// WZJS 트리의 노드. 자식은 순서표 순서다.
#[derive(Debug, Clone, PartialEq)]
pub struct WzjsNode {
    pub name: String,
    pub type_tag: i32,
    pub value: WzjsValue,
    /// 풀 B 의 경로(있을 때만).
    pub path: Option<String>,
    pub children: Vec<WzjsNode>,
}

impl WzjsNode {
    pub fn is_canvas(&self) -> bool {
        is_canvas_tag(self.type_tag)
    }

    /// 그림이 될 수 있는 노드(캔버스 또는 UOL).
    pub fn is_image_capable(&self) -> bool {
        self.is_canvas() || self.type_tag == TYPE_UOL
    }

    /// 이름이 같은 첫 자식.
    pub fn child(&self, name: &str) -> Option<&WzjsNode> {
        self.children.iter().find(|c| c.name == name)
    }

    /// `/` 로 나눈 경로를 따라간다.
    pub fn find(&self, path: &str) -> Option<&WzjsNode> {
        path.split('/')
            .try_fold(self, |node, part| node.child(part))
    }

    /// 캔버스마다 (트리 안 경로, 노드) 를 깊이 우선으로 부른다(원본 `PopulateCanvases`).
    pub fn for_each_canvas(&self, f: &mut dyn FnMut(&str, &WzjsNode)) {
        fn walk(node: &WzjsNode, path: &str, f: &mut dyn FnMut(&str, &WzjsNode)) {
            if node.is_canvas() {
                f(path, node);
            }
            for child in &node.children {
                let child_path = if path.is_empty() {
                    child.name.clone()
                } else {
                    format!("{path}/{}", child.name)
                };
                walk(child, &child_path, f);
            }
        }
        walk(self, "", f);
    }
}

/// 원본 `WzjsTypeMap`: 에셋 경로의 첫 조각으로 WZ 파일 종류를 고른다.
pub fn wz_type_name(asset_path: &str) -> Option<&'static str> {
    let root = asset_path.split(['/', '\\']).next().unwrap_or_default();
    Some(match root.to_ascii_lowercase().as_str() {
        "character" => "Character",
        "effect" => "Effect",
        "etc" => "Etc",
        "item" => "Item",
        "language" => "Language",
        "map" => "Map",
        "mob" => "Mob",
        "morph" => "Morph",
        "npc" => "Npc",
        "quest" => "Quest",
        "reactor" => "Reactor",
        "skill" => "Skill",
        "sound" => "Sound",
        "string" => "String",
        "tamingmob" => "TamingMob",
        "ui" => "UI",
        _ => return None,
    })
}

fn err(msg: impl Into<String>) -> UnityError {
    UnityError::new(format!("WZJS: {}", msg.into()))
}

fn u32_at(data: &[u8], at: usize) -> Result<u32> {
    data.get(at..at.checked_add(4).ok_or_else(|| err("위치가 넘친다"))?)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| err(format!("데이터가 잘렸다: u32 @ {at}")))
}

/// WZJS 바이트를 트리로 읽는다.
pub fn parse(data: &[u8]) -> Result<WzjsNode> {
    if data.len() < RECORDS_AT {
        return Err(err(format!(
            "데이터가 너무 짧다: {} 바이트(최소 152)",
            data.len()
        )));
    }
    if &data[MAGIC_OFFSET..MAGIC_OFFSET + 4] != b"WZJS" {
        return Err(err("WZJS 형식이 아니다(144 위치)"));
    }
    let version = u32_at(data, 148)?;
    if !(4..=6).contains(&version) {
        return Err(err(format!("지원하지 않는 버전: {version}")));
    }
    let mut header = [0u32; HEADER_U32S];
    for (i, h) in header.iter_mut().enumerate() {
        *h = u32_at(data, i * 4)?;
    }
    if header[1] != 8 {
        return Err(err(format!("머리 [1] 이 8 이 아니다: {}", header[1])));
    }
    let node_count = header[0] as usize;
    if node_count == 0 {
        return Err(err("노드 수가 0 이다"));
    }
    if node_count as u64 * RECORD_SIZE as u64 > (data.len() - RECORDS_AT) as u64 {
        return Err(err(format!(
            "데이터가 잘렸다: 노드 기록 {node_count}개가 {} 바이트 파일에 다 들지 않는다",
            data.len()
        )));
    }
    let mut counts = [0usize; 12];
    let mut offsets = [0u64; 12];
    for slot in 0..12 {
        let count = header[2 + slot * 2] as u64;
        if count > data.len() as u64 {
            return Err(err(format!("칸 {slot} 개수가 이상하다: {count}")));
        }
        counts[slot] = count as usize;
        offsets[slot] = MAGIC_OFFSET as u64 + u64::from(header[3 + slot * 2]);
    }
    for slot in [2, 9, 10, 11] {
        if counts[slot] != 0 {
            return Err(err(format!(
                "칸 {slot} 이 비어 있지 않다: {}",
                counts[slot]
            )));
        }
    }
    if u64::from(header[35]) + MAGIC_OFFSET as u64 != data.len() as u64 {
        return Err(err(format!(
            "전체 길이가 맞지 않는다: [35]={} + 144 != {}",
            header[35],
            data.len()
        )));
    }
    for slot in 0..12 {
        let end = offsets[slot] + (counts[slot] * SLOT_ENTRY_SIZE[slot]) as u64;
        if end > data.len() as u64 {
            return Err(err(format!("데이터가 잘렸다: 칸 {slot}")));
        }
    }
    let pool_a = read_pool(data, header[26], header[27], header[28])?;
    let pool_b = read_pool(data, header[29], header[30], header[31])?;
    let pool_c = read_pool(data, header[32], header[33], header[34])?;
    let table: Vec<usize> = (0..counts[0])
        .map(|i| u32_at(data, offsets[0] as usize + i * 4).map(|v| v as usize))
        .collect::<Result<_>>()?;
    let record = |node: usize, field: usize| -> Result<i32> {
        u32_at(data, RECORDS_AT + node * RECORD_SIZE + field * 4).map(|v| v as i32)
    };

    // 자식 번호는 부모보다 커야 한다(뒤에서부터 트리를 짓기 위한 조건). 먼저 검사한다.
    // 부모가 앞이므로 앞에서부터 깊이도 함께 잰다.
    let mut depth = vec![0usize; node_count];
    for i in 0..node_count {
        let child_count = record(i, 4)?;
        if child_count < 0 {
            return Err(err(format!("노드 {i} 자식 수가 음수다: {child_count}")));
        }
        if child_count == 0 {
            continue;
        }
        let start = record(i, 7)?;
        if start < 0
            || start as usize > table.len().saturating_sub(child_count as usize)
            || child_count as usize > table.len()
        {
            return Err(err(format!(
                "노드 {i} 자식 순서표 [{start}..+{child_count}) 가 범위를 벗어났다(표 {})",
                table.len()
            )));
        }
        for &child in &table[start as usize..start as usize + child_count as usize] {
            if child >= node_count {
                return Err(err(format!("노드 {i} 의 자식 {child} 이 범위를 벗어났다")));
            }
            if child <= i {
                return Err(err(format!(
                    "노드 {i} 의 자식 {child} 이 부모보다 크지 않다"
                )));
            }
            if record(child, 5)? != i as i32 {
                return Err(err(format!(
                    "노드 {i} 가 자식 {child} 을 적었지만 그 부모가 다르다"
                )));
            }
            depth[child] = depth[i] + 1;
            if depth[child] > MAX_DEPTH {
                return Err(err(format!("트리가 너무 깊다(한도 {MAX_DEPTH})")));
            }
        }
    }

    let mut built: Vec<Option<WzjsNode>> = vec![None; node_count];
    for i in (0..node_count).rev() {
        let type_tag = record(i, 0)?;
        let name_index = record(i, 1)?;
        let value_index = record(i, 2)?;
        let child_count = record(i, 4)? as usize;
        let path_index = record(i, 6)?;
        let start = record(i, 7)?;
        let name = usize::try_from(name_index)
            .ok()
            .and_then(|n| pool_a.get(n))
            .ok_or_else(|| {
                err(format!(
                    "노드 {i} 이름 번호 {name_index} 이 범위를 벗어났다"
                ))
            })?
            .clone();
        let path = if path_index >= 0 {
            Some(
                pool_b
                    .get(path_index as usize)
                    .ok_or_else(|| {
                        err(format!(
                            "노드 {i} 경로 번호 {path_index} 이 범위를 벗어났다"
                        ))
                    })?
                    .clone(),
            )
        } else {
            None
        };
        let value = decode_value(data, type_tag, value_index, i, &counts, &offsets, &pool_c)?;
        let mut children = Vec::with_capacity(child_count);
        if child_count > 0 {
            for &child in &table[start as usize..start as usize + child_count] {
                let node = built[child]
                    .take()
                    .ok_or_else(|| err(format!("노드 {child} 을 두 번 가리킨다")))?;
                children.push(node);
            }
        }
        built[i] = Some(WzjsNode {
            name,
            type_tag,
            value,
            path,
            children,
        });
    }
    if record(0, 5)? != -1 {
        return Err(err("노드 0 이 뿌리가 아니다(부모가 −1 이 아니다)"));
    }
    if built.iter().skip(1).any(Option::is_some) {
        return Err(err("노드 0 에 이어지지 않은 노드가 있다"));
    }
    built[0].take().ok_or_else(|| err("뿌리가 없다"))
}

fn decode_value(
    data: &[u8],
    tag: i32,
    index: i32,
    node: usize,
    counts: &[usize; 12],
    offsets: &[u64; 12],
    pool_c: &[String],
) -> Result<WzjsValue> {
    let at = |slot: usize, size: usize| -> Result<usize> {
        let i = usize::try_from(index)
            .ok()
            .filter(|&i| i < counts[slot])
            .ok_or_else(|| {
                err(format!(
                    "칸 {slot} 번호 {index} 이 범위를 벗어났다(개수 {})",
                    counts[slot]
                ))
            })?;
        let pos = offsets[slot] as usize + i * size;
        if pos + size > data.len() {
            return Err(err(format!("데이터가 잘렸다: 칸 {slot}")));
        }
        Ok(pos)
    };
    let pair = |slot: usize| -> Result<u64> {
        let p = at(slot, 8)?;
        Ok(u64::from(u32_at(data, p)?) | (u64::from(u32_at(data, p + 4)?) << 32))
    };
    let pool = |i: i32| -> Result<String> {
        usize::try_from(i)
            .ok()
            .and_then(|i| pool_c.get(i))
            .cloned()
            .ok_or_else(|| err(format!("노드 {node} 풀 C 번호 {i} 이 범위를 벗어났다")))
    };
    Ok(match tag {
        TYPE_SUB_TREE => WzjsValue::SubTree,
        TYPE_CANVAS | TYPE_CANVAS_LINKED => WzjsValue::Canvas,
        3 => WzjsValue::U8(data[at(1, 1)?]),
        5 => {
            let p = at(3, 2)?;
            WzjsValue::U16(u16::from_le_bytes([data[p], data[p + 1]]))
        }
        6 => WzjsValue::Int(u32_at(data, at(4, 4)?)? as i32),
        7 => WzjsValue::Long(pair(5)? as i64),
        8 => WzjsValue::Float(f32::from_bits(u32_at(data, at(6, 4)?)?)),
        9 => WzjsValue::Double(f64::from_bits(pair(8)?)),
        11 => WzjsValue::String(pool(index)?),
        TYPE_UOL => WzjsValue::Uol(pool(index)?),
        14 => {
            let v = pair(7)?;
            WzjsValue::Vector(f32::from_bits(v as u32), f32::from_bits((v >> 32) as u32))
        }
        other => return Err(err(format!("모르는 형식 태그: {other}(노드 {node})"))),
    })
}

fn read_pool(data: &[u8], count: u32, blob: u32, table: u32) -> Result<Vec<String>> {
    if count > MAX_POOL_STRINGS {
        return Err(err(format!("문자열 풀 개수가 너무 크다: {count}")));
    }
    let blob_at = MAGIC_OFFSET as u64 + u64::from(blob);
    let table_at = MAGIC_OFFSET as u64 + u64::from(table);
    let table_end = table_at + (u64::from(count) + 1) * 4;
    if blob_at > data.len() as u64 || table_end > data.len() as u64 {
        return Err(err("문자열 풀이 범위를 벗어났다"));
    }
    let offs: Vec<u64> = (0..=count as usize)
        .map(|i| u32_at(data, table_at as usize + i * 4).map(u64::from))
        .collect::<Result<_>>()?;
    offs.windows(2)
        .map(|w| {
            if w[0] > w[1] {
                return Err(err(format!(
                    "문자열 풀 위치가 거꾸로다: {} > {}",
                    w[0], w[1]
                )));
            }
            let (s, e) = (blob_at + w[0], blob_at + w[1]);
            if e > data.len() as u64 {
                return Err(err("문자열 풀 본문이 범위를 벗어났다"));
            }
            Ok(String::from_utf8_lossy(&data[s as usize..e as usize]).into_owned())
        })
        .collect()
}

#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod testing {
    //! 시험용 WZJS 만들기.

    use super::WzjsValue;

    pub struct Spec {
        pub name: &'static str,
        pub tag: i32,
        pub value: WzjsValue,
        pub path: Option<&'static str>,
        pub children: Vec<Spec>,
    }

    pub fn dir(name: &'static str, children: Vec<Spec>) -> Spec {
        Spec {
            name,
            tag: super::TYPE_SUB_TREE,
            value: WzjsValue::SubTree,
            path: None,
            children,
        }
    }

    pub fn leaf(name: &'static str, value: WzjsValue) -> Spec {
        let tag = match &value {
            WzjsValue::SubTree => 2,
            WzjsValue::Canvas => super::TYPE_CANVAS,
            WzjsValue::U8(_) => 3,
            WzjsValue::U16(_) => 5,
            WzjsValue::Int(_) => 6,
            WzjsValue::Long(_) => 7,
            WzjsValue::Float(_) => 8,
            WzjsValue::Double(_) => 9,
            WzjsValue::String(_) => 11,
            WzjsValue::Uol(_) => super::TYPE_UOL,
            WzjsValue::Vector(..) => 14,
        };
        Spec {
            name,
            tag,
            value,
            path: None,
            children: Vec::new(),
        }
    }

    struct Flat {
        tag: i32,
        name: usize,
        value: i32,
        parent: i32,
        path: i32,
        children: Vec<usize>,
    }

    /// 너비 우선으로 번호를 매겨(자식 번호 > 부모) WZJS 바이트를 만든다.
    pub fn build(root: &Spec) -> Vec<u8> {
        let mut flat: Vec<Flat> = Vec::new();
        let mut pool_a: Vec<String> = Vec::new();
        let mut pool_b: Vec<String> = Vec::new();
        let mut pool_c: Vec<String> = Vec::new();
        let mut slots: [Vec<u8>; 12] = Default::default();
        let mut counts = [0u32; 12];
        let mut queue: std::collections::VecDeque<(&Spec, i32)> = [(root, -1)].into();
        while let Some((spec, parent)) = queue.pop_front() {
            let index = flat.len();
            if parent >= 0 {
                flat[parent as usize].children.push(index);
            }
            pool_a.push(spec.name.to_string());
            let path = spec.path.map_or(-1, |p| {
                pool_b.push(p.to_string());
                pool_b.len() as i32 - 1
            });
            let mut put = |slot: usize, bytes: &[u8]| {
                slots[slot].extend_from_slice(bytes);
                counts[slot] += 1;
                counts[slot] as i32 - 1
            };
            let value = match &spec.value {
                WzjsValue::SubTree | WzjsValue::Canvas => 0,
                WzjsValue::U8(v) => put(1, &[*v]),
                WzjsValue::U16(v) => put(3, &v.to_le_bytes()),
                WzjsValue::Int(v) => put(4, &v.to_le_bytes()),
                WzjsValue::Long(v) => put(5, &v.to_le_bytes()),
                WzjsValue::Float(v) => put(6, &v.to_le_bytes()),
                WzjsValue::Double(v) => put(8, &v.to_le_bytes()),
                WzjsValue::Vector(x, y) => put(7, &[x.to_le_bytes(), y.to_le_bytes()].concat()),
                WzjsValue::String(s) | WzjsValue::Uol(s) => {
                    pool_c.push(s.clone());
                    pool_c.len() as i32 - 1
                }
            };
            flat.push(Flat {
                tag: spec.tag,
                name: pool_a.len() - 1,
                value,
                parent,
                path,
                children: Vec::new(),
            });
            for child in &spec.children {
                queue.push_back((child, index as i32));
            }
        }
        // 자식 순서표
        let mut starts = vec![0i32; flat.len()];
        for (i, f) in flat.iter().enumerate() {
            starts[i] = (slots[0].len() / 4) as i32;
            for &c in &f.children {
                slots[0].extend_from_slice(&(c as u32).to_le_bytes());
                counts[0] += 1;
            }
        }
        let mut body = Vec::new();
        for (i, f) in flat.iter().enumerate() {
            for v in [
                f.tag,
                f.name as i32,
                f.value,
                0,
                f.children.len() as i32,
                f.parent,
                f.path,
                starts[i],
            ] {
                body.extend_from_slice(&v.to_le_bytes());
            }
        }
        let mut header = [0u32; 36];
        header[0] = flat.len() as u32;
        header[1] = 8;
        // 본문은 152 + 기록 뒤에 칸들, 풀들을 차례로 붙인다. 위치는 144 기준.
        let mut tail = Vec::new();
        let base = 152 + body.len();
        for slot in 0..12 {
            header[2 + slot * 2] = counts[slot];
            header[3 + slot * 2] = (base + tail.len() - 144) as u32;
            tail.extend_from_slice(&slots[slot]);
        }
        for (k, pool) in [&pool_a, &pool_b, &pool_c].into_iter().enumerate() {
            let blob_at = base + tail.len();
            let mut offs = vec![0u32];
            for s in pool.iter() {
                tail.extend_from_slice(s.as_bytes());
                offs.push((base + tail.len() - blob_at) as u32);
            }
            let table_at = base + tail.len();
            for o in offs {
                tail.extend_from_slice(&o.to_le_bytes());
            }
            header[26 + k * 3] = pool.len() as u32;
            header[27 + k * 3] = (blob_at - 144) as u32;
            header[28 + k * 3] = (table_at - 144) as u32;
        }
        let total = base + tail.len();
        header[35] = (total - 144) as u32;
        let mut out = Vec::with_capacity(total);
        for h in header {
            out.extend_from_slice(&h.to_le_bytes());
        }
        out.extend_from_slice(b"WZJS");
        out.extend_from_slice(&5u32.to_le_bytes());
        out.extend_from_slice(&body);
        out.extend_from_slice(&tail);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{build, dir, leaf};
    use super::*;

    fn sample() -> Vec<u8> {
        let mut root = dir(
            "00020116.img",
            vec![
                dir(
                    "angry",
                    vec![dir(
                        "0",
                        vec![
                            leaf("face", WzjsValue::Canvas),
                            leaf("delay", WzjsValue::Int(-90)),
                            leaf("origin", WzjsValue::Vector(3.0, -2.5)),
                        ],
                    )],
                ),
                dir(
                    "info",
                    vec![
                        leaf("islot", WzjsValue::String("Fc".into())),
                        leaf("cash", WzjsValue::U8(1)),
                        leaf("reqLevel", WzjsValue::U16(30)),
                        leaf("price", WzjsValue::Long(1 << 40)),
                        leaf("rate", WzjsValue::Float(0.5)),
                        leaf("prob", WzjsValue::Double(0.125)),
                    ],
                ),
                leaf("blink", WzjsValue::Uol("angry".into())),
            ],
        );
        root.children[0].children[0].children[0].path =
            Some("Character/Face/00020116.img/angry/0/face");
        build(&root)
    }

    #[test]
    fn builds_the_tree_with_every_value_kind() {
        let root = parse(&sample()).unwrap();
        assert_eq!(root.name, "00020116.img");
        assert_eq!(
            root.children
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>(),
            ["angry", "info", "blink"]
        );
        let face = root.find("angry/0/face").unwrap();
        assert!(face.is_canvas() && face.is_image_capable());
        assert_eq!(
            face.path.as_deref(),
            Some("Character/Face/00020116.img/angry/0/face")
        );
        assert_eq!(
            root.find("angry/0/delay").unwrap().value,
            WzjsValue::Int(-90)
        );
        assert_eq!(
            root.find("angry/0/origin").unwrap().value,
            WzjsValue::Vector(3.0, -2.5)
        );
        let info = root.child("info").unwrap();
        assert_eq!(
            info.child("islot").unwrap().value,
            WzjsValue::String("Fc".into())
        );
        assert_eq!(info.child("cash").unwrap().value, WzjsValue::U8(1));
        assert_eq!(info.child("reqLevel").unwrap().value, WzjsValue::U16(30));
        assert_eq!(info.child("price").unwrap().value, WzjsValue::Long(1 << 40));
        assert_eq!(info.child("rate").unwrap().value, WzjsValue::Float(0.5));
        assert_eq!(info.child("prob").unwrap().value, WzjsValue::Double(0.125));
        let blink = root.child("blink").unwrap();
        assert!(blink.is_image_capable() && !blink.is_canvas());
        assert_eq!(blink.value, WzjsValue::Uol("angry".into()));
        assert!(root.find("angry/9").is_none());
        let mut canvases = Vec::new();
        root.for_each_canvas(&mut |p, _| canvases.push(p.to_string()));
        assert_eq!(canvases, ["angry/0/face"]);
    }

    #[test]
    fn rejects_broken_headers_and_records() {
        let good = sample();
        assert!(parse(&good[..100]).is_err());
        let mut bad = good.clone();
        bad[144] = b'X';
        assert!(parse(&bad).unwrap_err().message().contains("WZJS 형식"));
        let mut bad = good.clone();
        bad[148] = 7;
        assert!(parse(&bad).unwrap_err().message().contains("버전"));
        let mut bad = good.clone();
        bad.push(0);
        assert!(parse(&bad).unwrap_err().message().contains("전체 길이"));
        // 칸 2 에 값이 있으면 안 된다.
        let mut bad = good.clone();
        bad[2 * 2 * 4 + 8..2 * 2 * 4 + 12].copy_from_slice(&1u32.to_le_bytes());
        assert!(parse(&bad).is_err());
        // 뿌리의 부모가 −1 이 아니면 안 된다.
        let mut bad = good.clone();
        bad[152 + 5 * 4..152 + 6 * 4].copy_from_slice(&0i32.to_le_bytes());
        assert!(parse(&bad).is_err());
        // 모르는 형식 태그
        let mut bad = good;
        let last = 152 + (u32::from_le_bytes([bad[0], bad[1], bad[2], bad[3]]) as usize - 1) * 32;
        bad[last..last + 4].copy_from_slice(&99i32.to_le_bytes());
        assert!(parse(&bad).unwrap_err().message().contains("형식 태그"));
    }

    #[test]
    fn rejects_trees_deeper_than_the_limit() {
        // 리뷰 #155: 깊은 사슬은 해제 때 스택을 넘긴다. 만들기 전에 거부한다.
        fn chain(depth: usize) -> Vec<u8> {
            let mut node = leaf("v", WzjsValue::Int(1));
            for _ in 0..depth {
                node = dir("d", vec![node]);
            }
            build(&node)
        }
        assert!(parse(&chain(MAX_DEPTH)).is_ok());
        let err = parse(&chain(MAX_DEPTH + 1)).unwrap_err();
        assert!(err.message().contains("깊다"), "{err}");
    }

    #[test]
    fn type_names_follow_the_first_path_part() {
        assert_eq!(wz_type_name("Character/Face/x.img"), Some("Character"));
        assert_eq!(wz_type_name("tamingmob\\a"), Some("TamingMob"));
        assert_eq!(wz_type_name("UI"), Some("UI"));
        assert_eq!(wz_type_name("Other/x"), None);
        assert_eq!(wz_type_name(""), None);
    }
}
