//! `item.tooltip_image`(#97)을 합성 데이터 루트로 확인한다.
//!
//! 게임 폰트는 게임 자산이라 저장소에 없다(ADR-0004). 폰트가 필요한 시험은 운영체제 기본 폰트를
//! `Etc/Etc_000.wz` 의 `Font.img/NotoSansMP-Medium` 에 담아 쓰고, 찾지 못하면 건너뛴다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::{json, Value};
use wz_app::{ArtifactPolicy, Engine, ErrorCode, OpContext, Registry};

fn cx() -> OpContext {
    OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(std::env::temp_dir()),
    )
}

fn call(engine: &Engine, op: &str, input: Value) -> Result<Value, wz_app::AppError> {
    Registry::builtin().dispatch(engine, op, input, &cx())
}

/// `String/String_000.wz`, `Item/Consume/Consume_000.wz`. `font` 가 있으면 `Etc/Etc_000.wz` 도.
fn data_root(dir: &Path, font: Option<&[u8]>) -> PathBuf {
    let data = dir.join("Data");
    std::fs::create_dir_all(data.join("String")).unwrap();
    std::fs::create_dir_all(data.join("Item").join("Consume")).unwrap();
    std::fs::write(
        data.join("String").join("String_000.wz"),
        corpus_builder::item_strings_pkg1(),
    )
    .unwrap();
    std::fs::write(
        data.join("Item").join("Consume").join("Consume_000.wz"),
        corpus_builder::item_tooltip_pkg1(),
    )
    .unwrap();
    std::fs::create_dir_all(data.join("Item").join("Pet")).unwrap();
    std::fs::write(
        data.join("Item").join("Pet").join("Pet_000.wz"),
        corpus_builder::pet_item_pkg1(),
    )
    .unwrap();
    if let Some(font) = font {
        std::fs::create_dir_all(data.join("Etc")).unwrap();
        std::fs::write(
            data.join("Etc").join("Etc_000.wz"),
            corpus_builder::font_etc_pkg1(font),
        )
        .unwrap();
    }
    data
}

/// 운영체제 기본 TrueType 폰트(Linux DejaVu, macOS·Windows Arial).
fn system_font() -> Option<Vec<u8>> {
    [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/Library/Fonts/Arial.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ]
    .into_iter()
    .find_map(|path| std::fs::read(path).ok())
}

#[test]
fn item_tooltip_image_without_game_font_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path(), None);
    let err = call(
        &Engine::default(),
        "item.tooltip_image",
        json!({ "root": root, "path": "Item/Consume/0200.img/02000000" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound, "{err:?}");
    assert!(err.message.contains("Font.img"), "{}", err.message);
}

#[test]
fn item_tooltip_image_rejects_non_item_paths() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path(), None);
    // 이미지, 아이템 안 속성, 아이템 안 숫자 이름 속성(`info/1`).
    for path in [
        "Item/Consume/0200.img",
        "Item/Consume/0200.img/02000000/info",
        "Item/Consume/0200.img/02000001/info/1",
    ] {
        let err = call(
            &Engine::default(),
            "item.tooltip_image",
            json!({ "root": root, "path": path }),
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{path}: {err:?}");
    }
}

/// `item` 에 `spec/cosmetic` 1002000 과 `info/lv` 3 을 더한 사본.
fn cosmetic_item(item: &wz_core::image::Node) -> wz_core::image::Node {
    use wz_core::image::{ImageValue, Node};
    fn push(node: &mut Node, child: Node) {
        match &mut node.value {
            Some(ImageValue::Property(p)) => std::sync::Arc::make_mut(p).children.push(child),
            _ => node.children.push(child),
        }
    }
    fn children(node: &mut Node) -> &mut Vec<Node> {
        match &mut node.value {
            Some(ImageValue::Property(p)) => &mut std::sync::Arc::make_mut(p).children,
            _ => &mut node.children,
        }
    }
    let leaf = |name: &str, value: i32| Node {
        name: name.into(),
        value: Some(ImageValue::Int(value)),
        ..Node::default()
    };
    let mut item = item.clone();
    let mut spec = Node::new("spec");
    spec.children.push(leaf("cosmetic", 1_002_000));
    push(&mut item, spec);
    let info = children(&mut item)
        .iter_mut()
        .find(|c| c.name.as_ref() == "info")
        .unwrap();
    push(info, leaf("lv", 3));
    item
}

