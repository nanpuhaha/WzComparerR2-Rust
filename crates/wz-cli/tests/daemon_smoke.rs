//! 데몬 차분(#60 `daemon-smoke`): 같은 `wz call` 을 `--daemon require` 와 `--daemon off` 로 돌려
//! 표준 출력과 종료 코드가 바이트 단위로 같은지 본다. CI 의 3 OS 테스트 잡에서 돈다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output};
use std::time::{Duration, Instant};

use serde_json::json;

struct Daemon {
    socket: String,
    child: Child,
}

impl Daemon {
    fn start(dir: &Path) -> Self {
        Self::start_with(dir, &[])
    }

    fn start_with(dir: &Path, extra: &[&str]) -> Self {
        Self::start_env(dir, extra, &[])
    }

    fn start_env(dir: &Path, extra: &[&str], envs: &[(&str, &Path)]) -> Self {
        // 테스트마다 따로 띄우도록 소켓 위치를 정한다.
        // 테스트가 동시에 돌므로 데몬마다 다른 파이프 이름을 쓴다(Windows 는 파이프가 기계 전체에 하나).
        let socket = if cfg!(windows) {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            format!(
                "wz-daemon-smoke-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            )
        } else {
            dir.join("sock").join("d.sock").display().to_string()
        };
        let child = Command::new(env!("CARGO_BIN_EXE_wz"))
            .args(["daemon", "run", "--idle-exit", "120"])
            .args(extra)
            .envs(envs.iter().map(|(k, v)| (*k, *v)))
            .env("WZ_DAEMON_SOCKET", &socket)
            .spawn()
            .unwrap();
        let daemon = Self { socket, child };
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if daemon.wz(&["daemon", "status"]).status.success() {
                return daemon;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("데몬이 20초 안에 뜨지 않았다");
    }

    fn wz(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_wz"))
            .args(args)
            .env("WZ_DAEMON_SOCKET", &self.socket)
            .env_remove("WZ_DAEMON")
            .output()
            .unwrap()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.wz(&["daemon", "stop"]);
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
    }
}

fn data_root(dir: &Path) -> PathBuf {
    let data = dir.join("Data");
    std::fs::create_dir_all(data.join("String")).unwrap();
    std::fs::create_dir_all(data.join("Item")).unwrap();
    std::fs::write(
        data.join("String").join("String_000.wz"),
        corpus_builder::strings_pkg1(),
    )
    .unwrap();
    std::fs::write(
        data.join("Item").join("Item_000.wz"),
        corpus_builder::props_pkg1(),
    )
    .unwrap();
    data
}

#[test]
fn daemon_and_in_process_outputs_are_identical() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let artifacts = dir.path().join("artifacts");
    let artifacts_arg = artifacts.display().to_string();
    let item = root.join("Item").join("Item_000.wz");
    let string = root.join("String").join("String_000.wz");
    let daemon = Daemon::start(dir.path());

    let cases = [
        ("archive.detect", json!({ "path": item })),
        ("node.list", json!({ "root": root })),
        (
            "node.list",
            json!({ "root": root, "path": "Item", "limit": 2 }),
        ),
        (
            "node.get",
            json!({ "root": root, "path": "Item/01000000.img", "depth": 2 }),
        ),
        ("node.search", json!({ "root": root, "name": "icon" })),
        (
            "string.lookup",
            json!({ "root": root, "name_contains": "a" }),
        ),
        (
            "canvas.export_png",
            json!({ "root": root, "path": "Item/canvas.img" }),
        ),
        (
            "archive.diff",
            json!({ "old": item, "new": string, "limit": 5 }),
        ),
        // 오류도 같은 JSON·종료 코드여야 한다.
        ("node.get", json!({ "root": root, "path": "Item/없음.img" })),
        (
            "canvas.export_png",
            json!({ "root": root, "path": "Item/01000000.img/info" }),
        ),
        ("nope.op", json!({})),
    ];
    for (op, input) in cases {
        let input = input.to_string();
        let off = daemon.wz(&[
            "--daemon",
            "off",
            "call",
            op,
            "--input",
            &input,
            "--artifact-dir",
            &artifacts_arg,
        ]);
        // 두 번 불러 데몬 캐시를 탄 결과도 본다.
        for round in 0..2 {
            let on = daemon.wz(&[
                "--daemon",
                "require",
                "call",
                op,
                "--input",
                &input,
                "--artifact-dir",
                &artifacts_arg,
            ]);
            assert_eq!(
                on.status.code(),
                off.status.code(),
                "{op} {input} (round {round}): 종료 코드가 다르다\nstderr: {}",
                String::from_utf8_lossy(&on.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&on.stdout),
                String::from_utf8_lossy(&off.stdout),
                "{op} {input} (round {round}): 출력이 다르다"
            );
        }
    }

    // 상대 경로는 클라이언트 작업 디렉터리 기준이다(데몬의 작업 디렉터리가 아니다).
    let relative = [
        ("archive.detect", json!({ "path": "Item/Item_000.wz" })),
        ("node.list", json!({ "root": ".", "path": "Item" })),
        (
            "archive.diff",
            json!({ "old": "Item/Item_000.wz", "new": "String/String_000.wz", "limit": 3 }),
        ),
    ];
    for (op, input) in relative {
        let input = input.to_string();
        let run = |mode: &str| {
            Command::new(env!("CARGO_BIN_EXE_wz"))
                .args(["--daemon", mode, "call", op, "--input", &input])
                .current_dir(&root)
                .env("WZ_DAEMON_SOCKET", &daemon.socket)
                .env("TMPDIR", dir.path())
                .output()
                .unwrap()
        };
        let (off, on) = (run("off"), run("require"));
        assert_eq!(
            on.status.code(),
            Some(0),
            "{op} {input}: {}",
            String::from_utf8_lossy(&on.stdout)
        );
        assert_eq!(
            on.stdout, off.stdout,
            "{op} {input}: 상대 경로 결과가 다르다"
        );
    }

    let status = daemon.wz(&["daemon", "status", "--json"]);
    let report: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(report["running"], true);
    assert!(
        report["stats"]["engine"]["archive_hits"].as_u64().unwrap() > 0,
        "{report}"
    );
}

#[test]
fn require_without_daemon_exits_4_and_auto_falls_back() {
    let dir = tempfile::tempdir().unwrap();
    let socket = if cfg!(windows) {
        format!("wz-daemon-absent-{}", std::process::id())
    } else {
        dir.path().join("none").join("d.sock").display().to_string()
    };
    let run = |mode: &str| {
        Command::new(env!("CARGO_BIN_EXE_wz"))
            .args(["--daemon", mode, "call", "engine.stats"])
            .env("WZ_DAEMON_SOCKET", &socket)
            .output()
            .unwrap()
    };
    let required = run("require");
    assert_eq!(required.status.code(), Some(4));
    assert!(required.stdout.is_empty());
    let auto = run("auto");
    assert_eq!(auto.status.code(), Some(0));
    assert!(auto.stderr.is_empty(), "데몬이 없을 때 auto 는 조용하다");
}

/// `wz daemon stop` 은 잠금이 풀린 뒤에 끝나므로 바로 이어서 다시 띄울 수 있다.
#[test]
fn stop_then_start_again() {
    let dir = tempfile::tempdir().unwrap();
    let first = Daemon::start(dir.path());
    let stop = first.wz(&["daemon", "stop"]);
    assert!(
        stop.status.success(),
        "{}",
        String::from_utf8_lossy(&stop.stderr)
    );
    drop(first);
    let second = Daemon::start(dir.path());
    assert!(second.wz(&["daemon", "status"]).status.success());
}

/// `wz mcp` 를 띄워 MCP 요청들을 보내고 id 가 있는 요청의 응답을 순서대로 모은다.
fn mcp_session(
    daemon: &Daemon,
    mode: &str,
    dir: &Path,
    calls: &[serde_json::Value],
) -> Vec<serde_json::Value> {
    common::mcp_stdio_session(&daemon.socket, mode, dir, calls)
}

/// `wz mcp` 도 데몬에 맡긴다(#60): `--daemon require` 의 도구 응답이 `off` 와 같고, 데몬 엔진이
/// 아카이브를 연다.
#[test]
fn mcp_relays_tool_calls_to_the_daemon() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let daemon = Daemon::start(dir.path());
    let call = |id: u64, name: &str, arguments: serde_json::Value| {
        json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": { "name": name, "arguments": arguments } })
    };
    // 상대 경로 root 도 데몬에 맞게 절대 경로로 바뀌어야 한다.
    let calls = [
        call(2, "wz_node_list", json!({ "root": "Data", "path": "Item" })),
        call(
            3,
            "wz_node_get",
            json!({ "root": "Data", "path": "Item/01000000.img", "depth": 2 }),
        ),
        call(4, "wz_node_list", json!({ "root": "Data", "path": "Nope" })),
    ];
    let relayed = mcp_session(&daemon, "require", dir.path(), &calls);
    let local = mcp_session(&daemon, "off", dir.path(), &calls);
    assert_eq!(relayed, local);
    assert_eq!(relayed[0]["result"]["isError"], false, "{}", relayed[0]);
    assert_eq!(relayed[2]["result"]["isError"], true);

