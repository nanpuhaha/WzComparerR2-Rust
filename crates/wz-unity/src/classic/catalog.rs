//! 원본 `Classic/ClassicCatalog`: 번들 폴더를 찾아 열고, 컨테이너 경로로 색인을 만든다.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::image_index::{ExternalResolver, ImageIndex, NodeContext};
use super::sound::SoundIndex;
use super::EntryLocation;
use crate::bundle::UnityFsBundle;
use crate::error::{unity_err, Result, UnityError};

/// [`Catalog::build_with`] 가 취소로 멈췄을 때의 오류 설명.
pub const CANCELLED: &str = "취소됨";
use crate::objects::{class_id, parse_asset_bundle, PPtr};
use crate::serialized::{ObjectInfo, SerializedFile, HEADER_SIZE};

/// 색인 형식 판(원본 `CurrentVersion`).
pub const CURRENT_VERSION: u32 = 7;
const JSON_PREFIX: &str = "assets/wzassets/json/";
const SOUND_PREFIX: &str = "assets/wzdata/sound/";
const PREFAB_PREFIX: &str = "Assets/Prefabs/";
const GAME_OBJECT: i32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleMeta {
    /// 확장자 뺀 파일 이름.
    pub name: String,
    pub size: u64,
}

/// 프리팹 하나(원본 `UnityPrefab` 의 색인 부분). 트리 만들기는 소스(#151)가 한다.
#[derive(Debug, Clone)]
pub struct PrefabEntry {
    pub bundle_index: usize,
    pub node_index: usize,
    pub file: Arc<SerializedFile>,
    pub objects: Arc<HashMap<i64, ObjectInfo>>,
    pub root_id: i64,
}

#[derive(Debug, Default)]
pub struct Catalog {
    pub root_path: PathBuf,
    pub bundles: Vec<BundleMeta>,
    /// 논리 경로(예: `Character/00002000.img`) → 오브젝트.
    pub entries: BTreeMap<String, EntryLocation>,
    /// `Assets/Prefabs/` 뒤 경로 → 프리팹.
    pub prefabs: BTreeMap<String, PrefabEntry>,
    pub image: ImageIndex,
    pub sound: SoundIndex,
}

fn starts_with_ignore_case(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

fn ends_with_ignore_case(s: &str, suffix: &str) -> bool {
    s.len() >= suffix.len()
        && s.as_bytes()[s.len() - suffix.len()..].eq_ignore_ascii_case(suffix.as_bytes())
}

fn has_bundles(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|rd| {
        rd.flatten().any(|e| {
            e.path()
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("bundle"))
                && e.path().is_file()
        })
    })
}