#[test]
fn item_tooltip_text_follows_item_tooltip_render2() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path(), None);
    let item =
        wz_core::WzArchive::open(root.join("Item").join("Consume").join("Consume_000.wz")).unwrap();
    let tree = item.read_tree().unwrap();
    let image = item
        .parse_image_at(tree.root.entries[0].offset.unwrap())
        .unwrap();
    let strings = wz_core::WzArchive::open(root.join("String").join("String_000.wz")).unwrap();
    let (arena, sroot) = wz_db::Arena::from_archive(&strings);
    let mut linker = wz_db::StringLinker::new();
    assert!(linker.load_string_wz(&arena, sroot));

    let red = &image.object_children()[0];
    let text = wz_app::ops::item_tooltip_text(red, 2_000_000, &linker);
    assert_eq!(text.title, "Red Potion");
    assert_eq!(text.desc, "Recovers 50 HP.");
    assert_eq!(
        text.top_attributes,
        wz_db::item_attribute_lines(red, 2_000_000)
    );
    assert!(!text.top_attributes.is_empty());
    assert_eq!(
        text.bottom_attributes,
        vec![wz_db::trade_available_line(&wz_db::item_int_props(red)).unwrap()]
    );
    assert_eq!(
        text.expire_lines,
        vec!["2026년 1월 1일 09시 00분부터 사용가능"]
    );
    assert_eq!(
        text.no_revive_lines,
        vec!["#c생명의 물을 사용할 수 없습니다.#"]
    );

    // `ReplaceDescTags`: `#cosmetic_EULO#` 는 `spec/cosmetic` 장비 이름, `#t<ID>#` 는 이름.
    // `desc_leftalign` 은 아래 줄 맨 끝, `info/lv` 는 설명 앞 `[LV.n] `.
    let mut linker2 = linker.clone();
    let mut sr = linker2.string_item.get(&2_000_000).cloned().unwrap();
    sr.desc = Some("#cosmetic_EULO# 바꾼다. #t2000000#".into());
    sr.values
        .insert("desc_leftalign".into(), "- #t2000000# 1개".into());
    linker2.string_item.insert(2_000_000, sr);
    linker2.string_eqp.insert(
        1_002_000,
        wz_db::StringResult {
            name: "검은 모자".into(),
            ..Default::default()
        },
    );
    let with_cosmetic = wz_app::ops::item_tooltip_text(&cosmetic_item(red), 2_000_000, &linker2);
    assert_eq!(
        with_cosmetic.desc,
        format!(
            "[LV.3] {} 바꾼다. Red Potion",
            wz_db::cosmetic_eulo_text(Some("검은 모자"), 1_002_000)
        )
    );
    assert_eq!(
        with_cosmetic.bottom_attributes.last().map(String::as_str),
        Some("- Red Potion 1개")
    );

    // String 에 없는 아이템은 `(null)`, 501xxxx 는 ` (OFF)`.
    let plain = &image.object_children()[1];
    let none = wz_app::ops::item_tooltip_text(plain, 5_010_000, &linker);
    assert_eq!(none.title, "(null) (OFF)");
    assert!(none.no_revive_lines.is_empty());
    // 아래 줄 순서: 포인트 → 제작 가능 기간·횟수 → 캐시 태그 → 성향 경험치(`ItemTooltipRender2`).
    let cash = wz_db::cash_tag_lines(5_010_000, &wz_db::item_int_props(plain));
    assert!(!cash.is_empty());
    let mut expected = vec![
        "· 30 포인트".to_owned(),
        "( 제작 가능 기간 : 7일 )".to_owned(),
        "( 제작 가능 횟수 : 3회 )".to_owned(),
    ];
    expected.extend(cash);
    expected.push(
        "#c장착 시 1회에 한해 의지 5, 매력 20의 경험치를 얻을 수 있습니다.(일일제한, 최대치 초과 시 제외)#"
            .to_owned(),
    );
    expected.extend(wz_db::exp_restriction_lines(
        1,
        3,
        Some("같은 계정 안에서만 옮길 수 있습니다."),
    ));
    assert_eq!(expected.len(), 8);
    expected.push("< 사용 제한조건 >".to_owned());
    expected.push("· (null) 4레벨 이상".to_owned());
    assert_eq!(none.bottom_attributes, expected);

    // `reqSkill` 이 없으면 첫 레시피를 만 단위로 내린 스킬(2510000) 이름을 쓴다.
    let mut skilled = linker.clone();
    skilled.string_skill.insert(
        2_510_000,
        wz_db::StringResult {
            name: "장비제작".into(),
            ..Default::default()
        },
    );
    // `info/exp/minLev`·`maxLev` 로 중첩된 경험치 범위도 같은 줄이 된다.
    let nested = image
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "02000006")
        .unwrap();
    let nested_text = wz_app::ops::item_tooltip_text(nested, 2_000_006, &linker);
    assert_eq!(
        nested_text.bottom_attributes,
        wz_db::exp_restriction_lines(1, 3, None)
    );
    assert!(!nested_text.bottom_attributes.is_empty());

    let named = wz_app::ops::item_tooltip_text(plain, 5_010_000, &skilled);
    assert_eq!(
        named.bottom_attributes.last().map(String::as_str),
        Some("· 장비 제작 4레벨 이상")
    );
}