    // 데몬 엔진이 아카이브를 열었다(require 세션의 호출이 데몬에서 돌았다).
    let stats = daemon.wz(&["--daemon", "require", "call", "engine.stats"]);
    assert!(stats.status.success());
    let stats: serde_json::Value = serde_json::from_slice(&stats.stdout).unwrap();
    assert!(
        stats["archive_misses"].as_u64().unwrap() >= 1,
        "데몬이 아카이브를 열지 않았다: {stats}"
    );
    let _ = root;
}

/// 데몬이 없는 소켓 위치에서 `wz` 를 부른다.
fn wz_without_daemon(dir: &Path, args: &[&str]) -> Output {
    let socket = if cfg!(windows) {
        format!("wz-daemon-absent-export-{}", std::process::id())
    } else {
        dir.join("none").join("d.sock").display().to_string()
    };
    Command::new(env!("CARGO_BIN_EXE_wz"))
        .args(args)
        .current_dir(dir)
        .env("WZ_DAEMON_SOCKET", &socket)
        .env_remove("WZ_DAEMON")
        .output()
        .unwrap()
}

/// `export-png` 는 `--daemon` 을 따른다(#195 의 Windows 확인): require 인데 데몬이 없으면 종료 코드 4,
/// auto 면 프로세스 안에서, 데몬이 있으면 데몬에서 돈다. 결과 PNG 는 어느 쪽이든 같다.
#[test]
fn export_png_follows_the_daemon_mode() {
    let dir = tempfile::tempdir().unwrap();
    data_root(dir.path());
    let export = |mode: &str, out: &str| {
        vec![
            "--daemon".to_owned(),
            mode.to_owned(),
            "export-png".to_owned(),
            "Data".to_owned(),
            "Item/canvas.img".to_owned(),
            "--out".to_owned(),
            out.to_owned(),
        ]
    };
    fn strs(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }

    let required = wz_without_daemon(dir.path(), &strs(&export("require", "req.png")));
    assert_eq!(required.status.code(), Some(4), "{required:?}");
    assert!(required.stdout.is_empty());
    assert!(!dir.path().join("req.png").exists());
    let auto = wz_without_daemon(dir.path(), &strs(&export("auto", "auto.png")));
    assert!(auto.status.success(), "{auto:?}");
    let local = std::fs::read(dir.path().join("auto.png")).unwrap();
    assert!(local.starts_with(b"\x89PNG"));

    let daemon = Daemon::start(dir.path());
    let run = |args: &[String]| {
        Command::new(env!("CARGO_BIN_EXE_wz"))
            .args(args)
            .current_dir(dir.path())
            .env("WZ_DAEMON_SOCKET", &daemon.socket)
            .env_remove("WZ_DAEMON")
            .output()
            .unwrap()
    };
    let misses = || {
        let out = daemon.wz(&["--daemon", "require", "call", "engine.stats"]);
        assert!(out.status.success());
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()["archive_misses"]
            .as_u64()
            .unwrap()
    };
    assert_eq!(misses(), 0, "새 데몬은 아직 아카이브를 열지 않았다");
    let relayed = run(&export("require", "daemon.png"));
    assert!(relayed.status.success(), "{relayed:?}");
    assert!(misses() >= 1, "export-png 가 데몬을 거치지 않았다");
    assert_eq!(std::fs::read(dir.path().join("daemon.png")).unwrap(), local);
    // 출력 문구도 프로세스 안 실행과 같다(파일 이름만 다름).
    let stdout = String::from_utf8(relayed.stdout).unwrap();
    let local_stdout = String::from_utf8(auto.stdout).unwrap();
    assert_eq!(
        stdout.replace("daemon.png", "X"),
        local_stdout.replace("auto.png", "X")
    );
}