fn subdirectories(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

fn read_build_target(settings: &Path) -> Option<String> {
    let text = std::fs::read_to_string(settings).ok()?;
    let at = text.find("\"m_BuildTarget\"")?;
    let rest = text[at + "\"m_BuildTarget\"".len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let end = rest.find('"')?;
    (end > 0).then(|| rest[..end].to_string())
}

impl Catalog {
    /// 원본 `ResolveBundleDirectory`: 클라이언트 폴더·StreamingAssets·aa 어디를 골라도 번들 폴더를 찾는다.
    pub fn resolve_bundle_directory(root: &Path) -> Result<PathBuf> {
        let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        if has_bundles(&root) {
            return Ok(root);
        }
        let mut aa_dirs = vec![
            root.clone(),
            root.join("StreamingAssets").join("aa"),
            root.join("aa"),
            root.join("StreamingAssets"),
        ];
        for data in subdirectories(&root) {
            if data
                .file_name()
                .is_some_and(|n| ends_with_ignore_case(&n.to_string_lossy(), "_Data"))
            {
                aa_dirs.push(data.join("StreamingAssets").join("aa"));
            }
        }
        let mut candidates = Vec::new();
        for aa in &aa_dirs {
            // Addressables 의 두 배치(원격 카탈로그 w, 로컬 StandaloneWindows64).
            candidates.push(aa.join("w"));
            if let Some(target) = read_build_target(&aa.join("settings.json")) {
                candidates.push(aa.join(target));
            }
            candidates.push(aa.join("StandaloneWindows64"));
            candidates.extend(subdirectories(aa));
            candidates.push(aa.clone());
        }
        candidates.extend(subdirectories(&root));
        candidates
            .into_iter()
            .find(|c| c.is_dir() && has_bundles(c))
            .ok_or_else(|| {
                unity_err!(
                    "AssetBundle(.bundle) 을 찾지 못했다: {}. 클라이언트의 StreamingAssets/aa 폴더나 bundle 이 든 하위 폴더를 고른다",
                    root.display()
                )
            })
    }

    /// 원본 `Build`: 폴더의 `.bundle` 을 이름 순으로 열고 색인을 만든다.
    pub fn build(root: &Path) -> Result<(Self, Vec<UnityFsBundle>)> {
        Self::build_with(root, &|| false)
    }

    /// [`Self::build`] 를 하되, 번들을 열고 색인하는 사이마다 `cancelled` 를 보고 참이면
    /// [`CANCELLED`] 오류로 멈춘다.
    pub fn build_with(
        root: &Path,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(Self, Vec<UnityFsBundle>)> {
        let check = || {
            if cancelled() {
                Err(UnityError::new(CANCELLED))
            } else {
                Ok(())
            }
        };
        check()?;
        if !root.is_dir() {
            return Err(unity_err!("데이터 폴더가 없다: {}", root.display()));
        }
        let mut files: Vec<PathBuf> = std::fs::read_dir(root)?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .is_some_and(|x| x.eq_ignore_ascii_case("bundle"))
            })
            .collect();
        files.sort();
        let mut catalog = Self {
            root_path: root.to_path_buf(),
            ..Self::default()
        };
        let mut bundles = Vec::with_capacity(files.len());
        for path in &files {
            let size = std::fs::metadata(path)?.len();
            catalog.bundles.push(BundleMeta {
                name: path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                size,
            });
            check()?;
            bundles.push(UnityFsBundle::open(path)?);
        }
        let mut indexer = Indexer {
            bundles: &bundles,
            files_by_name: None,
            external: HashMap::new(),
        };
        for index in 0..bundles.len() {
            check()?;
            let stem = catalog.bundles[index].name.clone();
            catalog.index_bundle(&mut indexer, index, &stem)?;
            bundles[index].clear_block_cache();
        }
        Ok((catalog, bundles))
    }

    /// 경로 앞쪽에서 가장 긴 색인 열쇠를 찾아 (열쇠, 나머지) 로 나눈다.
    pub fn split_image_prefix<'p>(&self, path: &'p str) -> Option<(&'p str, &'p str)> {
        let mut current = path;
        loop {
            if self.entries.contains_key(current) {
                let rest = &path[current.len()..];
                return Some((current, rest.strip_prefix('/').unwrap_or(rest)));
            }
            current = &current[..current.rfind('/')?];
        }
    }

    /// 원본 `NormalizeContainerPath`: 컨테이너 경로를 논리 열쇠로. 모르는 경로는 `None`.
    pub fn normalize_container_path(path: &str) -> Option<String> {
        if path.is_empty() {
            return None;
        }
        if let Some((_, key)) = SoundIndex::normalize_path(path) {
            return Some(key);
        }
        if starts_with_ignore_case(path, JSON_PREFIX) {
            let stripped = &path[JSON_PREFIX.len()..];
            for suffix in [".wzjson", ".json"] {
                if ends_with_ignore_case(stripped, suffix) {
                    return Some(stripped[..stripped.len() - suffix.len()].to_string());
                }
            }
            return None;
        }
        if starts_with_ignore_case(path, SOUND_PREFIX) {
            let stripped = &path[SOUND_PREFIX.len()..];
            for suffix in [".mp3", ".wav"] {
                if ends_with_ignore_case(stripped, suffix) {
                    return Some(format!(
                        "Sound/{}",
                        &stripped[..stripped.len() - suffix.len()]
                    ));
                }
            }
        }
        None
    }

    fn index_bundle(
        &mut self,
        indexer: &mut Indexer<'_>,
        bundle_index: usize,
        stem: &str,
    ) -> Result<()> {
        let bundle = &indexer.bundles[bundle_index];
        for node_index in 0..bundle.nodes().len() {
            if !bundle.nodes()[node_index].is_serialized_file() {
                continue;
            }
            // 못 읽는 SerializedFile 은 건너뛴다(원본과 같다).
            let Some(file) = read_serialized(bundle, node_index) else {
                continue;
            };
            let file = Arc::new(file);
            let objects: Arc<HashMap<i64, ObjectInfo>> =
                Arc::new(file.objects.iter().map(|o| (o.path_id, *o)).collect());
            for ab in file.objects_by_class(class_id::ASSET_BUNDLE) {
                let offset = file.data_offset + ab.byte_start;
                let asset_bundle = bundle
                    .read_node_range(node_index, offset, ab.byte_size as usize)
                    .and_then(|data| parse_asset_bundle(&data, file.is_little_endian))
                    .map_err(|e| unity_err!("AssetBundle 오브젝트를 읽지 못했다: bundle={stem}, node={node_index}: {e}"))?;
                let cx = NodeContext {
                    bundle,
                    bundle_index,
                    bundle_stem: stem,
                    node_index,
                    file: &file,
                    objects: &objects,
                };
                self.image
                    .collect_from_container(&cx, &asset_bundle.container, indexer);
                for entry in &asset_bundle.container {
                    if starts_with_ignore_case(&entry.path, PREFAB_PREFIX)
                        && ends_with_ignore_case(&entry.path, ".prefab")
                        && entry.asset.file_id == 0
                        && objects
                            .get(&entry.asset.path_id)
                            .is_some_and(|o| o.class_id == GAME_OBJECT)
                    {
                        self.prefabs.insert(
                            entry.path[PREFAB_PREFIX.len()..].to_string(),
                            PrefabEntry {
                                bundle_index,
                                node_index,
                                file: file.clone(),
                                objects: objects.clone(),
                                root_id: entry.asset.path_id,
                            },
                        );
                    }
                    let Some(key) = Self::normalize_container_path(&entry.path) else {
                        continue;
                    };
                    if entry.asset.file_id != 0 {
                        continue; // 다른 번들의 오브젝트
                    }
                    let Some(location) = cx.location_of(entry.asset.path_id) else {
                        continue;
                    };
                    let grouped = match SoundIndex::normalize_path(&entry.path) {
                        Some((region, _)) => self.sound.add(&region, &key, location),
                        None => false,
                    };
                    if !grouped {
                        self.entries.insert(key, location);
                    }
                }
            }
        }
        Ok(())
    }
}