#[test]
fn item_tooltip_image_draws_the_icon_with_the_game_font() {
    let Some(font) = system_font() else {
        // 운영체제 기본 폰트가 없으면 건너뛴다(오류 경로는 위 시험이 본다).
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path(), Some(&font));
    let engine = Engine::default();
    let out = call(
        &engine,
        "item.tooltip_image",
        json!({ "root": root, "path": "Item/Consume/0200.img/02000000" }),
    )
    .unwrap();
    assert_eq!(out["path"], "Item/Consume/0200.img/02000000");
    assert_eq!(out["id"], "02000000");
    assert_eq!(out["width"], 300);
    assert_eq!(out["text"]["title"], "Red Potion");

    // 같은 문자열·아이콘(텍셀 그대로, origin (0,2))으로 직접 그린 것과 같다.
    let rendered = wz_app::ops::item_tooltip_image(
        &engine,
        &root,
        "Item/Consume/0200.img/02000000",
        "String",
        &cx(),
    )
    .unwrap();
    let text = &rendered.text;
    let texels = corpus_builder::outlink_texels(2, 2, 3);
    // ARGB8888(BGRA 바이트) → RGBA.
    let icon: Vec<u8> = texels
        .chunks(4)
        .flat_map(|p| [p[2], p[1], p[0], p[3]])
        .collect();
    let spec = wz_avatar::ItemTooltipSpec {
        title: &text.title,
        desc: &text.desc,
        top_attributes: &text.top_attributes,
        bottom_attributes: &text.bottom_attributes,
        expire_lines: &text.expire_lines,
        no_revive_lines: &text.no_revive_lines,
        icon: Some((2, 2, icon)),
        origin: (0, 2),
        req_level: text.req_level,
    };
    let (w, h, rgba) = wz_avatar::render_item_tooltip(&root, &spec).unwrap();
    assert_eq!((rendered.image.width, rendered.image.height), (w, h));
    assert_eq!(
        rendered.image.bytes,
        wz_image::encode_png_rgba8(w, h, &rgba)
    );
    assert_eq!(out["height"], h);

    // UOL 아이콘(`../../source/icon`)은 이미지 안에서 풀고 그 노드의 origin 을 쓴다.
    let uol = wz_app::ops::item_tooltip_image(
        &engine,
        &root,
        "Item/Consume/0200.img/02000002",
        "String",
        &cx(),
    )
    .unwrap();
    let texels = corpus_builder::outlink_texels(3, 1, 7);
    let icon: Vec<u8> = texels
        .chunks(4)
        .flat_map(|p| [p[2], p[1], p[0], p[3]])
        .collect();
    let text = &uol.text;
    let spec = wz_avatar::ItemTooltipSpec {
        title: &text.title,
        desc: &text.desc,
        top_attributes: &text.top_attributes,
        bottom_attributes: &text.bottom_attributes,
        expire_lines: &text.expire_lines,
        no_revive_lines: &text.no_revive_lines,
        icon: Some((3, 1, icon)),
        origin: (1, 1),
        req_level: text.req_level,
    };
    let (w, h, rgba) = wz_avatar::render_item_tooltip(&root, &spec).unwrap();
    assert_eq!(uol.image.bytes, wz_image::encode_png_rgba8(w, h, &rgba));

    // 아이템 노드 자체가 UOL(`02000003`)이거나 `info` 가 UOL(`02000004`)이면 풀어서 같은 줄과
    // 아이콘을 그린다(제목은 `String` 에 없어 `(null)`).
    let red = wz_app::ops::item_tooltip_image(
        &engine,
        &root,
        "Item/Consume/0200.img/02000000",
        "String",
        &cx(),
    )
    .unwrap();
    for id in ["02000003", "02000004"] {
        let alias = wz_app::ops::item_tooltip_image(
            &engine,
            &root,
            &format!("Item/Consume/0200.img/{id}"),
            "String",
            &cx(),
        )
        .unwrap();
        let (a, r) = (&alias.text, &red.text);
        assert_eq!(a.title, "(null)", "{id}");
        assert_eq!(
            (
                &a.top_attributes,
                &a.bottom_attributes,
                &a.expire_lines,
                &a.no_revive_lines
            ),
            (
                &r.top_attributes,
                &r.bottom_attributes,
                &r.expire_lines,
                &r.no_revive_lines
            ),
            "{id}"
        );
        let texels = corpus_builder::outlink_texels(2, 2, 3);
        let icon: Vec<u8> = texels
            .chunks(4)
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect();
        let spec = wz_avatar::ItemTooltipSpec {
            title: &a.title,
            desc: &a.desc,
            top_attributes: &a.top_attributes,
            bottom_attributes: &a.bottom_attributes,
            expire_lines: &a.expire_lines,
            no_revive_lines: &a.no_revive_lines,
            icon: Some((2, 2, icon)),
            origin: (0, 2),
            req_level: a.req_level,
        };
        let (w, h, rgba) = wz_avatar::render_item_tooltip(&root, &spec).unwrap();
        assert_eq!(
            alias.image.bytes,
            wz_image::encode_png_rgba8(w, h, &rgba),
            "{id}"
        );
    }

    // 아이콘이 없는 아이템도 그린다.
    let plain = call(
        &engine,
        "item.tooltip_image",
        json!({ "root": root, "path": "Item/Consume/0200.img/02000001" }),
    )
    .unwrap();
    assert_eq!(plain["width"], 300);
    assert_eq!(plain["text"]["req_level"], 30);

    // 요구 레벨(`info/reqLevel`)은 아이콘 오른쪽에 그리고 설명을 내린다.
    let req = wz_app::ops::item_tooltip_image(
        &engine,
        &root,
        "Item/Consume/0200.img/02000001",
        "String",
        &cx(),
    )
    .unwrap();
    let t = &req.text;
    let draw = |req_level| {
        let spec = wz_avatar::ItemTooltipSpec {
            title: &t.title,
            desc: &t.desc,
            top_attributes: &t.top_attributes,
            bottom_attributes: &t.bottom_attributes,
            expire_lines: &t.expire_lines,
            no_revive_lines: &t.no_revive_lines,
            icon: None,
            origin: (0, 0),
            req_level,
        };
        let (w, h, rgba) = wz_avatar::render_item_tooltip(&root, &spec).unwrap();
        wz_image::encode_png_rgba8(w, h, &rgba)
    };
    assert_eq!(req.image.bytes, draw(30));
    assert_ne!(req.image.bytes, draw(0));

    // 펫처럼 이미지 자체가 아이템이어도 그린다(`Item/Pet/5000000.img`).
    let pet =
        wz_app::ops::item_tooltip_image(&engine, &root, "Item/Pet/5000000.img", "String", &cx())
            .unwrap();
    assert_eq!(pet.id, "5000000");
    assert_eq!(pet.text.req_level, 10);
    let pet_texels = corpus_builder::outlink_texels(2, 2, 5);
    let pet_icon: Vec<u8> = pet_texels
        .chunks(4)
        .flat_map(|p| [p[2], p[1], p[0], p[3]])
        .collect();
    let pt = &pet.text;
    let spec = wz_avatar::ItemTooltipSpec {
        title: &pt.title,
        desc: &pt.desc,
        top_attributes: &pt.top_attributes,
        bottom_attributes: &pt.bottom_attributes,
        expire_lines: &pt.expire_lines,
        no_revive_lines: &pt.no_revive_lines,
        icon: Some((2, 2, pet_icon)),
        origin: (0, 2),
        req_level: 10,
    };
    let (w, h, rgba) = wz_avatar::render_item_tooltip(&root, &spec).unwrap();
    assert_eq!(pet.image.bytes, wz_image::encode_png_rgba8(w, h, &rgba));

    // 이름 끝에 공백이 있는 아이템: ID 는 공백을 지우고 읽고, 노드는 원래 이름으로 찾는다.
    let spaced = call(
        &engine,
        "item.tooltip_image",
        json!({ "root": root, "path": "Item/Consume/0200.img/02000005 " }),
    )
    .unwrap();
    assert_eq!(spaced["id"], "02000005 ");
}