fn write(path: PathBuf, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// `dir` 아래 모든 파일의 상대 경로와 바이트.
fn files(dir: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut found = std::collections::BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        for entry in std::fs::read_dir(&next).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                found.insert(path.strip_prefix(dir).unwrap().to_path_buf(), bytes);
            }
        }
    }
    found
}

/// 운영체제 기본 폰트(툴팁 그림용). 없으면 툴팁 그림은 두 길 모두 같은 오류로 끝난다.
fn system_font() -> Vec<u8> {
    [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/Library/Fonts/Arial.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ]
    .into_iter()
    .find_map(|path| std::fs::read(path).ok())
    .unwrap_or_default()
}

/// 아래 표의 명령이 쓰는 합성 데이터.
fn command_data(dir: &Path) {
    use wz_unity::sample::{write_sample, SampleSpec};
    data_root(dir);
    let (map, tile, obj, back) = corpus_builder::map_scene_pkg1();
    let (body, cap) = corpus_builder::avatar_canvas_pkg1();
    let mini = corpus_builder::minimap_pkg1();
    let (anim, anim_canvas) = corpus_builder::outlink_mob_pkg1();
    for (rel, bytes) in [
        (
            "Data/Character/Weapon/Weapon_000.wz",
            corpus_builder::props_pkg1(),
        ),
        ("Data/Effect/Effect_000.wz", corpus_builder::spine_pkg1()),
        ("Tip/Mob/Mob_000.wz", corpus_builder::models_pkg1()),
        (
            "Tip/Item/Consume/Consume_000.wz",
            corpus_builder::item_tooltip_pkg1(),
        ),
        (
            "Tip/String/String_000.wz",
            corpus_builder::world_strings_pkg1(),
        ),
        (
            "Tip/Etc/Etc_001.wz",
            corpus_builder::font_etc_pkg1(&system_font()),
        ),
        ("Scene/Map/Map/Map1/Map1_000.wz", map),
        ("Scene/Map/Tile/Tile_000.wz", tile),
        ("Scene/Map/Obj/Obj_000.wz", obj),
        ("Scene/Map/Back/Back_000.wz", back),
        ("Avatar/Character/_Canvas/_Canvas_000.wz", body),
        ("Avatar/Character/Cap/_Canvas/_Canvas_000.wz", cap),
        ("Mini/Map/Map/Map1/Map1_000.wz", mini.map),
        ("Mini/Map/Map_000.wz", mini.helper),
        ("Mini/UI/UI_000.wz", mini.ui),
        ("Mini/Npc/Npc_000.wz", mini.npc),
        ("Mini/Mob/Mob_000.wz", mini.mob),
        ("UI.wz", corpus_builder::chat_balloon_pkg1()),
        ("Overlay.wz", corpus_builder::overlay_pkg1()),
        ("Sound.wz", corpus_builder::sounds_pkg1()),
        // 같은 몬스터를 `Packs` 에 둔 데이터 루트.
        (
            "Packed/Packs/Mob_00000.ms",
            corpus_builder::ms_v2_pack_from_pkg1("Mob_00000.ms", "Mob", &anim).unwrap(),
        ),
        ("Packed/Mob/_Canvas/_Canvas_000.wz", anim_canvas.clone()),
        ("Anim/Mob/Mob_000.wz", anim),
        ("Anim/Mob/_Canvas/_Canvas_000.wz", anim_canvas),
        (
            "mob_scene.json",
            br##"{ "layers": [{ "path": "Mob/0100100.img/move" }] }"##.to_vec(),
        ),
        (
            "scene.json",
            br##"{ "layers": [{ "path": "Effect.img/anim" }], "background": "#ffffff" }"##.to_vec(),
        ),
        // 같은 장면을 필드 순서 배열로 쓴 것(층까지). 장면 파일은 이 모양도 읽는다.
        (
            "scene_array.json",
            br##"[[["Effect.img/anim"]], null, "#ffffff"]"##.to_vec(),
        ),
    ] {
        write(dir.join(rel), &bytes);
    }
    wz_unity::sample::write_classic_dir(&dir.join("Classic")).unwrap();
    write_sample(&dir.join("ClassicA"), &SampleSpec::default()).unwrap();
    let changed = SampleSpec {
        info: 9,
        ..SampleSpec::default()
    };
    write_sample(&dir.join("ClassicB"), &changed).unwrap();
}