fn read_serialized(bundle: &UnityFsBundle, node_index: usize) -> Option<SerializedFile> {
    let head = bundle.read_node_range(node_index, 0, HEADER_SIZE).ok()?;
    let len = SerializedFile::metadata_length(&head).ok()?;
    SerializedFile::parse(&bundle.read_node_range(node_index, 0, len).ok()?).ok()
}

/// 색인을 만드는 동안 다른 번들의 SerializedFile 을 찾는다(원본 `FindExternalFile`·`ResolveExternal`).
struct Indexer<'b> {
    bundles: &'b [UnityFsBundle],
    /// 노드 이름(대소문자 무시) → (번들, 노드). 이름이 겹치면 `None`.
    files_by_name: Option<HashMap<String, Option<(usize, usize)>>>,
    external: HashMap<String, Option<Arc<SerializedFile>>>,
}

impl Indexer<'_> {
    fn find_external_file(
        &mut self,
        source: &SerializedFile,
        file_id: i32,
    ) -> Option<((usize, usize), Arc<SerializedFile>)> {
        let ext = usize::try_from(file_id)
            .ok()
            .filter(|&f| f > 0)
            .and_then(|f| source.externals.get(f - 1))?;
        let name = ext
            .path_name
            .rsplit(['/', '\\'])
            .next()
            .filter(|n| !n.is_empty())?
            .to_ascii_lowercase();
        let bundles = self.bundles;
        let by_name = self.files_by_name.get_or_insert_with(|| {
            let mut map: HashMap<String, Option<(usize, usize)>> = HashMap::new();
            for (bi, bundle) in bundles.iter().enumerate() {
                for (ni, node) in bundle.nodes().iter().enumerate() {
                    if !node.is_serialized_file() {
                        continue;
                    }
                    map.entry(node.name.to_ascii_lowercase())
                        .and_modify(|v| *v = None)
                        .or_insert(Some((bi, ni)));
                }
            }
            map
        });
        let place = (*by_name.get(&name)?)?;
        let meta = self
            .external
            .entry(name)
            .or_insert_with(|| read_serialized(&bundles[place.0], place.1).map(Arc::new))
            .clone()?;
        Some((place, meta))
    }
}

