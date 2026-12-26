//! 데이터 루트의 `Packs/*.ms` 를 `Mob/Mob_000.wz` 처럼 읽는지 합성 데이터로 확인한다.
//!
//! 같은 이미지를 WZ 배치와 팩 배치로 만들어 연산 결과가 같은지 본다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::{json, Value};
use wz_app::{AppError, ArtifactPolicy, Engine, EngineConfig, ErrorCode, OpContext, Registry};

fn cx() -> OpContext {
    OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(std::env::temp_dir()),
    )
}

fn call(engine: &Engine, op: &str, root: &Path, input: Value) -> Result<Value, AppError> {
    let mut input = input;
    input["root"] = json!(root);
    Registry::builtin().dispatch(engine, op, input, &cx())
}

fn write(root: &Path, rel: &str, bytes: &[u8]) -> PathBuf {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    path
}

fn pack(root: &Path, file: &str, dir: &str, pkg1: &[u8]) -> PathBuf {
    let bytes = corpus_builder::ms_v2_pack_from_pkg1(file, dir, pkg1).unwrap();
    write(root, &format!("Packs/{file}"), &bytes)
}

/// 두 배치가 함께 쓰는 나머지 데이터.
fn shared(root: &Path) {
    write(
        root,
        "String/String_000.wz",
        &corpus_builder::world_strings_pkg1(),
    );
    write(root, "Etc/Etc_000.wz", &corpus_builder::mob_location_pkg1());
    let font = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ]
    .into_iter()
    .find_map(|path| std::fs::read(path).ok());
    if let Some(font) = font {
        write(
            root,
            "Etc/Etc_001.wz",
            &corpus_builder::font_etc_pkg1(&font),
        );
    }
}

/// `(WZ 배치, 팩 배치)`. 게임 패치 뒤처럼 픽셀은 `Mob/_Canvas` 에 남고 `Mob`·`Skill` 이미지만 옮긴다.
fn both_layouts(dir: &Path) -> (PathBuf, PathBuf) {
    let (mob, canvas) = corpus_builder::outlink_mob_pkg1();
    let models = corpus_builder::models_pkg1();
    let (wz, packs) = (dir.join("Wz"), dir.join("Pack"));
    for root in [&wz, &packs] {
        shared(root);
        write(root, "Mob/_Canvas/_Canvas_000.wz", &canvas);
    }
    write(&wz, "Mob/Mob_000.wz", &mob);
    write(&wz, "Mob/Mob_001.wz", &models);
    write(&wz, "Skill/Skill_000.wz", &models);
    pack(&packs, "Mob_00000.ms", "Mob", &mob);
    pack(&packs, "Mob_00001.ms", "Mob", &models);
    pack(&packs, "Skill_00000.ms", "Skill", &models);
    (wz, packs)
}