/// 데몬으로 돌리는 기존 명령(#234)은 `require` 와 `off` 의 표준 출력·표준 오류·종료 코드·저장한 파일이
/// 같고, 실제로 데몬이 그 연산을 돌렸다(로그). `{out}` 은 실행마다 따로 만드는 폴더다.
#[test]
fn commands_relayed_to_the_daemon_match_in_process_runs() {
    const CASES: &[(&str, &str)] = &[
        ("archive.detect", "detect Data/Item/Item_000.wz"),
        ("archive.detect", "detect Data/Item/Item_000.wz --json"),
        ("archive.detect", "detect scene.json"),
        ("archive.detect", "detect 없음.wz"),
        ("archive.tree", "tree Data/Item/Item_000.wz --json"),
        ("archive.tree", "tree Data --json"),
        ("archive.tree", "tree Data/Item/Item_000.wz"),
        ("archive.tree", "tree Data/Item/Item_000.wz --shallow"),
        ("archive.tree", "tree Data"),
        ("canvas.export_png", "export-png Data Item/canvas.img --out {out}/a.png"),
        ("node.export_xml", "export-xml Data Item/01000000.img --out {out}/sub/a.xml"),
        ("canvas.export_anim", "export-anim Anim Mob/0100100.img/move --out {out}/a.gif"),
        ("canvas.export_anim", "export-anim Anim Mob/0100100.img/move --format index-gif --out {out}/a.gif"),
        ("canvas.export_anim", "export-anim Anim Mob/0100100.img/move --format apng --out {out}/a.png"),
        ("canvas.export_anim", "export-anim Anim Mob/0100100.img/move --format frames --out {out}/f"),
        ("canvas.export_anim", "export-anim Anim Mob/0100100.img/move --format frames --start-ms 100 --clip=-18,-26,-16,-24 --size 4x4 --background mosaic --out {out}/f"),
        ("canvas.export_anim", "export-anim Anim Mob/0100100.img/move --capture-ms 190 --background #00ff00 --out {out}/c.png"),
        ("canvas.export_anim", "export-anim Anim Mob/0100100.img/move --start-ms 900 --out {out}/a.gif"),
        ("canvas.export_anim", "export-anim Anim/Mob/Mob_000.wz 0100100 --node move --out {out}/a.gif"),
        ("canvas.export_anim", "export-anim Anim/Mob/Mob_000.wz nope --out {out}/a.gif"),
        ("canvas.export_anim", "export-anim Anim/Mob/Mob_000.wz 0100100 --node move --start-ms 900 --out {out}/a.gif"),
        ("canvas.export_anim", "export-anim Anim Mob/0100100.img/move --size 8193x4 --out {out}/a.gif"),
        ("node.export_xml", "export-xml Packed Mob/0100100.img --out {out}/m.xml"),
        ("canvas.export_png", "export-png Packed Mob/0100100.img/move/0 --out {out}/m.png"),
        ("canvas.export_anim", "export-anim Packed Mob/0100100.img/move --out {out}/m.gif"),
        ("anim.overlay", "overlay Packed mob_scene.json --out {out}/m.png"),
        ("node.query", "query Packed --name Mob --json"),
        ("sound.export", "sound Sound.wz Bgm/pcm --out {out}/s"),
        ("sound.export", "sound Sound.wz Bgm.img/pcm"),
        ("sound.export", "sound Sound.wz Bgm.img/nope"),
        // `.img` 를 뺀 이름과, 끝내 없는 이름.
        ("node.export_xml", "export-xml Data/Item/Item_000.wz canvas --include-png --out {out}/b.xml"),
        ("node.export_xml", "export-xml Data/Item/Item_000.wz nope --out {out}/c.xml"),
        ("item.tooltip_image", "item-tooltip-image Tip Item/Consume/0200.img/02000000 --out {out}/i.png --json"),
        ("item.tooltip_image", "item-tooltip-image Tip Item/Consume/0200.img/02000000 --out {out}/i.png"),
        ("tooltip.image", "tooltip-images --kind mob Tip Mob/8800000.img Mob/9999999.img --out {out}/t"),
        ("tooltip.image", "tooltip-images --kind mob Tip Mob/8800000.img Mob/9999999.img --out {out}/t --json"),
        ("avatar.render", "avatar-render Avatar --item 1002000 --out {out}/v.png"),
        ("avatar.render", "avatar-render Avatar --item 1002000:Cap --action stand1 --frame 1 --out {out}/v.png --json"),
        ("character.stats", "character Data --level 10 --eq 1000000 --eq 1999999"),
        ("character.stats", "character Data --level 10 --eq 1000000 --json"),
        ("character.stats", "character Data --version nope"),
        ("map.render", "map-render Scene Map/Map/Map1/100000000.img --out {out}/m.png"),
        ("map.render", "map-render Scene Map/Map/Map1/100000000.img --rect=-10,-10,30,30 --out {out}/m.png --json"),
        ("map.minimap", "map-minimap Mini Map/Map/Map1/100000000.img --out {out}/m.png"),
        ("map.minimap", "map-minimap Mini Map/Map/Map1/100000000.img --mirror --center=-50,0 --out {out}/m.png --json"),
        ("spine.info", "spine-info Data Effect/Spine.img/v4"),
        ("spine.info", "spine-info Data Effect/Spine.img/v4 --json"),
        ("spine.render", "spine-render Data Effect/Spine.img/v4/box.json --fps 10 --out {out}/s"),
        ("spine.render", "spine-render Data Effect/Spine.img/v4/box.json --fps 10 --out {out}/s --json"),
        ("chat_balloon.ring", "chat-balloon-ring UI.wz ChatBalloon.img/ring --out {out}/r.png"),
        ("chat_balloon.ring", "chat-balloon-ring UI.wz ChatBalloon.img/ring --format gif --out {out}/r.gif"),
        ("chat_balloon.ring", "chat-balloon-ring UI.wz ChatBalloon.img/broken --out {out}/r.png"),
        ("anim.overlay", "overlay Overlay.wz scene.json --out {out}/o.png"),
        ("anim.overlay", "overlay Overlay.wz scene.json --format gif --out {out}/o.gif"),
        ("anim.overlay", "overlay Overlay.wz scene_array.json --out {out}/o.png"),
        ("anim.overlay", "overlay Overlay.wz scene_array.json --format gif --out {out}/o.gif"),
        ("unity.info", "unity-info Classic"),
        ("unity.info", "unity-info Classic --json"),
        ("unity.list", "unity-ls Classic Character/00002000.img"),
        ("unity.list", "unity-ls Classic --json"),
        ("unity.image", "unity-image Classic Character/00002000.img/stand/0 --out {out}/u.png"),
        ("unity.image", "unity-image Classic Character/00002000.img/info --out {out}/u.png"),
        ("unity.sound", "unity-sound Classic Sound/Bgm00.img/GoPicnic --out {out}/u.ogg"),
        ("unity.compare", "unity-compare ClassicA ClassicB"),
        ("unity.compare", "unity-compare ClassicA ClassicB --pixels --json"),
        ("archive.diff", "diff Tip/Mob/Mob_000.wz Overlay.wz"),
        ("archive.diff", "diff Tip/Mob/Mob_000.wz Overlay.wz --json --png-comparison pixel"),
        ("archive.diff", "diff Tip/Mob/Mob_000.wz Overlay.wz --old-offset 1"),
        ("node.query", "query Tip"),
        ("node.query", "query Tip/Mob/Mob_000.wz --name 0100 --prop info --prop info/reqLevel>=1 --json"),
        ("node.query", "query 없음.wz"),
        ("archive.models", "mob-model Tip/Mob/Mob_000.wz"),
        ("archive.models", "npc-model Tip/Mob/Mob_000.wz --limit 1"),
        ("archive.models", "map-model Tip/Mob/Mob_000.wz --image 100000000.img"),
        ("archive.models", "skill-model Tip/Mob/Mob_000.wz"),
        ("archive.models", "items-model Tip/Mob/Mob_000.wz"),
        ("archive.models", "gear-model Tip/Mob/Mob_000.wz"),
        ("archive.models", "gear-model Tip/Mob/Mob_000.wz --image nope.img"),
        ("archive.models", "gear-model Tip/Mob/Mob_000.wz --limit 0"),
        ("archive.models", "gear-model Tip/Mob/Mob_000.wz --limit 0 --image nope.img"),
    ];
    let dir = tempfile::tempdir().unwrap();
    command_data(dir.path());
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut cases = CASES.to_vec();
    // 이름이 다른 링크로 연 단독 `.img` 는 준 이름이 이미지 이름이다(#240 리뷰).
    #[cfg(unix)]
    {
        write(dir.path().join("blob"), &corpus_builder::canvas_img_body());
        std::os::unix::fs::symlink("blob", dir.path().join("100000000.img")).unwrap();
        cases.push(("archive.models", "map-model 100000000.img"));
        cases.push((
            "archive.models",
            "map-model 100000000.img --image 100000000.img",
        ));
        cases.push(("archive.models", "map-model 100000000.img --image blob"));
    }
    let temp = dir.path().join("tmp");
    std::fs::create_dir_all(&temp).unwrap();
    let log = dir.path().join("wzd.log");
    let log_arg = log.display().to_string();
    let daemon = Daemon::start_with(dir.path(), &["--log-file", &log_arg]);
    let calls = |op: &str| {
        let text = std::fs::read_to_string(&log).unwrap();
        text.matches(&format!("op={op} ")).count()
    };
    let run = |mode: &str, line: &str| {
        let out = dir.path().join("out");
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_wz"))
            .args(["--daemon", mode])
            .args(line.replace("{out}", "out").split(' '))
            .current_dir(dir.path())
            .env("WZ_DAEMON_SOCKET", &daemon.socket)
            .env("TMPDIR", &temp)
            .env("TMP", &temp)
            .output()
            .unwrap();
        (output, files(&out))
    };
    // 진짜 ffmpeg 대신 받은 픽셀을 그대로 저장하는 스크립트.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let fake = dir.path().join("fake-ffmpeg");
        write(
            fake.clone(),
            b"#!/bin/sh\nfor last; do :; done\ncat > \"$last\"\n",
        );
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        cases.push((
            "canvas.export_anim",
            "export-anim Anim Mob/0100100.img/move --format ffmpeg --ffmpeg ./fake-ffmpeg --size 5x4 --out {out}/a.mp4",
        ));
    }
    for (op, line) in &cases {
        let (off, off_files) = run("off", line);
        let before = calls(op);
        let (on, on_files) = run("require", line);
        assert!(
            calls(op) > before,
            "{line}: 데몬이 {op} 를 돌리지 않았다\n{on:?}"
        );
        // 데몬에는 절대 경로를 보내므로 연산이 되돌려 주는 데이터 경로도 절대 경로다.
        // macOS 는 임시 폴더(`/var`)가 `/private/var` 링크라 작업 폴더가 푼 경로로 보인다.
        let roots = [
            dir.path().canonicalize().unwrap(),
            std::path::absolute(dir.path()).unwrap(),
        ];
        let plain = |bytes: &[u8]| {
            let mut text = String::from_utf8_lossy(bytes).into_owned();
            for root in &roots {
                let prefix = format!("{}{}", root.display(), std::path::MAIN_SEPARATOR);
                text = text
                    .replace(&prefix.replace('\\', "\\\\"), "")
                    .replace(&prefix, "");
            }
            text
        };
        assert_eq!(on.status.code(), off.status.code(), "{line}: {on:?}");
        assert_eq!(plain(&on.stdout), plain(&off.stdout), "{line}");
        assert_eq!(plain(&on.stderr), plain(&off.stderr), "{line}");
        assert!(on_files == off_files, "{line}: 저장한 파일이 다르다");
        if line.contains("{out}") && on.status.success() {
            assert!(!on_files.is_empty(), "{line}: 저장한 파일이 없다");
        }
    }
    // 배열 장면은 두 길에서 똑같이 실패하는 것이 아니라 객체 장면과 같은 그림이 된다.
    for mode in ["off", "require"] {
        for format in ["apng", "gif"] {
            let [object, array] = ["scene", "scene_array"].map(|scene| {
                let line =
                    format!("overlay Overlay.wz {scene}.json --format {format} --out {{out}}/o");
                let (output, files) = run(mode, &line);
                assert!(output.status.success(), "{mode}: {line}: {output:?}");
                files
            });
            assert!(object == array, "{mode} {format}: 저장한 파일이 다르다");
        }
    }
    // `Packs` 의 이미지도 두 길에서 똑같이 실패하는 것이 아니라 `Mob/Mob_000.wz` 와 같은 파일이 된다.
    for line in [
        "export-xml {root} Mob/0100100.img --out {out}/m.xml",
        "export-png {root} Mob/0100100.img/move/0 --out {out}/m.png",
        "export-anim {root} Mob/0100100.img/move --out {out}/m.gif",
        "overlay {root} mob_scene.json --out {out}/m.png",
    ] {
        for mode in ["off", "require"] {
            let [wz, packs] = ["Anim", "Packed"].map(|root| {
                let (output, files) = run(mode, &line.replace("{root}", root));
                assert!(output.status.success(), "{mode} {root}: {line}: {output:?}");
                files
            });
            assert!(!wz.is_empty() && wz == packs, "{mode}: {line}");
        }
    }
    let left: Vec<_> = std::fs::read_dir(&temp).unwrap().flatten().collect();
    assert!(left.is_empty(), "임시 산출물이 남았다: {left:?}");
}