/// `Character/_Canvas/_Canvas_000.wz`(몸·머리)와 `Character/Cap/_Canvas/_Canvas_000.wz`(모자).
fn avatar_root(dir: &Path) -> PathBuf {
    let data = dir.join("Data");
    let (body, cap) = corpus_builder::avatar_canvas_pkg1();
    for (rel, bytes) in [
        ("Character/_Canvas/_Canvas_000.wz", body),
        ("Character/Cap/_Canvas/_Canvas_000.wz", cap),
    ] {
        let path = data.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    data
}

#[test]
fn avatar_render_composes_the_loader_parts_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let root = avatar_root(dir.path());
    let engine = Engine::default();
    let out = call(
        &engine,
        "avatar.render",
        json!({ "root": root, "items": [{ "id": 1002000 }] }),
    )
    .unwrap();

    // GUI 아바타 패널과 같은 로더가 정한 파트를 그 순서·위치 그대로 겹친다.
    let loaded =
        wz_avatar::load_avatar_with_equipment(&root, 2000, &[("Cap".into(), 1002000)]).unwrap();
    let slots: Vec<&str> = loaded.parts.iter().map(|p| p.slot.as_str()).collect();
    assert!(
        slots.contains(&"body") && slots.contains(&"head"),
        "{slots:?}"
    );
    assert!(slots.iter().any(|s| s.starts_with("cap")), "{slots:?}");
    let ordered: Vec<&wz_avatar::AvatarPart> = wz_avatar::draw_order(&loaded.zmap, &loaded.parts)
        .into_iter()
        .map(|i| &loaded.parts[i])
        .collect();
    let parts: Vec<Value> = ordered
        .iter()
        .map(|p| {
            json!({ "slot": p.slot, "x": p.position.x, "y": p.position.y,
                "width": p.width, "height": p.height })
        })
        .collect();
    assert_eq!(out["parts"], Value::Array(parts));

    let sources: Vec<wz_avatar::LayerSource<'_>> = ordered
        .iter()
        .map(|p| wz_avatar::LayerSource {
            rgba: &p.rgba,
            width: p.width,
            height: p.height,
            pos: p.position,
            alpha: 255,
        })
        .collect();
    let mut composed = wz_avatar::compose(&sources).unwrap();
    // 반투명 픽셀이 있어야 straight alpha 변환을 시험한다.
    assert!(composed.rgba.chunks(4).any(|p| p[3] > 0 && p[3] < 255));
    wz_app::ops::unpremultiply(&mut composed.rgba);
    let (min, _, _) = wz_avatar::bounding_box(&sources).unwrap();
    assert_eq!(out["width"], composed.width);
    assert_eq!(out["height"], composed.height);
    assert_eq!(
        (out["origin_x"].clone(), out["origin_y"].clone()),
        (json!(min.x), json!(min.y))
    );
    let rendered = wz_app::ops::render_avatar(
        &serde_json::from_value(json!({ "root": root, "items": [{ "id": 1002000 }] })).unwrap(),
        &cx(),
    )
    .unwrap();
    assert_eq!(
        rendered.image.bytes,
        wz_image::encode_png_rgba8(composed.width, composed.height, &composed.rgba)
    );
}