#[test]
fn ops_give_the_same_result_for_packs_as_for_split_wz() {
    let dir = tempfile::tempdir().unwrap();
    let (wz, packs) = both_layouts(dir.path());
    let engine = Engine::default();
    let cases = [
        ("node.list", json!({ "path": "Mob" })),
        ("node.list", json!({ "path": "Skill/100.img/skill" })),
        ("node.get", json!({ "path": "Mob/8800000.img", "depth": 3 })),
        (
            "node.search",
            json!({ "path": "Mob", "name": "maxHP", "max_images": 50 }),
        ),
        (
            "node.query",
            json!({ "path": "Mob", "props": ["info/level>=10"] }),
        ),
        ("node.export_xml", json!({ "path": "Mob/0100100.img" })),
        (
            "canvas.export_png",
            json!({ "path": "Mob/0100100.img/move/0" }),
        ),
        (
            "canvas.export_anim",
            json!({ "path": "Mob/0100100.img/move" }),
        ),
        (
            "anim.overlay",
            json!({ "layers": [{ "path": "Mob/0100100.img/move" }] }),
        ),
        ("mob.model", json!({ "path": "Mob/8800000.img" })),
        ("mob.tooltip", json!({ "path": "Mob/8800000.img" })),
        ("skill.model", json!({ "path": "Skill/100.img" })),
        (
            "skill.tooltip",
            json!({ "path": "Skill/100.img/skill/1001003" }),
        ),
    ];
    let tooltips = [
        (
            "tooltip.image",
            json!({ "kind": "mob", "paths": ["Mob/8800000.img"] }),
        ),
        (
            "tooltip.image",
            json!({ "kind": "skill", "paths": ["Skill/100.img/skill/1001003"] }),
        ),
    ];
    let font = wz.join("Etc/Etc_001.wz").is_file();
    for (op, input) in cases
        .into_iter()
        .chain(tooltips.into_iter().filter(|_| font))
    {
        let run = |root: &Path| {
            let mut out = call(&engine, op, root, input.clone())
                .unwrap_or_else(|err| panic!("{op} {input} {}: {err:?}", root.display()));
            // 팩의 목록은 이름순이라 순서만 다르다.
            if let Some(children) = out["children"].as_array_mut() {
                children.sort_by_key(|c| c["name"].to_string());
            }
            out
        };
        let (want, got) = (run(&wz), run(&packs));
        assert_eq!(got, want, "{op} {input}");
        assert!(!got.to_string().contains("\"error\""), "{op}: {got}");
    }
}

#[test]
fn links_reach_a_folder_that_only_packs_have() {
    // `Mob` 폴더가 아예 없고 픽셀 팩도 `Packs` 에 있다. 팩 파일 하나를 루트로 열어도 찾는다.
    let dir = tempfile::tempdir().unwrap();
    let (wz, _) = both_layouts(dir.path());
    let (mob, canvas) = corpus_builder::outlink_mob_pkg1();
    let root = dir.path().join("Only");
    let main = pack(&root, "Mob_00000.ms", "Mob", &mob);
    pack(&root, "Mob_00001.ms", "Mob/_Canvas", &canvas);
    let engine = Engine::default();
    let input = json!({ "path": "Mob/0100100.img/move/0" });
    let want = call(&engine, "canvas.export_png", &wz, input.clone()).unwrap();
    assert_eq!(want["width"], 3);
    for root in [&root, &main] {
        let got = call(&engine, "canvas.export_png", root, input.clone()).unwrap();
        assert_eq!(got, want, "{}", root.display());
    }

    // 모델도 폴더 대신 팩으로 데이터 루트를 알아보고 `_outlink` 를 따라간다.
    let models = corpus_builder::models_pkg1();
    for root in [&wz, &root] {
        write(root, "Npc/Npc_000.wz", &models);
    }
    pack(&root, "Skill_00000.ms", "Skill", &models);
    let model = |root| {
        let input = json!({ "path": "Mob/0100100.img" });
        call(&engine, "mob.model", root, input).unwrap()
    };
    assert_eq!(model(&root), model(&wz));

    // 팩 파일 이름이 안의 폴더 이름과 달라도 트리를 보고 알아본다.
    let root = dir.path().join("Combined");
    write(&root, "Npc/Npc_000.wz", &models);
    write(&root, "Skill/Skill_000.wz", &models);
    pack(&root, "Combined_00000.ms", "Mob", &mob);
    pack(&root, "Combined_00001.ms", "Mob/_Canvas", &canvas);
    assert_eq!(model(&root), model(&wz));
}