/// 응답에 바로 넣지 못하는 큰 산출물(256 KiB 초과)도 같은 파일이 되고, 데몬이 쓴 임시 파일은 남지 않는다.
#[test]
fn large_artifacts_match_and_leave_no_temporary_files() {
    let dir = tempfile::tempdir().unwrap();
    // 압축되지 않는 400x400 그림(약 640 KB).
    let mut state = 1u32;
    let texels: Vec<u8> = (0..400 * 400 * 4)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8
        })
        .collect();
    let mut builder = corpus_builder::WzBuilder::new();
    let root = builder.root_property_begin();
    let format = corpus_builder::tex_format::ARGB8888;
    builder.canvas_plain("canvas", 400, 400, format, 0, 1, &texels);
    builder.root_property_end(root, 1);
    let body = builder.into_vec();
    write(
        dir.path().join("Big.wz"),
        &corpus_builder::pkg1_with_images(&[("big.img", &body)]),
    );
    let temp = dir.path().join("tmp");
    std::fs::create_dir_all(&temp).unwrap();
    let daemon = Daemon::start(dir.path());
    for (command, extra) in [
        ("export-png", &["--out"][..]),
        ("export-xml", &["--include-png", "--out"]),
    ] {
        let run = |mode: &str| {
            let out = dir.path().join(format!("{mode}.bin"));
            let output = Command::new(env!("CARGO_BIN_EXE_wz"))
                .args(["--daemon", mode, command, "Big.wz", "big.img"])
                .args(extra)
                .arg(&out)
                .current_dir(dir.path())
                .env("WZ_DAEMON_SOCKET", &daemon.socket)
                .env("TMPDIR", &temp)
                .env("TMP", &temp)
                .output()
                .unwrap();
            assert!(output.status.success(), "{command} {mode}: {output:?}");
            std::fs::read(out).unwrap()
        };
        let local = run("off");
        assert!(local.len() > 256 * 1024, "{command}: {}", local.len());
        assert!(run("require") == local, "{command}: 바이트가 다르다");
        let left: Vec<_> = std::fs::read_dir(&temp).unwrap().flatten().collect();
        assert!(left.is_empty(), "{command}: 임시 산출물이 남았다: {left:?}");
    }
}

