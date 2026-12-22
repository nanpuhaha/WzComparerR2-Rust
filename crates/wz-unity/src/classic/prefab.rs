//! 원본 `Classic/UnityPrefab`·`UnityPrefabNodeInfo`: 프리팹의 GameObject 계층을 노드 트리로.
//!
//! 프리팹 이미지(`_Prefab/<경로>.prefab`)를 펼치면 뿌리 GameObject 하나가 나오고, 그 아래
//! `_Components`(번호 순 컴포넌트)·`_Children`(자식 GameObject)이 이어진다. 컴포넌트·GameObject 마다
//! 원본 `UnityPrefabNodeInfo` 와 같은 설명 줄(`Type: …`, `Path ID: …` …)을 단다.
//! MonoBehaviour 는 스크립트 스키마 없이 본문에서 정렬된 로컬 포인터를 찾아 Sprite·Texture2D 를
//! 캔버스 자식으로 붙인다(원본 `AppendImageReferences`).

use std::collections::HashSet;

use super::catalog::PrefabEntry;
use super::EntryLocation;
use crate::error::{unity_err, Result};
use crate::objects::{class_id, parse_sprite, PPtr};
use crate::reader::ByteReader;
use crate::serialized::ObjectInfo;

/// 계층 깊이 상한(원본과 같다).
const MAX_DEPTH: usize = 256;
const TRANSFORM: i32 = 4;
const CANVAS_RENDERER: i32 = 222;
const RECT_TRANSFORM: i32 = 224;
/// 오브젝트 머리에서 이름을 찾을 때 읽는 길이(원본 `ReadImageName`).
const NAME_PROBE: u32 = 1024;

/// 프리팹 트리의 마디.
#[derive(Debug, Clone, PartialEq)]
pub struct PrefabNode {
    pub name: String,
    pub kind: PrefabNodeKind,
    /// 원본 `UnityPrefabNodeInfo.Fields`(설명 줄). 폴더·캔버스는 비어 있다.
    pub fields: Vec<String>,
    pub children: Vec<PrefabNode>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PrefabNodeKind {
    /// `GameObject`·컴포넌트·풀지 못한 참조(원본 `UnityPrefabNodeInfo`, 값은 형식 이름).
    Info(String),
    /// `_Components`·`_Children` 처럼 값이 없는 마디.
    Folder,
    /// Texture2D 한 장(원본 `RenderPrefabTexture`).
    Texture(EntryLocation),
    /// Sprite 를 텍스처에서 잘라 낸 그림(원본 `RenderPrefabSprite`).
    Sprite {
        sprite: EntryLocation,
        texture: EntryLocation,
    },
}

impl PrefabNode {
    fn new(name: impl Into<String>, kind: PrefabNodeKind) -> Self {
        Self {
            name: name.into(),
            kind,
            fields: Vec::new(),
            children: Vec::new(),
        }
    }

    fn info(
        name: impl Into<String>,
        type_name: &str,
        path_id: i64,
        file_id: i32,
        class: Option<i32>,
    ) -> Self {
        let mut node = Self::new(name, PrefabNodeKind::Info(type_name.to_string()));
        node.fields.push(format!("Type: {type_name}"));
        if let Some(class) = class {
            node.fields.push(format!("Class ID: {class}"));
        }
        node.fields.push(format!("File ID: {file_id}"));
        node.fields.push(format!("Path ID: {path_id}"));
        node
    }

    /// `/` 로 나눈 경로의 마디(같은 이름이면 마지막 것, WZ 트리와 같은 규칙).
    #[must_use]
    pub fn find(&self, path: &str) -> Option<&Self> {
        let mut cur = self;
        for segment in path.split('/').filter(|s| !s.is_empty()) {
            cur = cur.children.iter().rev().find(|c| c.name == segment)?;
        }
        Some(cur)
    }
}

/// 프리팹 하나를 읽는 데 필요한 것.
pub(crate) struct PrefabReader<'a> {
    pub entry: &'a PrefabEntry,
    pub read: &'a dyn Fn(&EntryLocation) -> Result<Vec<u8>>,
}