#[test]
fn a_query_opens_only_the_packs_it_reads_images_from() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Data");
    let body = corpus_builder::canvas_img_body();
    for i in 0..4 {
        let name = format!("{i}.img");
        let images = corpus_builder::pkg1_with_images(&[(&name, &body)]);
        pack(&root, &format!("Mob_0000{i}.ms"), "Mob", &images);
    }
    let engine = Engine::default();
    // 트리만 데우고 핸들은 하나도 열지 않은 상태에서 본다.
    call(&engine, "node.list", &root, json!({ "path": "Mob" })).unwrap();
    assert_eq!(engine.stats().open_archives, 0);
    for (max_images, truncated) in [(1, true), (3, true), (4, false)] {
        let input = json!({ "path": "Mob", "props": ["caption=1"], "max_images": max_images });
        let before = engine.stats().archive_misses;
        let out = call(&engine, "node.query", &root, input).unwrap();
        assert_eq!(out["truncated"], truncated, "{max_images}: {out}");
        // 앞 바퀴에서 연 팩은 다시 열지 않는다.
        assert_eq!(engine.stats().open_archives, max_images);
        assert!(engine.stats().archive_misses - before <= max_images as u64);
    }
}

#[test]
fn packs_count_toward_the_open_archive_limit() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Data");
    let models = corpus_builder::models_pkg1();
    for folder in ["Mob", "Npc", "Skill"] {
        pack(&root, &format!("{folder}_00000.ms"), folder, &models);
    }
    write(&root, "Map/Map_000.wz", &models);
    let engine = Engine::new(EngineConfig {
        max_open_archives: 2,
    });
    // 두 번째 바퀴는 닫힌 팩을 다시 연다.
    for _ in 0..2 {
        for folder in ["Mob", "Npc", "Map", "Skill"] {
            let input = json!({ "path": format!("{folder}/8800000.img"), "depth": 1 });
            let out = call(&engine, "node.get", &root, input).unwrap();
            assert!(!out["node"]["children"].as_array().unwrap().is_empty());
            let open = engine.stats().open_archives;
            assert!(open <= 2, "{folder}: {open}");
        }
    }
    // 여러 팩의 이미지를 한 번에 읽는 연산도 끝난 뒤 상한 안이다.
    let found = call(
        &engine,
        "node.search",
        &root,
        json!({ "path": "", "name": "maxHP", "max_images": 50 }),
    )
    .unwrap();
    assert_ne!(found["hits"], json!([]));
    assert!(engine.stats().open_archives <= 2);
}

#[test]
fn a_pack_image_wins_over_the_wz_one() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Data");
    let body = corpus_builder::canvas_img_body();
    let old = |name| corpus_builder::pkg1_with_images(&[(name, &body)]);
    write(&root, "Mob/Mob_000.wz", &old("8800000.img"));
    // 뒤의 팩이 앞의 팩을 덮는다.
    pack(&root, "Mob_00000.ms", "Mob", &old("1002000.img"));
    let models = corpus_builder::models_pkg1();
    pack(&root, "Mob_00001.ms", "Mob", &models);
    let engine = Engine::default();
    let run = |op: &str, input: Value| call(&engine, op, &root, input).unwrap();
    for (path, want) in [
        ("Mob/8800000.img/info/level", 10),
        ("Mob/1002000.img/info/shop", 1),
    ] {
        let out = run("node.get", json!({ "path": path, "depth": 0 }));
        assert_eq!(out["node"]["value"], want, "{path}");
    }
    // 목록·검색·질의에도 덮인 이미지(`caption` 이 있다)가 나오지 않는다.
    let list = run("node.list", json!({ "path": "Mob" }));
    assert_eq!(list["total"], 6, "{list}");
    let found = run("node.search", json!({ "path": "Mob", "name": "caption" }));
    assert_eq!(found["hits"], json!([]));
    assert_eq!(found["images_scanned"], 6);
    let query = |prop: &str| run("node.query", json!({ "path": "Mob", "props": [prop] }));
    assert_eq!(query("caption=1")["results"], json!([]));
    assert_ne!(query("info/maxHP=150")["results"], json!([]));
}