/// 데몬의 캔버스 한도(4096px)를 넘지만 이 명령의 한도(8192px) 안이면 `auto` 는 까닭을 알리고 프로세스
/// 안에서 만들고, `require` 는 종료 코드 4. 잘못된 입력은 다시 돌리지 않는다.
#[test]
fn canvases_over_the_daemon_limit_run_in_process() {
    let dir = tempfile::tempdir().unwrap();
    let (main, canvas) = corpus_builder::outlink_mob_pkg1();
    write(dir.path().join("Mob/Mob_000.wz"), &main);
    write(dir.path().join("Mob/_Canvas/_Canvas_000.wz"), &canvas);
    let daemon = Daemon::start(dir.path());
    let run = |mode: &str, size: &str| {
        let out = dir.path().join(format!("{mode}.png"));
        let output = Command::new(env!("CARGO_BIN_EXE_wz"))
            .args(["--daemon", mode, "export-anim", ".", "Mob/0100100.img/move"])
            .args(["--format", "apng", "--size", size, "--out"])
            .arg(&out)
            .current_dir(dir.path())
            .env("WZ_DAEMON_SOCKET", &daemon.socket)
            .output()
            .unwrap();
        (output, std::fs::read(out).ok())
    };
    let (off, off_bytes) = run("off", "5000x4");
    assert!(off.status.success(), "{off:?}");
    let (auto, auto_bytes) = run("auto", "5000x4");
    assert!(auto.status.success(), "{auto:?}");
    assert!(
        String::from_utf8_lossy(&auto.stderr).contains("4096px"),
        "{auto:?}"
    );
    assert!(auto_bytes.is_some() && auto_bytes == off_bytes);
    let (required, bytes) = run("require", "5000x4");
    assert_eq!(required.status.code(), Some(4), "{required:?}");
    assert!(bytes.is_none());
    // 이 명령의 한도(8192px)까지 넘으면 잘못된 입력이다: 다시 돌리지 않고 `off` 와 같은 오류로 끝난다.
    for size in ["0x4", "8193x4", "4x8193"] {
        let (off, _) = run("off", size);
        for mode in ["auto", "require"] {
            let (bad, _) = run(mode, size);
            assert_eq!(bad.status.code(), Some(1), "{mode} {size}: {bad:?}");
            assert_eq!(bad.stderr, off.stderr, "{mode} {size}");
        }
    }
}

/// JSON 에 담지 못하는(UTF-8 이 아닌) 경로는 `auto` 가 까닭을 알리고 프로세스 안에서, `require` 는
/// 종료 코드 4. macOS·Windows 는 이런 이름을 만들 수 없어 Linux 에서만 본다.
#[cfg(target_os = "linux")]
#[test]
fn non_utf8_paths_stay_in_process() {
    use std::os::unix::ffi::OsStrExt as _;
    let dir = tempfile::tempdir().unwrap();
    let odd = std::ffi::OsStr::from_bytes(b"a\xff");
    let file = dir.path().join(odd);
    write(file.clone(), &corpus_builder::props_pkg1());
    // 인자는 평범한 상대 경로지만 작업 폴더 이름이 UTF-8 이 아니다.
    let folder = dir.path().join("sub").join(odd);
    write(folder.join("a.wz"), &corpus_builder::props_pkg1());
    let daemon = Daemon::start(dir.path());
    for (cwd, arg) in [(dir.path(), file.as_path()), (&folder, Path::new("a.wz"))] {
        let run = |mode: &str| {
            Command::new(env!("CARGO_BIN_EXE_wz"))
                .args(["--daemon", mode, "tree", "--json"])
                .arg(arg)
                .current_dir(cwd)
                .env("WZ_DAEMON_SOCKET", &daemon.socket)
                .output()
                .unwrap()
        };
        let (off, auto, require) = (run("off"), run("auto"), run("require"));
        assert!(off.status.success(), "{off:?}");
        assert_eq!(auto.stdout, off.stdout, "{auto:?}");
        assert!(String::from_utf8_lossy(&auto.stderr).contains("UTF-8"));
        assert_eq!(require.status.code(), Some(4), "{require:?}");
    }
}

