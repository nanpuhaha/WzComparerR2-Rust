//! 다른 크레이트(wz-app·wz-cli)와 이 크레이트의 시험이 함께 쓰는 합성 Classic World 폴더.
//! 실제 게임 자산은 쓰지 않는다.

use std::path::Path;

/// `dir` 에 번들 하나짜리 Classic World 폴더를 만든다.
///
/// - `Character/00002000.img`: WZJS(`stand/0`·`walk/0` 캔버스, `info` = 7)
/// - KR 스프라이트시트(WZSS, 2x2 RGBA32 페이지, 1x2 프레임 두 개)
/// - `Sound/Bgm00.img` 의 `GoPicnic`(2채널 44.1kHz 1.5초)·`Field/Wind`(1채널 22.05kHz 0.5초). 소리는
///   자원 노드 `CAB-1.resource` 의 16바이트 뒤 FSB5
/// - `Etc/Data` TextAsset(`{}`)
///
/// # Errors
///
/// 폴더나 파일을 쓰지 못하면.
pub fn write_classic_dir(dir: &Path) -> std::io::Result<()> {
    write_classic_dir_with(dir, false)
}

/// [`write_classic_dir`] 과 같되, `text_sheet` 이면 WZSS 색인을 TextAsset(49)로 담는다.
///
/// # Errors
///
/// 폴더나 파일을 쓰지 못하면.
pub fn write_classic_dir_with(dir: &Path, text_sheet: bool) -> std::io::Result<()> {
    write_sample(
        dir,
        &SampleSpec {
            text_sheet,
            ..SampleSpec::default()
        },
    )
}

/// 합성 폴더의 바꿀 수 있는 부분(비교 시험용).
#[derive(Debug, Clone)]
pub struct SampleSpec {
    /// WZSS 색인을 TextAsset(49)로 담는다.
    pub text_sheet: bool,
    /// `Character/00002000.img/info` 값.
    pub info: i32,
    /// 아틀라스 왼쪽 아래 픽셀(= `stand/0` 의 아래 픽셀).
    pub corner: [u8; 4],
    /// 텍스처 오른쪽 위 픽셀. 프리팹 Sprite(왼쪽 열)의 잘린 지역 밖이다.
    pub far_corner: [u8; 4],
    /// `Etc/Data` TextAsset 원문.
    pub data_text: &'static [u8],
    /// `Etc/Data` 를 컨테이너에 올리는지(끄면 그 이미지가 없다).
    pub with_text: bool,
    /// 스프라이트시트의 지역판(`KR`).
    pub sheet_region: &'static str,
    /// `Sound/Bgm00.img` 를 WZJS 항목으로도 올린다(소리 묶음과 같은 열쇠).
    pub sound_json: bool,
    /// 소리 묶음에 조각 `Extra` 를 더한다(같은 AudioClip).
    pub extra_clip: bool,
    /// 소리 묶음에 읽을 수 없는 조각 `Broken` 을 더한다.
    pub broken_clip: bool,
    /// 같은 시트·페이지를 이 지역판으로도 올린다(지역판 두 개).
    pub extra_region: Option<&'static str>,
    /// `GoPicnic` AudioClip 의 `Length` 초.
    pub clip_length: f32,
    /// `Assets/Prefabs/UI/UIMiniMap.prefab` 프리팹(뿌리 GameObject → Transform·MonoBehaviour,
    /// 자식 GameObject 하나, MonoBehaviour 는 Sprite 를 가리킨다).
    pub prefab: bool,
    /// `Character/00002000.img` 에 같은 이름의 `info`(문자열 `dup`, 자식 하나)를 하나 더 둔다.
    pub duplicate_info: bool,
    /// `Character/00002000.img/pos` 에 소수 벡터 `(3.5, -2.5)` 를 둔다.
    pub fractional_vector: bool,
    /// 프리팹 MonoBehaviour 가 가리키는 스프라이트 이름(미니맵 아이콘 열쇠가 된다).
    pub prefab_icon: &'static str,
    /// 맵 한 장 분량(#173): WZJS `Map/Map/Map0/000000000.img`(미니맵 캔버스·포털 하나·
    /// 오브젝트 하나), 그 오브젝트의 `Map/Obj/acc.img`, `UI/UIWindow2.img`(미니맵 프레임 9-patch)와
    /// 각각의 스프라이트시트. `Map/MapHelper.img` 는 없다.
    pub minimap: bool,
    /// 스프라이트셋 `UI/Basic.img/BtOK`(#180): 고정 칸 둘(`0` 만 프리팹 Sprite 를 가리킴) 셋 에셋.
    /// 프리팹 Sprite(1x2)·텍스처를 함께 둔다.
    pub sprite_set: bool,
    /// 크기 시험(#180)용 `Npc/9000000.img`: KR·JP 시트가 같은 경로에 다른 크기의 프레임을 둔다.
    /// KR 은 `stand/0`(1x2), UOL `say/0 → ../move/0` 로만 찾는 `move/0`(2x2), 너비 0 인 `zero/0`,
    /// 텍스처 밖으로 나가는 `wide/0` 를, JP 는 `stand/0`(2x1)만 둔다. 둘 다 2x2 텍스처 하나.
    pub npc_sheets: Option<NpcTexture>,
    /// 더 올릴 TextAsset(`Json/` 아래 경로, 원문). 툴팁 시험(#174)이 `String/KR/Mob`·`String/Eqp.img`
    /// 같은 문자열 JSON 을 둔다. 경로 ID 는 60 부터.
    pub texts: &'static [(&'static str, &'static [u8])],
}