#[test]
fn an_unreadable_pack_blocks_only_its_own_folder() {
    let dir = tempfile::tempdir().unwrap();
    let (_, root) = both_layouts(dir.path());
    write(&root, "Packs/Skill_00001.ms", b"not a pack");
    write(&root, "Packs/other.mn", b"not a pack");
    let engine = Engine::default();
    let get = |path: &str| call(&engine, "node.get", &root, json!({ "path": path }));
    get("Mob/8800000.img").unwrap();
    get("String/Mob.img").unwrap();
    // `Skill` 은 이미지가 빠졌을 수 있으니 없는 척하지 않고 알린다.
    let err = get("Skill/100.img").unwrap_err();
    assert_ne!(err.code, ErrorCode::NotFound);
    assert!(err.message.contains("Skill_00001.ms"), "{}", err.message);
    // 어느 폴더의 것인지 모르는 팩은 경로를 찾지 못했을 때 함께 적는다.
    let err = get("Nope/1.img").unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
    assert!(err.message.contains("other.mn"), "{}", err.message);
}

#[test]
fn a_folder_only_an_unreadable_pack_has_is_listed_and_not_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Data");
    pack(&root, "Mob_00000.ms", "Mob", &corpus_builder::models_pkg1());
    write(&root, "Packs/Skill_00000.ms", b"not a pack");
    let engine = Engine::default();
    let run = |op: &str, input: Value| call(&engine, op, &root, input);
    let list = run("node.list", json!({ "path": "" })).unwrap();
    assert!(list.to_string().contains("\"Skill\""), "{list}");
    // 루트 전체를 훑으면 빠진 채로 끝나지 않고 알린다. 다른 폴더만 보면 된다.
    for (op, mut input) in [
        ("node.search", json!({ "name": "maxHP" })),
        ("node.query", json!({ "props": ["info/maxHP=150"] })),
    ] {
        input["path"] = json!("");
        let err = run(op, input.clone()).unwrap_err();
        assert!(err.message.contains("Skill_00000.ms"), "{op}: {err:?}");
        input["path"] = json!("Mob");
        run(op, input).unwrap();
    }
}

/// 열 권한이 없는 팩도 그 폴더만 막는다. 관리자(root)는 권한을 무시하므로 건너뛴다.
#[cfg(unix)]
#[test]
fn a_pack_without_read_permission_blocks_only_its_own_folder() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let (_, root) = both_layouts(dir.path());
    let lock = |file: &Path| {
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o000)).unwrap();
        std::fs::File::open(file).is_err()
    };
    if !lock(&root.join("Packs/Skill_00000.ms")) {
        return;
    }
    let engine = Engine::default();
    let get = |path: &str| call(&engine, "node.get", &root, json!({ "path": path }));
    get("String/Mob.img").unwrap();
    get("Mob/8800000.img").unwrap();
    let err = get("Skill/100.img").unwrap_err();
    assert!(err.message.contains("Skill_00000.ms"), "{}", err.message);

    // 읽지 못한 팩만 있는 두 데이터 루트가 서로의 묶음을 쓰지 않는다.
    let models = corpus_builder::models_pkg1();
    let roots = ["Skill", "Mob"].map(|folder| {
        let root = dir.path().join(format!("Only{folder}"));
        write(&root, &format!("{folder}/{folder}_000.wz"), &models);
        assert!(lock(&pack(
            &root,
            &format!("{folder}_00000.ms"),
            folder,
            &models
        )));
        (root, folder)
    });
    for (root, folder) in &roots {
        let input = json!({ "path": format!("{folder}/100.img") });
        let err = call(&engine, "node.get", root, input).unwrap_err();
        let file = format!("{folder}_00000.ms");
        assert!(err.message.contains(&file), "{}", err.message);
    }
}