#[test]
fn avatar_render_unpremultiplies_for_png() {
    // `compose` 는 RGB 에 알파가 곱해진 값을 낸다: 흰색 반투명은 회색이 된다.
    let mut px = vec![128u8, 128, 128, 128, 0, 0, 0, 0, 10, 20, 30, 255];
    wz_app::ops::unpremultiply(&mut px);
    assert_eq!(px, vec![255, 255, 255, 128, 0, 0, 0, 0, 10, 20, 30, 255]);
}

#[test]
fn avatar_render_frame_without_action_uses_stand1() {
    let dir = tempfile::tempdir().unwrap();
    let root = avatar_root(dir.path());
    let engine = Engine::default();
    let render = |input: Value| call(&engine, "avatar.render", input).unwrap();
    let default = render(json!({ "root": root }));
    let frame1 = render(json!({ "root": root, "frame": 1 }));
    let explicit = render(json!({ "root": root, "action": "stand1", "frame": 1 }));
    assert_eq!(frame1["parts"], explicit["parts"]);
    assert_eq!(frame1["png"], explicit["png"]);
    assert_ne!(frame1["parts"], default["parts"]);

    // 장비도 몸과 같은 프레임을 쓴다: 모자 `stand1/1` 은 4x3.
    let capped = render(json!({ "root": root, "action": "stand1", "frame": 1,
        "items": [{ "id": 1002000 }] }));
    let cap = capped["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["slot"].as_str().unwrap().starts_with("cap"))
        .unwrap();
    assert_eq!(
        (cap["width"].clone(), cap["height"].clone()),
        (json!(4), json!(3))
    );
}

#[test]
fn avatar_render_draws_in_zmap_order() {
    let dir = tempfile::tempdir().unwrap();
    let root = avatar_root(dir.path());
    let out = call(
        &Engine::default(),
        "avatar.render",
        json!({ "root": root, "items": [{ "id": 1002000 }] }),
    )
    .unwrap();
    // `Base/zmap.img` 가 없으면 원본 `DefaultZMap`: 앞쪽이 앞(모자 > 머리 > 몸)이라 몸부터 그린다.
    let slots: Vec<&str> = out["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["slot"].as_str().unwrap())
        .collect();
    let at = |prefix: &str| slots.iter().position(|s| s.starts_with(prefix)).unwrap();
    assert!(
        at("body") < at("head") && at("head") < at("cap"),
        "{slots:?}"
    );

    let zmap = wz_avatar::ZMap::new(vec!["front".into(), "back".into()]);
    let part = |z: Option<&str>, z_index: i32| wz_avatar::AvatarPart {
        z: z.map(str::to_owned),
        z_index,
        ..Default::default()
    };
    let parts = [
        part(Some("front"), 0),
        part(Some("back"), 0),
        part(None, 0),
        part(Some("unknown"), 0),
        part(None, -3),
    ];
    // 우선순위: front 0, back 1, 숫자 0 → -1, 모르는 문자열 → 2, 숫자 -3 → 2+3=5. 큰 것부터.
    assert_eq!(wz_avatar::draw_order(&zmap, &parts), vec![4, 3, 1, 0, 2]);
}

#[test]
fn avatar_render_errors() {
    let dir = tempfile::tempdir().unwrap();
    let root = avatar_root(dir.path());
    let engine = Engine::default();
    // ID 로 슬롯을 정하지 못하거나 모르는 슬롯.
    for items in [
        json!([{ "id": 9_999_999 }]),
        json!([{ "id": 1002000, "slot": "Nope" }]),
    ] {
        let err = call(
            &engine,
            "avatar.render",
            json!({ "root": root, "items": items }),
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{err:?}");
    }
    // 몸 이미지가 없는 피부, 없는 폴더.
    let err = call(
        &engine,
        "avatar.render",
        json!({ "root": root, "skin": 2001 }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound, "{err:?}");
    let err = call(
        &engine,
        "avatar.render",
        json!({ "root": dir.path().join("missing") }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound, "{err:?}");
}