/// 데몬이 없으면 `auto` 는 조용히 프로세스 안에서, `require` 는 아무것도 쓰지 않고 종료 코드 4.
#[test]
fn relayed_commands_without_a_daemon() {
    let dir = tempfile::tempdir().unwrap();
    data_root(dir.path());
    let export = |mode: &str| {
        let args = [
            "--daemon",
            mode,
            "export-xml",
            "Data",
            "Item/canvas.img",
            "--out",
            "a.xml",
        ];
        wz_without_daemon(dir.path(), &args)
    };
    let required = export("require");
    assert_eq!(required.status.code(), Some(4), "{required:?}");
    assert!(required.stdout.is_empty());
    assert!(!dir.path().join("a.xml").exists());
    let auto = export("auto");
    assert!(auto.status.success(), "{auto:?}");
    assert!(auto.stderr.is_empty(), "{auto:?}");
    assert!(dir.path().join("a.xml").exists());
}

/// 데몬을 거치지 않는 데이터 명령은 `--daemon require` 면(데몬이 떠 있어도) 돌지 않고 종료 코드 4.
/// `WZ_DAEMON=require` 도 같고, auto·off 와 관리 명령은 그대로 돈다.
#[test]
fn require_refuses_commands_that_never_use_the_daemon() {
    let dir = tempfile::tempdir().unwrap();
    data_root(dir.path());
    let daemon = Daemon::start(dir.path());
    let run = |args: &[&str], env: Option<&str>| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_wz"));
        cmd.args(args)
            .current_dir(dir.path())
            .env("WZ_DAEMON_SOCKET", &daemon.socket)
            .env_remove("WZ_DAEMON");
        if let Some(value) = env {
            cmd.env("WZ_DAEMON", value);
        }
        cmd.output().unwrap()
    };
    let levels = ["gear-levels", "Data/Item/Item_000.wz"];
    for (flag, env) in [(Some("require"), None), (None, Some("require"))] {
        let mut args: Vec<&str> = flag.map_or(Vec::new(), |f| vec!["--daemon", f]);
        args.extend(levels);
        let out = run(&args, env);
        assert_eq!(out.status.code(), Some(4), "{args:?} {env:?}: {out:?}");
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).contains("wz call"));
    }
    // 연산이 만들지 못하는 형식도 같다.
    for args in [
        &[
            "chat-balloon-ring",
            "Data",
            "a.img",
            "--format",
            "frames",
            "--out",
            "f",
        ][..],
        &[
            "overlay", "Data", "a.json", "--format", "frames", "--out", "f",
        ],
    ] {
        let out = run(&[&["--daemon", "require"], args].concat(), None);
        assert_eq!(out.status.code(), Some(4), "{args:?}: {out:?}");
    }
    for mode in ["auto", "off"] {
        let mut args = vec!["--daemon", mode];
        args.extend(levels);
        assert!(run(&args, None).status.success(), "{mode}");
    }
    for args in [
        &["--daemon", "require", "version"][..],
        &["--daemon", "require", "ops"],
        &["--daemon", "require", "daemon", "status"],
    ] {
        assert!(run(args, None).status.success(), "{args:?}");
    }
}

/// `--daemon require` 인데 데몬이 없으면 도구 호출이 오류 결과로 돌아온다(서버는 계속 돈다).
#[test]
fn mcp_require_without_daemon_reports_an_error() {
    let dir = tempfile::tempdir().unwrap();
    data_root(dir.path());
    let absent = Daemon {
        socket: if cfg!(windows) {
            format!("wz-mcp-absent-{}", std::process::id())
        } else {
            dir.path().join("none").join("d.sock").display().to_string()
        },
        child: Command::new(env!("CARGO_BIN_EXE_wz"))
            .arg("version")
            .spawn()
            .unwrap(),
    };
    let out = mcp_session(
        &absent,
        "require",
        dir.path(),
        &[json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "wz_node_list", "arguments": { "root": "Data" } } })],
    );
    assert_eq!(out[0]["result"]["isError"], true, "{}", out[0]);
    let text = out[0]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("데몬이 필요하다"), "{text}");
}

/// 유휴 해제(#60): 호출 뒤 연결이 없으면 데몬이 열린 WZ 파일을 닫는다. Windows 에서는 열린 파일을
/// 지울 수 없으므로, 지우기가 성공하는 것이 핸들을 놓았다는 증거다.
#[test]
fn idle_release_closes_archive_handles() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let daemon = Daemon::start_with(dir.path(), &["--idle-release", "1"]);
    check_idle_release(&daemon, &root);
}

/// `daemon.toml`(#60) 의 `idle_release_secs` 도 같은 효과다.
#[test]
fn daemon_toml_sets_idle_release() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let config = dir.path().join("daemon.toml");
    std::fs::write(&config, "idle_release_secs = 1\n").unwrap();
    let daemon = Daemon::start_env(dir.path(), &[], &[("WZ_DAEMON_CONFIG", &config)]);
    check_idle_release(&daemon, &root);
}

/// 틀린 설정 파일은 데몬을 띄우지 않고 무엇이 틀렸는지 알린다. `wz daemon config` 는 파일 값을 보여 준다.
#[test]
fn daemon_toml_errors_and_report() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("daemon.toml");
    std::fs::write(&config, "idle_release_secs = 7\nmax_open_archives = 3\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_wz"))
        .args(["daemon", "config", "--json"])
        .env("WZ_DAEMON_CONFIG", &config)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["effective"]["idle_release_secs"], 7);
    assert_eq!(report["effective"]["max_open_archives"], 3);
    assert_eq!(report["effective"]["file"], json!(config));

    std::fs::write(&config, "idle_exit = 5\n").unwrap();
    let socket = dir.path().join("sock").join("d.sock");
    let out = Command::new(env!("CARGO_BIN_EXE_wz"))
        .args(["daemon", "run"])
        .env("WZ_DAEMON_CONFIG", &config)
        .env(
            "WZ_DAEMON_SOCKET",
            if cfg!(windows) {
                std::ffi::OsString::from(format!("wz-bad-config-{}", std::process::id()))
            } else {
                socket.into_os_string()
            },
        )
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("idle_exit") && stderr.contains("daemon.toml"),
        "{stderr}"
    );

    // 가리킨 파일이 없으면 오류다(기본 위치와 달리 조용히 넘어가지 않는다).
    let out = Command::new(env!("CARGO_BIN_EXE_wz"))
        .args(["daemon", "config"])
        .env("WZ_DAEMON_CONFIG", dir.path().join("missing.toml"))
        .output()
        .unwrap();
    assert!(!out.status.success());
}