impl PrefabReader<'_> {
    fn location(&self, obj: &ObjectInfo) -> EntryLocation {
        EntryLocation {
            bundle_index: self.entry.bundle_index,
            node_index: self.entry.node_index,
            absolute_offset: self.entry.file.data_offset + obj.byte_start,
            byte_size: obj.byte_size,
            class_id: obj.class_id,
        }
    }

    fn little_endian(&self) -> bool {
        self.entry.file.is_little_endian
    }

    fn object(&self, obj: &ObjectInfo) -> Result<Vec<u8>> {
        (self.read)(&self.location(obj))
    }

    fn local(&self, pointer: PPtr) -> Option<&ObjectInfo> {
        (pointer.file_id == 0)
            .then(|| self.entry.objects.get(&pointer.path_id))
            .flatten()
    }

    /// 원본 `ReadImageName`: 오브젝트 머리의 이름 문자열. 못 읽으면 `None`.
    fn image_name(&self, loc: &EntryLocation) -> Option<String> {
        let head = EntryLocation {
            byte_size: loc.byte_size.min(NAME_PROBE),
            ..*loc
        };
        let data = (self.read)(&head).ok()?;
        ByteReader::new(&data, self.little_endian())
            .aligned_string()
            .ok()
    }

    /// 원본 `UnityPrefab.Populate`: 뿌리 GameObject 와 그 아래.
    pub(crate) fn populate(&self) -> Result<Vec<PrefabNode>> {
        let mut out = Vec::new();
        self.append_game_object(&mut out, self.entry.root_id, &mut HashSet::new(), 0)?;
        Ok(out)
    }

    fn append_game_object(
        &self,
        parent: &mut Vec<PrefabNode>,
        id: i64,
        visited: &mut HashSet<i64>,
        depth: usize,
    ) -> Result<()> {
        if depth >= MAX_DEPTH || !visited.insert(id) {
            return Err(unity_err!(
                "프리팹 GameObject 계층이 잘못됐다(깊이 {depth}, Path ID {id})"
            ));
        }
        let Some(obj) = self
            .entry
            .objects
            .get(&id)
            .filter(|o| o.class_id == class_id::GAME_OBJECT)
        else {
            return Ok(());
        };
        let data = self.object(obj)?;
        let mut r = ByteReader::new(&data, self.little_endian());
        let count = pointer_count(&mut r)?;
        let components = (0..count)
            .map(|_| read_pptr(&mut r))
            .collect::<Result<Vec<_>>>()?;
        let layer = r.i32()?;
        let name = r.aligned_string()?;

        let mut node = PrefabNode::info(name.clone(), "GameObject", id, 0, Some(obj.class_id));
        node.fields.push(format!("Name: {name}"));
        node.fields.push(format!("Layer: {layer}"));
        node.fields.push(format!("Components: {count}"));
        let mut component_list = PrefabNode::new("_Components", PrefabNodeKind::Folder);
        let mut children = PrefabNode::new("_Children", PrefabNodeKind::Folder);
        for pointer in components {
            let index = component_list.children.len().to_string();
            let Some(component) = self.local(pointer) else {
                component_list.children.push(PrefabNode::info(
                    index,
                    "Unresolved reference",
                    pointer.path_id,
                    pointer.file_id,
                    None,
                ));
                continue;
            };
            let type_name = match component.class_id {
                TRANSFORM => "Transform".to_string(),
                class_id::MONO_BEHAVIOUR => "MonoBehaviour".to_string(),
                CANVAS_RENDERER => "CanvasRenderer".to_string(),
                RECT_TRANSFORM => "RectTransform".to_string(),
                other => format!("Class {other}"),
            };
            let mut info = PrefabNode::info(
                index,
                &type_name,
                pointer.path_id,
                pointer.file_id,
                Some(component.class_id),
            );
            if component.class_id == class_id::MONO_BEHAVIOUR {
                self.describe_mono(&mut info, component)?;
            }
            if component.class_id == TRANSFORM || component.class_id == RECT_TRANSFORM {
                let data = self.object(component)?;
                let mut t = ByteReader::new(&data, self.little_endian());
                t.skip(12)?;
                let [qx, qy, qz, qw] = [t.f32()?, t.f32()?, t.f32()?, t.f32()?];
                info.fields.push(format!(
                    "Local rotation (x, y, z, w): {qx}, {qy}, {qz}, {qw}"
                ));
                let [px, py, pz] = [t.f32()?, t.f32()?, t.f32()?];
                info.fields
                    .push(format!("Local position: {px}, {py}, {pz}"));
                let [sx, sy, sz] = [t.f32()?, t.f32()?, t.f32()?];
                info.fields.push(format!("Local scale: {sx}, {sy}, {sz}"));
                let child_count = pointer_count(&mut t)?;
                for _ in 0..child_count {
                    let child = read_pptr(&mut t)?;
                    let Some(child_transform) = self
                        .local(child)
                        .filter(|c| c.class_id == TRANSFORM || c.class_id == RECT_TRANSFORM)
                    else {
                        continue;
                    };
                    let data = self.object(child_transform)?;
                    let game_object = read_pptr(&mut ByteReader::new(&data, self.little_endian()))?;
                    if game_object.file_id == 0 {
                        self.append_game_object(
                            &mut children.children,
                            game_object.path_id,
                            visited,
                            depth + 1,
                        )?;
                    }
                }
            }
            component_list.children.push(info);
        }
        node.children.push(component_list);
        node.children.push(children);
        parent.push(node);
        Ok(())
    }

    fn describe_mono(&self, info: &mut PrefabNode, component: &ObjectInfo) -> Result<()> {
        let data = self.object(component)?;
        let mut m = ByteReader::new(&data, self.little_endian());
        m.skip(12)?;
        let enabled = m.bool()?;
        info.fields.push(format!("Enabled: {enabled}"));
        m.align4()?;
        let script = read_pptr(&mut m)?;
        info.fields
            .push(format!("Script: {}/{}", script.file_id, script.path_id));
        info.fields.push(format!("Name: {}", m.aligned_string()?));
        self.append_image_references(info, &data, m.position());
        Ok(())
    }

    /// 원본 `AppendImageReferences`: 스키마 없이 정렬된 로컬 포인터가 Sprite·Texture2D 를 가리키면 붙인다.
    fn append_image_references(&self, node: &mut PrefabNode, data: &[u8], payload_offset: usize) {
        let mut seen = HashSet::new();
        let mut offset = payload_offset;
        while offset + 12 <= data.len() {
            let here = offset;
            offset += 4;
            let Ok(pointer) = read_pptr(&mut ByteReader::new(
                &data[here..here + 12],
                self.little_endian(),
            )) else {
                continue;
            };
            let Some(image) = self
                .local(pointer)
                .filter(|o| o.class_id == class_id::SPRITE || o.class_id == class_id::TEXTURE_2D)
            else {
                continue;
            };
            if !seen.insert(pointer.path_id) {
                continue;
            }
            let location = self.location(image);
            if image.class_id == class_id::TEXTURE_2D {
                let name = self.image_name(&location).unwrap_or_default();
                node.children
                    .push(PrefabNode::new(name, PrefabNodeKind::Texture(location)));
                continue;
            }
            let Ok(sprite) =
                (self.read)(&location).and_then(|data| parse_sprite(&data, self.little_endian()))
            else {
                continue;
            };
            let Some(texture) = self
                .local(sprite.texture)
                .filter(|t| t.class_id == class_id::TEXTURE_2D)
            else {
                continue;
            };
            let texture_location = self.location(texture);
            let mut sprite_node = PrefabNode::new(
                sprite.name.unwrap_or_default(),
                PrefabNodeKind::Sprite {
                    sprite: location,
                    texture: texture_location,
                },
            );
            sprite_node.children.push(PrefabNode::new(
                self.image_name(&texture_location).unwrap_or_default(),
                PrefabNodeKind::Texture(texture_location),
            ));
            node.children.push(sprite_node);
        }
    }

    /// 원본 `AppendImageAssets`: 프리팹이 든 SerializedFile 의 Texture2D 전부.
    /// `(이름 [PathID], 위치)`, 오브젝트 순서.
    pub(crate) fn textures(&self) -> Vec<(String, EntryLocation)> {
        self.entry
            .file
            .objects
            .iter()
            .filter(|o| o.class_id == class_id::TEXTURE_2D)
            .map(|o| {
                let location = self.location(o);
                let caption = match self.image_name(&location) {
                    Some(name) if !name.trim().is_empty() => format!("{name} [{}]", o.path_id),
                    _ => o.path_id.to_string(),
                };
                (caption, location)
            })
            .collect()
    }
}

fn read_pptr(r: &mut ByteReader<'_>) -> Result<PPtr> {
    Ok(PPtr {
        file_id: r.i32()?,
        path_id: r.i64()?,
    })
}

fn pointer_count(r: &mut ByteReader<'_>) -> Result<usize> {
    let count = r.i32()?;
    match usize::try_from(count) {
        Ok(n) if n <= r.remaining() / 12 => Ok(n),
        _ => Err(unity_err!("프리팹 참조 개수가 잘못됐다: {count}")),
    }
}