#[test]
fn packs_are_opened_once_and_again_after_a_patch() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Data");
    let models = corpus_builder::models_pkg1();
    pack(&root, "Mob_00000.ms", "Mob", &models);
    let engine = Engine::default();
    let get = |path: &str| call(&engine, "node.get", &root, json!({ "path": path }));
    get("Mob/8800000.img").unwrap();
    get("Mob/8800000.img").unwrap();
    let stats = engine.stats();
    // 트리를 읽을 때 한 번, 이미지를 읽을 핸들로 한 번 열었다.
    assert_eq!((stats.open_archives, stats.archive_misses), (1, 2));

    get("Skill/100.img").unwrap_err();
    pack(&root, "Skill_00000.ms", "Skill", &models);
    get("Skill/100.img").unwrap();
    assert_eq!(engine.stats().open_archives, 2);
    engine.close_all();
    assert_eq!(engine.stats().open_archives, 0);
}

/// Windows 는 열어 둔(매핑한) 팩을 덮어쓰지 못하게 막으므로 이 상황이 생기지 않는다.
#[cfg(unix)]
#[test]
fn a_pack_rewritten_with_the_same_size_and_time_is_opened_again() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Data");
    let image = |level: i32| {
        let mut b = corpus_builder::WzBuilder::new();
        let at = b.root_property_begin();
        b.value_int("level", level);
        b.root_property_end(at, 1);
        let name = format!("{level}.img");
        corpus_builder::pkg1_with_images(&[(&name, &b.into_vec())])
    };
    let file = pack(&root, "Mob_00000.ms", "Mob", &image(1));
    let before = std::fs::metadata(&file).unwrap();
    let engine = Engine::default();
    let get = |path: &str| call(&engine, "node.get", &root, json!({ "path": path }));
    get("Mob/1.img/level").unwrap();

    pack(&root, "Mob_00000.ms", "Mob", &image(2));
    let handle = std::fs::File::options().write(true).open(&file).unwrap();
    handle.set_modified(before.modified().unwrap()).unwrap();
    assert_eq!(handle.metadata().unwrap().len(), before.len());
    std::thread::sleep(std::time::Duration::from_millis(1100));
    get("Mob/2.img/level").unwrap();
    get("Mob/1.img/level").unwrap_err();

    // 트리만 읽고 핸들을 열기 전에 바뀌면 옛 오프셋으로 읽지 않고, 다음 호출은 새 트리를 본다.
    let engine = Engine::default();
    let get = |path: &str| call(&engine, "node.get", &root, json!({ "path": path }));
    get("Mob").unwrap();
    pack(&root, "Mob_00000.ms", "Mob", &image(3));
    let handle = std::fs::File::options().write(true).open(&file).unwrap();
    handle.set_modified(before.modified().unwrap()).unwrap();
    get("Mob/2.img/level").unwrap_err();
    get("Mob/3.img/level").unwrap();
}

#[test]
fn cancelled_while_opening_packs_is_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let (_, root) = both_layouts(dir.path());
    let engine = Engine::default();
    let cancelled = OpContext::new(
        Arc::new(AtomicBool::new(true)),
        ArtifactPolicy::new(std::env::temp_dir()),
    );
    let err = Registry::builtin()
        .dispatch(
            &engine,
            "node.get",
            json!({ "root": root, "path": "Mob" }),
            &cancelled,
        )
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    assert_eq!(engine.stats().open_archives, 0);
}

#[test]
fn data_root_lookup_prefers_the_pack_image_to_the_canvas_one() {
    use wz_avatar::WzLookup as _;
    let dir = tempfile::tempdir().unwrap();
    let (_, root) = both_layouts(dir.path());
    let lookup = wz_avatar::DataRootLookup::new(&root);
    // `stand` 는 본 이미지에만 있고, 픽셀은 `_outlink` 를 따라 같은 이름의 `_Canvas` 이미지에서 온다.
    assert!(lookup.find_node("Mob/0100100.img/stand").is_some());
    let png = lookup.find_png("Mob/0100100.img/move/0").unwrap();
    assert_eq!((png.width, png.height), (3, 2));
}