/// [`SampleSpec::npc_sheets`] 텍스처.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NpcTexture {
    /// TextureFormat(기본 RGBA32 = 4).
    pub format: i32,
    /// 픽셀 데이터를 모자라게(머리는 정상) 둔다. 그림은 풀지 못하고 크기만 안다.
    pub truncated: bool,
}

impl Default for NpcTexture {
    fn default() -> Self {
        Self {
            format: crate::texture::FORMAT_RGBA32,
            truncated: false,
        }
    }
}

impl Default for SampleSpec {
    fn default() -> Self {
        Self {
            text_sheet: false,
            info: 7,
            corner: [255, 0, 0, 255],
            far_corner: [255, 255, 255, 255],
            data_text: b"{}",
            with_text: true,
            sheet_region: "KR",
            sound_json: false,
            extra_clip: false,
            broken_clip: false,
            extra_region: None,
            clip_length: 1.5,
            prefab: false,
            duplicate_info: false,
            fractional_vector: false,
            prefab_icon: "mark",
            minimap: false,
            sprite_set: false,
            npc_sheets: None,
            texts: &[],
        }
    }
}

/// [`SampleSpec`] 대로 만든다.
///
/// # Errors
///
/// 폴더나 파일을 쓰지 못하면.
pub fn write_sample(dir: &Path, spec: &SampleSpec) -> std::io::Result<()> {
    let text_sheet = spec.text_sheet;
    use crate::bundle::testing::{build as bundle, NodeSpec};
    use crate::objects::testing::{texture, W};
    use crate::serialized::testing::{build as serialized, ObjSpec};
    use crate::spritesheet::WzssRect;
    use crate::texture::FORMAT_RGBA32;
    use crate::wzjs::testing::{build as wzjs, dir as wzdir, leaf};
    use crate::wzjs::WzjsValue;

    fn mono(payload: &[u8]) -> Vec<u8> {
        let mut w = W::default();
        w.pptr(0, 0)
            .u8(1)
            .align()
            .pptr(0, 0)
            .string("x")
            .bytes(payload);
        w.0
    }
    let mut character = vec![
        wzdir("stand", vec![leaf("0", WzjsValue::Canvas)]),
        wzdir("walk", vec![leaf("0", WzjsValue::Canvas)]),
        leaf("info", WzjsValue::Int(spec.info)),
    ];
    if spec.fractional_vector {
        character.push(leaf("pos", WzjsValue::Vector(3.5, -2.5)));
    }
    if spec.duplicate_info {
        let mut dup = leaf("info", WzjsValue::String("dup".into()));
        dup.children.push(leaf("x", WzjsValue::Int(1)));
        character.push(dup);
    }
    let tree = wzjs(&wzdir("00002000.img", character));
    let r = |x, y| WzssRect {
        x,
        y,
        width: 1,
        height: 2,
    };
    let sheet = crate::classic::wzss::testing::build(
        "Character/00002000.img",
        &[("stand/0", r(0, 0)), ("walk/0", r(1, 0))],
        &[],
    );
    // 2x2, 행은 Unity 순서(아래 행 먼저). 왼쪽 열 = 빨강(아래)·초록(위).
    let pixels: Vec<u8> = [
        spec.corner,
        [0, 0, 255, 255],
        [0, 255, 0, 255],
        spec.far_corner,
    ]
    .concat();
    // 소리 자원: Vorbis 패킷 세 개짜리 FSB5(재생할 수는 없지만 Ogg 로 다시 쌀 수 있다).
    let fsb = crate::audio::testing::fsb(
        crate::audio::testing::any_setup_crc(),
        &[vec![0; 8], vec![2; 8], vec![4; 8]],
        1000,
    );
    // 자원 노드 앞에 채움 바이트를 두어 AudioClip 의 자원 위치가 0 이 아니게 한다.
    const RESOURCE_PAD: usize = 16;
    let resource: Vec<u8> = [vec![0xAB; RESOURCE_PAD], fsb.clone()].concat();
    let audio_clip = |name: &str, channels: i32, frequency: i32, length: f32| {
        let mut clip = W::default();
        clip.string(name)
            .i32(0)
            .i32(channels)
            .i32(frequency)
            .i32(16)
            .f32(length)
            .u8(0)
            .u8(0)
            .u8(0)
            .align()
            .i32(0)
            .u8(0)
            .u8(0)
            .align()
            .string("archive:/CAB-1/CAB-1.resource")
            .u64(RESOURCE_PAD as u64)
            .u64(fsb.len() as u64)
            .i32(2);
        clip.0
    };
    let clip = audio_clip("GoPicnic", 2, 44100, spec.clip_length);
    let wind = audio_clip("Wind", 1, 22050, 0.5);
    // 읽을 수 없는 AudioClip(채널 0).
    let broken = audio_clip("Broken", 0, 44100, 1.0);

    let sheet_index = format!(
        "Assets/WzAssets/SpriteSheet/{}/Character/00002000.img.wzspritesheet",
        spec.sheet_region
    );
    let sheet_page = format!(
        "Assets/WzAssets/SpriteSheet/{}/Character/00002000.img_0.png",
        spec.sheet_region
    );
    let container = [
        ("Assets/WzAssets/Json/Character/00002000.img.wzjson", 2),
        (sheet_index.as_str(), 3),
        (sheet_page.as_str(), 4),
        ("Assets/WzAssets/Sound/KR/Sound/Bgm00.img/GoPicnic.mp3", 5),
        // 이름에 `/` 가 든 조각(다른 AudioClip).
        ("Assets/WzAssets/Sound/KR/Sound/Bgm00.img/Field/Wind.mp3", 7),
        ("Assets/WzAssets/Json/Etc/Data.json", 6),
    ];
    let mut container: Vec<(&str, i64)> = container
        .into_iter()
        .filter(|(_, id)| spec.with_text || *id != 6)
        .collect();
    if spec.sound_json {
        container.push(("Assets/WzAssets/Json/Sound/Bgm00.img.wzjson", 2));
    }
    if spec.extra_clip {
        container.push(("Assets/WzAssets/Sound/KR/Sound/Bgm00.img/Extra.mp3", 5));
    }
    let extra_sheet = spec.extra_region.map(|r| {
        (
            format!("Assets/WzAssets/SpriteSheet/{r}/Character/00002000.img.wzspritesheet"),
            format!("Assets/WzAssets/SpriteSheet/{r}/Character/00002000.img_0.png"),
        )
    });
    if let Some((index, page)) = &extra_sheet {
        container.push((index.as_str(), 3));
        container.push((page.as_str(), 4));
    }
    if spec.broken_clip {
        container.push(("Assets/WzAssets/Sound/KR/Sound/Bgm00.img/Broken.mp3", 8));
    }
    if spec.sprite_set {
        container.push(("Assets/WzAssets/SpriteSet/UI/Basic.img/BtOK.asset", 26));
    }
    if spec.npc_sheets.is_some() {
        container.push(("Assets/WzAssets/Json/Npc/9000000.img.wzjson", 50));
        container.push((
            "Assets/WzAssets/SpriteSheet/KR/Npc/9000000.img.wzspritesheet",
            51,
        ));
        container.push(("Assets/WzAssets/SpriteSheet/KR/Npc/9000000.img_0.png", 53));
        container.push((
            "Assets/WzAssets/SpriteSheet/JP/Npc/9000000.img.wzspritesheet",
            52,
        ));
        container.push(("Assets/WzAssets/SpriteSheet/JP/Npc/9000000.img_0.png", 53));
    }
    if spec.prefab {
        container.push(("Assets/Prefabs/UI/UIMiniMap.prefab", 20));
    }
    let map_sheet_index = format!(
        "Assets/WzAssets/SpriteSheet/{}/Map/Map/Map0/000000000.img.wzspritesheet",
        spec.sheet_region
    );
    let map_sheet_page = format!(
        "Assets/WzAssets/SpriteSheet/{}/Map/Map/Map0/000000000.img_0.png",
        spec.sheet_region
    );
    let ui_sheet_index = format!(
        "Assets/WzAssets/SpriteSheet/{}/UI/UIWindow2.img.wzspritesheet",
        spec.sheet_region
    );
    let ui_sheet_page = format!(
        "Assets/WzAssets/SpriteSheet/{}/UI/UIWindow2.img_0.png",
        spec.sheet_region
    );
    let obj_sheet_index = format!(
        "Assets/WzAssets/SpriteSheet/{}/Map/Obj/acc.img.wzspritesheet",
        spec.sheet_region
    );
    let obj_sheet_page = format!(
        "Assets/WzAssets/SpriteSheet/{}/Map/Obj/acc.img_0.png",
        spec.sheet_region
    );
    let mob_sheet_index = format!(
        "Assets/WzAssets/SpriteSheet/{}/Mob/0100100.img.wzspritesheet",
        spec.sheet_region
    );
    let mob_sheet_page = format!(
        "Assets/WzAssets/SpriteSheet/{}/Mob/0100100.img_0.png",
        spec.sheet_region
    );
    let bare_mob_sheet_index = format!(
        "Assets/WzAssets/SpriteSheet/{}/Mob/0100102.img.wzspritesheet",
        spec.sheet_region
    );
    let bare_mob_sheet_page = format!(
        "Assets/WzAssets/SpriteSheet/{}/Mob/0100102.img_0.png",
        spec.sheet_region
    );
    if spec.minimap {
        container.push(("Assets/WzAssets/Json/Map/Map/Map0/000000000.img.wzjson", 30));
        container.push(("Assets/WzAssets/Json/UI/UIWindow2.img.wzjson", 31));
        container.push((map_sheet_index.as_str(), 32));
        container.push((map_sheet_page.as_str(), 4));
        container.push((ui_sheet_index.as_str(), 33));
        container.push((ui_sheet_page.as_str(), 4));
        container.push(("Assets/WzAssets/Json/Map/Obj/acc.img.wzjson", 34));
        container.push((obj_sheet_index.as_str(), 35));
        container.push((obj_sheet_page.as_str(), 4));
        container.push(("Assets/WzAssets/Json/Mob/0100100.img.wzjson", 36));
        container.push((mob_sheet_index.as_str(), 37));
        container.push((mob_sheet_page.as_str(), 4));
        container.push(("Assets/WzAssets/Json/Mob/0100101.img.wzjson", 38));
        container.push(("Assets/WzAssets/Json/Mob/0100102.img.wzjson", 39));
        container.push((bare_mob_sheet_index.as_str(), 40));
        container.push((bare_mob_sheet_page.as_str(), 4));
    }
    let text_keys: Vec<(String, i64)> = spec
        .texts
        .iter()
        .zip(60..)
        .map(|((path, _), id)| (format!("Assets/WzAssets/Json/{path}.json"), id))
        .collect();
    container.extend(text_keys.iter().map(|(key, id)| (key.as_str(), *id)));
    let mut ab = W::default();
    ab.string("data").i32(0).i32(container.len() as i32);
    for (path, id) in container {
        ab.string(path).i32(0).i32(1).pptr(0, id);
    }
    let mut text = W::default();
    text.string("Data")
        .u32(spec.data_text.len() as u32)
        .bytes(spec.data_text);
    let mut prefab_objects = Vec::new();
    if spec.prefab || spec.sprite_set {
        let game_object = |components: &[i64], name: &str| {
            let mut g = W::default();
            g.i32(components.len() as i32);
            for c in components {
                g.pptr(0, *c);
            }
            g.i32(5).string(name);
            g.0
        };
        let transform = |go: i64, pos: f32, children: &[i64]| {
            let mut t = W::default();
            t.pptr(0, go)
                .f32(0.0)
                .f32(0.0)
                .f32(0.0)
                .f32(1.0)
                .f32(pos)
                .f32(2.0)
                .f32(0.0)
                .f32(1.0)
                .f32(1.0)
                .f32(1.0)
                .i32(children.len() as i32);
            for c in children {
                t.pptr(0, *c);
            }
            t.pptr(0, 0);
            t.0
        };
        let mut mono = W::default();
        // m_GameObject, m_Enabled, m_Script, m_Name, 그 뒤 본문: 정렬된 Sprite 포인터 하나.
        mono.pptr(0, 20)
            .u8(1)
            .align()
            .pptr(0, 99)
            .string("Icons")
            .i32(7)
            .pptr(0, 25)
            .pptr(0, 25);
        let mut sprite = W::default();
        sprite
            .string(spec.prefab_icon)
            .f32(0.0)
            .f32(0.0)
            .f32(1.0)
            .f32(2.0)
            .bytes(&[0; 8 + 16 + 4])
            .f32(0.5)
            .f32(0.5)
            .bytes(&[0; 4])
            .u8(0)
            .align()
            .bytes(&[0; 24])
            .i32(0)
            .pptr(0, 0)
            .pptr(0, 4);
        prefab_objects = vec![
            ObjSpec {
                path_id: 20,
                class_id: 1,
                data: game_object(&[21, 22, 77], "UIMiniMap"),
            },
            ObjSpec {
                path_id: 21,
                class_id: 224,
                data: transform(20, 3.0, &[24]),
            },
            ObjSpec {
                path_id: 22,
                class_id: 114,
                data: mono.0,
            },
            ObjSpec {
                path_id: 23,
                class_id: 1,
                data: game_object(&[24], "Frame"),
            },
            ObjSpec {
                path_id: 24,
                class_id: 4,
                data: transform(23, -1.5, &[]),
            },
            ObjSpec {
                path_id: 25,
                class_id: 213,
                data: sprite.0,
            },
        ];
        if spec.sprite_set {
            // 고정 칸 둘과 표시 1: 첫 칸만 Sprite, 둘째는 비었다.
            let mut set = W::default();
            set.pptr(0, 0)
                .u8(1)
                .align()
                .pptr(0, 0)
                .string("BtOK")
                .pptr(0, 25)
                .pptr(0, 0)
                .i32(1);
            prefab_objects.push(ObjSpec {
                path_id: 26,
                class_id: 114,
                data: set.0,
            });
        }
    }
    let mut objects = vec![
        ObjSpec {
            path_id: 1,
            class_id: 142,
            data: ab.0,
        },
        ObjSpec {
            path_id: 2,
            class_id: 114,
            data: mono(&tree),
        },
        ObjSpec {
            path_id: 3,
            class_id: if text_sheet { 49 } else { 114 },
            data: if text_sheet {
                let mut t = W::default();
                t.string("sheet").u32(sheet.len() as u32).bytes(&sheet);
                t.0
            } else {
                mono(&sheet)
            },
        },
        ObjSpec {
            path_id: 4,
            class_id: 28,
            data: texture("p0", 2, 2, FORMAT_RGBA32, Some(&pixels), None),
        },
        ObjSpec {
            path_id: 5,
            class_id: 83,
            data: clip,
        },
        ObjSpec {
            path_id: 7,
            class_id: 83,
            data: wind,
        },
        ObjSpec {
            path_id: 8,
            class_id: 83,
            data: broken,
        },
        ObjSpec {
            path_id: 6,
            class_id: 49,
            data: text.0,
        },
    ];
    objects.extend(prefab_objects);
    for ((path, body), id) in spec.texts.iter().zip(60..) {
        let name = path.rsplit('/').next().unwrap_or(path);
        let mut t = W::default();
        t.string(name).u32(body.len() as u32).bytes(body);
        objects.push(ObjSpec {
            path_id: id,
            class_id: 49,
            data: t.0,
        });
    }
    if let Some(npc) = spec.npc_sheets {
        let canvas = |name: &'static str| wzdir(name, vec![leaf("0", WzjsValue::Canvas)]);
        let tree = wzjs(&wzdir(
            "9000000.img",
            vec![
                canvas("stand"),
                canvas("move"),
                canvas("zero"),
                canvas("wide"),
                wzdir("say", vec![leaf("0", WzjsValue::Uol("../move/0".into()))]),
            ],
        ));
        let rect = |x, y, width, height| WzssRect {
            x,
            y,
            width,
            height,
        };
        // `move/0` 은 열쇠 없이 UOL 로만 가리키는 프레임이다. 프레임 순서는 열쇠 순서를 따르므로
        // 숨은 열쇠 `hidden/0` 의 자리를 열쇠로 정렬해 구한다.
        let kr_nodes = [
            ("stand/0", rect(0, 0, 1, 2)),
            ("hidden/0", rect(0, 0, 2, 2)),
            ("zero/0", rect(0, 0, 0, 1)),
            ("wide/0", rect(1, 0, 2, 1)),
        ];
        let mut keys: Vec<String> = kr_nodes
            .iter()
            .map(|(n, _)| crate::classic::wzss::compute_node_key(&format!("Npc/9000000.img/{n}")))
            .collect();
        let hidden = keys[1].clone();
        keys.sort();
        let hidden_frame = keys.iter().position(|k| *k == hidden);
        let kr = crate::classic::wzss::testing::build(
            "Npc/9000000.img",
            &kr_nodes,
            &[("../move/0", hidden_frame)],
        );
        let jp = crate::classic::wzss::testing::build(
            "Npc/9000000.img",
            &[("stand/0", rect(0, 0, 2, 1))],
            &[],
        );
        let pixels = vec![9u8; if npc.truncated { 4 } else { 16 }];
        for (path_id, payload) in [(50, tree), (51, kr), (52, jp)] {
            objects.push(ObjSpec {
                path_id,
                class_id: 114,
                data: mono(&payload),
            });
        }
        objects.push(ObjSpec {
            path_id: 53,
            class_id: 28,
            data: texture("npc", 2, 2, npc.format, Some(&pixels), None),
        });
    }
    if spec.minimap {
        let int = |name: &'static str, v: i32| leaf(name, WzjsValue::Int(v));
        let map = wzjs(&wzdir(
            "000000000.img",
            vec![
                wzdir("info", vec![int("version", 10)]),
                wzdir(
                    "0",
                    vec![wzdir(
                        "obj",
                        vec![wzdir(
                            "0",
                            vec![
                                leaf("oS", WzjsValue::String("acc".into())),
                                leaf("l0", WzjsValue::String("a".into())),
                                leaf("l1", WzjsValue::String("b".into())),
                                leaf("l2", WzjsValue::String("c".into())),
                                int("x", 0),
                                int("y", 0),
                                int("z", 0),
                            ],
                        )],
                    )],
                ),
                wzdir(
                    "miniMap",
                    vec![
                        int("width", 100),
                        int("height", 200),
                        int("centerX", 50),
                        int("centerY", 100),
                        int("mag", 0),
                        leaf("canvas", WzjsValue::Canvas),
                    ],
                ),
                wzdir(
                    "portal",
                    vec![wzdir(
                        "0",
                        vec![
                            leaf("pn", WzjsValue::String("sp".into())),
                            int("pt", 2),
                            int("x", 0),
                            int("y", 0),
                        ],
                    )],
                ),
            ],
        ));
        let parts = ["nw", "nw2", "n", "ne", "w", "e", "sw", "s", "se"];
        let ui = wzjs(&wzdir(
            "UIWindow2.img",
            vec![wzdir(
                "MiniMap",
                vec![wzdir(
                    "MaxMap",
                    parts.iter().map(|p| leaf(p, WzjsValue::Canvas)).collect(),
                )],
            )],
        ));
        let map_sheet = crate::classic::wzss::testing::build(
            "Map/Map/Map0/000000000.img",
            &[("miniMap/canvas", r(0, 0))],
            &[],
        );
        let frame_rects: Vec<(String, WzssRect)> = parts
            .iter()
            .map(|p| (format!("MiniMap/MaxMap/{p}"), r(1, 0)))
            .collect();
        let frame_refs: Vec<(&str, WzssRect)> = frame_rects
            .iter()
            .map(|(n, rect)| (n.as_str(), *rect))
            .collect();
        let ui_sheet = crate::classic::wzss::testing::build("UI/UIWindow2.img", &frame_refs, &[]);
        let obj = wzjs(&wzdir(
            "acc.img",
            vec![wzdir(
                "a",
                vec![wzdir(
                    "b",
                    vec![wzdir("c", vec![leaf("0", WzjsValue::Canvas)])],
                )],
            )],
        ));
        let obj_sheet =
            crate::classic::wzss::testing::build("Map/Obj/acc.img", &[("a/b/c/0", r(0, 0))], &[]);
        // 몬스터: `stand/0` 은 1×1 자리표(원본은 건너뜀), `move/0` 이 1×2 실제 프레임.
        let mob = wzjs(&wzdir(
            "0100100.img",
            vec![
                wzdir("info", vec![int("level", 1)]),
                wzdir("stand", vec![leaf("0", WzjsValue::Canvas)]),
                wzdir("move", vec![leaf("0", WzjsValue::Canvas)]),
            ],
        ));
        let mob_sheet = crate::classic::wzss::testing::build(
            "Mob/0100100.img",
            &[
                (
                    "stand/0",
                    WzssRect {
                        x: 0,
                        y: 0,
                        width: 1,
                        height: 1,
                    },
                ),
                ("move/0", r(1, 0)),
            ],
            &[],
        );
        // 액션 프레임 없이 `info/link` 로 위 몬스터를 가리키는 몬스터.
        let linked = wzjs(&wzdir(
            "0100101.img",
            vec![wzdir("info", vec![int("level", 2), int("link", 100_100)])],
        ));
        // `stand/0` 캔버스에 스프라이트가 없는(시트에 없는) 몬스터. `move/0` 만 그림이 있다.
        let bare = wzjs(&wzdir(
            "0100102.img",
            vec![
                wzdir("info", vec![int("level", 3)]),
                wzdir("stand", vec![leaf("0", WzjsValue::Canvas)]),
                wzdir("move", vec![leaf("0", WzjsValue::Canvas)]),
            ],
        ));
        let bare_sheet =
            crate::classic::wzss::testing::build("Mob/0100102.img", &[("move/0", r(1, 0))], &[]);
        for (path_id, payload) in [
            (39, bare),
            (40, bare_sheet),
            (38, linked),
            (36, mob),
            (37, mob_sheet),
            (30, map),
            (31, ui),
            (32, map_sheet),
            (33, ui_sheet),
            (34, obj),
            (35, obj_sheet),
        ] {
            objects.push(ObjSpec {
                path_id,
                class_id: 114,
                data: mono(&payload),
            });
        }
    }
    let file = serialized(&objects, false, &[]);
    let bytes = bundle(
        &[
            NodeSpec {
                name: "CAB-1",
                flags: 4,
                data: &file,
            },
            NodeSpec {
                name: "CAB-1.resource",
                flags: 0,
                data: &resource,
            },
        ],
        256,
        true,
        false,
    );
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join("spritesheet_kr.bundle"), &bytes)
}