impl ExternalResolver for Indexer<'_> {
    fn resolve_external(
        &mut self,
        source: &SerializedFile,
        pointer: PPtr,
    ) -> Option<(EntryLocation, Arc<SerializedFile>)> {
        if pointer.path_id == 0 {
            return None;
        }
        let ((bundle_index, node_index), target) =
            self.find_external_file(source, pointer.file_id)?;
        let obj = target
            .objects
            .iter()
            .find(|o| o.path_id == pointer.path_id)?;
        Some((
            EntryLocation {
                bundle_index,
                node_index,
                absolute_offset: target.data_offset + obj.byte_start,
                byte_size: obj.byte_size,
                class_id: obj.class_id,
            },
            target.clone(),
        ))
    }

    fn bundle(&self, index: usize) -> Option<&UnityFsBundle> {
        self.bundles.get(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_indexes_json_sound_prefab_and_sheets() {
        use crate::bundle::testing::{build as bundle, NodeSpec};
        use crate::objects::testing::W;
        use crate::serialized::testing::{build as serialized, ObjSpec};

        let mut ab = W::default();
        // (경로, file_id, path_id)
        let container = [
            ("Assets/WzAssets/Json/Character/00002000.img.wzjson", 0, 2),
            (
                "Assets/WzAssets/Sound/KR/Sound/Bgm00.img/GoPicnic.mp3",
                0,
                3,
            ),
            // 두 토막 소리 열쇠는 묶음에 못 들어가도 일반 항목으로 남는다.
            ("Assets/WzAssets/Sound/KR/Bgm01/Short.mp3", 0, 3),
            ("Assets/Prefabs/UI/Login.prefab", 0, 4),
            (
                "Assets/WzAssets/SpriteSheet/KR/Character/00002000.img.wzspritesheet",
                0,
                5,
            ),
            (
                "Assets/WzAssets/SpriteSheet/KR/Character/00002000.img_0.png",
                0,
                6,
            ),
            // 다른 파일을 가리키는 시트 항목은 이 파일의 path_id 로 풀지 않는다.
            (
                "Assets/WzAssets/SpriteSheet/KR/Character/00002001.img.wzspritesheet",
                1,
                5,
            ),
            ("Assets/Unknown.txt", 0, 2),
        ];
        ab.string("data").i32(0).i32(container.len() as i32);
        for (path, file_id, id) in container {
            ab.string(path).i32(0).i32(1).pptr(file_id, id);
        }
        let file = serialized(
            &[
                ObjSpec {
                    path_id: 1,
                    class_id: 142,
                    data: ab.0,
                },
                ObjSpec {
                    path_id: 2,
                    class_id: 49,
                    data: vec![0; 8],
                },
                ObjSpec {
                    path_id: 3,
                    class_id: 83,
                    data: vec![0; 8],
                },
                ObjSpec {
                    path_id: 4,
                    class_id: 1,
                    data: vec![0; 8],
                },
                ObjSpec {
                    path_id: 5,
                    class_id: 49,
                    data: vec![0; 8],
                },
                ObjSpec {
                    path_id: 6,
                    class_id: 28,
                    data: vec![0; 8],
                },
            ],
            false,
            &[],
        );
        let bytes = bundle(
            &[NodeSpec {
                name: "CAB-1",
                flags: 4,
                data: &file,
            }],
            256,
            true,
            false,
        );
        let dir = std::env::temp_dir().join(format!("wz-unity-build-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("spritesheet_kr.bundle"), &bytes).unwrap();
        std::fs::write(dir.join("readme.txt"), b"x").unwrap();
        let (catalog, bundles) = Catalog::build(&dir).unwrap();
        assert_eq!(bundles.len(), 1);
        assert_eq!(catalog.bundles[0].name, "spritesheet_kr");
        assert_eq!(
            catalog.entries.keys().collect::<Vec<_>>(),
            ["Bgm01/Short", "Character/00002000.img"]
        );
        assert_eq!(catalog.entries["Bgm01/Short"].class_id, 83);
        assert!(!catalog
            .image
            .sheets_by_path
            .contains_key("Character/00002001.img"));
        assert_eq!(catalog.entries["Character/00002000.img"].class_id, 49);
        let sound = catalog.sound.group("Sound/Bgm00.img").unwrap();
        assert_eq!(sound.clips["GoPicnic"].class_id, 83);
        assert_eq!(catalog.prefabs["UI/Login.prefab"].root_id, 4);
        let sheet = &catalog.image.sheets_by_path["Character/00002000.img"]["KR"];
        assert_eq!(sheet.index_location.unwrap().class_id, 49);
        assert!(!sheet.index_is_asset);
        assert_eq!(
            sheet
                .atlas_pages
                .iter()
                .map(|(p, l)| (*p, l.class_id))
                .collect::<Vec<_>>(),
            [(0, 28)]
        );
        // 위치로 오브젝트 바이트를 되읽는다.
        let loc = catalog.entries["Character/00002000.img"];
        let data = bundles[0]
            .read_node_range(loc.node_index, loc.absolute_offset, loc.byte_size as usize)
            .unwrap();
        assert_eq!(data, vec![0; 8]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn container_paths_become_logical_keys() {
        let n = Catalog::normalize_container_path;
        assert_eq!(
            n("Assets/WzAssets/Json/Character/00002000.img.wzjson").as_deref(),
            Some("Character/00002000.img")
        );
        assert_eq!(
            n("assets/wzassets/json/String/Eqp.img.json").as_deref(),
            Some("String/Eqp.img")
        );
        assert_eq!(n("assets/wzassets/json/x.txt"), None);
        assert_eq!(
            n("Assets/WzData/Sound/Bgm00/GoPicnic.mp3").as_deref(),
            Some("Sound/Bgm00/GoPicnic")
        );
        assert_eq!(
            n("Assets/WzAssets/Sound/KR/Bgm00/GoPicnic.mp3").as_deref(),
            Some("Bgm00/GoPicnic")
        );
        assert_eq!(n("Assets/Other.png"), None);
        assert_eq!(n(""), None);
    }

    #[test]
    fn split_finds_the_longest_known_prefix() {
        let mut c = Catalog::default();
        let loc = EntryLocation {
            bundle_index: 0,
            node_index: 0,
            absolute_offset: 0,
            byte_size: 0,
            class_id: 114,
        };
        c.entries.insert("Character/00002000.img".into(), loc);
        assert_eq!(
            c.split_image_prefix("Character/00002000.img/stand1/0/body"),
            Some(("Character/00002000.img", "stand1/0/body"))
        );
        assert_eq!(
            c.split_image_prefix("Character/00002000.img"),
            Some(("Character/00002000.img", ""))
        );
        assert_eq!(c.split_image_prefix("Map/x"), None);
    }

    #[test]
    fn bundle_directory_is_found_under_streaming_assets() {
        let dir = std::env::temp_dir().join(format!("wz-unity-resolve-{}", std::process::id()));
        let target = dir
            .join("MapleClassic_Data")
            .join("StreamingAssets")
            .join("aa")
            .join("StandaloneWindows64");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("a.bundle"), b"x").unwrap();
        let found = Catalog::resolve_bundle_directory(&dir).unwrap();
        assert!(
            found.ends_with("StandaloneWindows64"),
            "{}",
            found.display()
        );
        assert!(Catalog::resolve_bundle_directory(&target)
            .unwrap()
            .ends_with("StandaloneWindows64"));
        let empty = dir.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(Catalog::resolve_bundle_directory(&empty).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn build_target_is_read_from_settings() {
        let dir = std::env::temp_dir().join(format!("wz-unity-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("settings.json");
        std::fs::write(
            &p,
            r#"{"m_buildTarget":"x","m_BuildTarget" : "StandaloneOSX"}"#,
        )
        .unwrap();
        assert_eq!(read_build_target(&p).as_deref(), Some("StandaloneOSX"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