fn check_idle_release(daemon: &Daemon, root: &Path) {
    let out = daemon.wz(&[
        "--daemon",
        "require",
        "call",
        "node.list",
        "--input",
        &json!({ "root": root, "path": "Item" }).to_string(),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // `status` 도 연결이라 유휴 시계를 다시 맞춘다. 그래서 충분히 기다린 뒤 한 번씩만 본다.
    let mut stats = serde_json::Value::Null;
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(2500));
        let out = daemon.wz(&["daemon", "status", "--json"]);
        assert!(out.status.success());
        stats = serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()["stats"].clone();
        if stats["idle_releases"].as_u64().unwrap_or(0) >= 1 {
            break;
        }
    }
    assert!(stats["idle_releases"].as_u64().unwrap() >= 1, "{stats}");
    assert_eq!(stats["engine"]["open_archives"], 0, "{stats}");
    std::fs::remove_file(root.join("Item").join("Item_000.wz"))
        .expect("데몬이 놓은 WZ 파일을 지우지 못했다");
}

/// `--log-file`(#60): 시작·호출·실패·종료가 파일에 남고, `--log-level warn` 이면 실패만 남는다.
#[test]
fn log_file_records_calls_by_level() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let call = |daemon: &Daemon, path: &str| {
        daemon.wz(&[
            "--daemon",
            "require",
            "call",
            "node.list",
            "--input",
            &json!({ "root": root, "path": path }).to_string(),
        ])
    };

    let info_log = dir.path().join("logs").join("info.log");
    let info_arg = info_log.display().to_string();
    let daemon = Daemon::start_with(dir.path(), &["--log-file", &info_arg]);
    assert!(call(&daemon, "Item").status.success());
    assert!(!call(&daemon, "NoSuchPackage").status.success());
    drop(daemon);
    let text = std::fs::read_to_string(&info_log).unwrap();
    for needle in ["수신", "op=node.list", "호출 완료", "호출 실패", "종료"] {
        assert!(text.contains(needle), "{needle} 가 없다:\n{text}");
    }

    let warn_log = dir.path().join("warn.log");
    let warn_arg = warn_log.display().to_string();
    let daemon = Daemon::start_with(
        dir.path(),
        &["--log-file", &warn_arg, "--log-level", "warn"],
    );
    assert!(call(&daemon, "Item").status.success());
    assert!(!call(&daemon, "NoSuchPackage").status.success());
    drop(daemon);
    let text = std::fs::read_to_string(&warn_log).unwrap();
    assert!(text.contains("호출 실패"), "{text}");
    assert!(
        !text.contains("호출 완료") && !text.contains("수신"),
        "{text}"
    );
}

/// `wz daemon start` 는 `--log-file`·`--log-level` 을 띄운 데몬에 넘긴다.
#[test]
fn start_passes_log_settings() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let log = dir.path().join("start.log");
    let socket = if cfg!(windows) {
        format!("wz-daemon-start-log-{}", std::process::id())
    } else {
        dir.path().join("sock").join("d.sock").display().to_string()
    };
    let wz = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_wz"))
            .args(args)
            .env("WZ_DAEMON_SOCKET", &socket)
            .env_remove("WZ_DAEMON")
            .env_remove("WZ_DAEMON_CONFIG")
            .output()
            .unwrap()
    };
    // 출력을 파이프로 받는다(에이전트·스크립트처럼). Windows 에서 데몬이 `start` 의 파이프를
    // 물려받으면 데몬이 끝날 때(여기서는 60초 유휴 종료)까지 `output()` 이 돌아오지 않는다(#89).
    let begun = Instant::now();
    let out = wz(&[
        "daemon",
        "start",
        "--idle-exit",
        "60",
        "--log-level",
        "warn",
        "--log-file",
        &log.display().to_string(),
    ]);
    let took = begun.elapsed();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        took < Duration::from_secs(20),
        "`wz daemon start` 의 출력 파이프가 {took:?} 동안 닫히지 않았다(데몬이 물려받음)"
    );
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    // `start` 가 돌아온 뒤에도 데몬이 살아 있어야 한다.
    for round in 0..3 {
        let status = wz(&["daemon", "status", "--json"]);
        assert!(
            status.status.success(),
            "start 뒤 {round}번째 status 실패: {}\n로그: {:?}",
            String::from_utf8_lossy(&status.stderr),
            std::fs::read_to_string(&log).unwrap_or_default()
        );
        std::thread::sleep(Duration::from_millis(300));
    }
    let failed = wz(&[
        "--daemon",
        "require",
        "call",
        "node.list",
        "--input",
        &json!({ "root": root, "path": "NoSuchPackage" }).to_string(),
    ]);
    let stop = wz(&["daemon", "stop"]);
    assert!(stop.status.success());
    assert!(
        !failed.status.success(),
        "{}",
        String::from_utf8_lossy(&failed.stdout)
    );
    assert!(stdout.contains("start.log"), "{stdout}");
    let mut text = String::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        text = std::fs::read_to_string(&log).unwrap_or_default();
        if text.contains("호출 실패") {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(
        text.contains("호출 실패"),
        "로그: {text:?}\nstart: {stdout}\ncall stderr: {}",
        String::from_utf8_lossy(&failed.stderr)
    );
    assert!(!text.contains("수신"), "warn 이면 시작 줄은 없다:\n{text}");
}

/// 로그 파일을 아직 없는 소켓 폴더 안에 두어도 폴더가 사용자 전용으로 만들어져 데몬이 뜬다.
#[cfg(unix)]
#[test]
fn log_file_inside_the_socket_folder() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("sock").join("wzd.log");
    let arg = log.display().to_string();
    let daemon = Daemon::start_with(dir.path(), &["--log-file", &arg]);
    drop(daemon);
    assert!(std::fs::read_to_string(&log).unwrap().contains("수신"));
}
