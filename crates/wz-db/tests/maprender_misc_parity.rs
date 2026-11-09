//! `SummonPreset.cs` / `MapEvent.cs` / `CommandParser.cs` / `SceneNode.cs` /
//! `FpsCounter.cs` / `Coroutine.cs` 의 순수 로직을 C# 하네스와 대조한다.
//!
//! C# 쪽은 `tools/csharp-worldmap mapmisc <cases> <out>` 이 만든 실제 실행
//! 결과다. `SummonPreset`/`MapEvent`/`CommandParser`/`SceneNode` 는 배포본
//! `WzComparerR2.MapRender.dll` 의 **실제 타입**을 호출하고, `FpsCounter`/
//! `CoroutineManager` 는 `Game`/internal 타입 때문에 본문을 옮긴 참조 구현이다
//! (`MapMiscHarness.cs` 참고).
//!
//! 입력 케이스는 `tests/fixtures/maprender_misc_cases.json`, 기대값은
//! `tests/fixtures/maprender_misc.json` 이다.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use serde_json::{json, Value};
use wz_db::command_parser::{
    split_command_line, ArgSpec, ArgType, CommandParser, ANI_SPECS, SKILL_SPECS, SUMMON_SPECS,
};
use wz_db::coroutine::{Commands, CoroutineScheduler, Frame, JobId, Step};
use wz_db::dotnet_text::{csharp_is_whitespace, int_try_parse};
use wz_db::fps_counter::FpsCounter;
use wz_db::map_event::{try_parse_map_event_type, MapEventType};
use wz_db::scene_node::SceneTree;
use wz_db::summon_preset::{
    all_presets, map_presets, referenced_mob_ids, resolve_preset_command, PresetCommand,
    SummonInfo, ALL_PRESETS, MAP_PRESETS,
};

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_str(&text).expect("valid json")
}

fn cases() -> Value {
    fixture("maprender_misc_cases.json")
}

fn expected() -> Value {
    fixture("maprender_misc.json")
}

// ── .NET 문자열/숫자 ─────────────────────────────────────────────────
#[test]
fn dotnet_text_matches_csharp() {
    let cases = cases();
    let expected = expected()["dotnet_text"].clone();

    let whitespace: Vec<Value> = expected["whitespace"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let cp = row["cp"].as_i64().unwrap();
            let ch = char::from_u32(cp as u32).unwrap();
            json!({ "cp": cp, "ws": csharp_is_whitespace(ch) })
        })
        .collect();
    assert_eq!(Value::Array(whitespace), expected["whitespace"]);

    let splits: Vec<Value> = cases["split_lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| {
            let text = line.as_str().unwrap();
            json!({ "text": text, "parts": split_command_line(text) })
        })
        .collect();
    assert_eq!(Value::Array(splits), expected["splits"]);

    let ints: Vec<Value> = cases["int_strings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let text = s.as_str().unwrap();
            let parsed = int_try_parse(text);
            json!({ "text": text, "ok": parsed.is_some(), "value": parsed.unwrap_or(0) })
        })
        .collect();
    assert_eq!(Value::Array(ints), expected["ints"]);
}

// ── MapEvent ────────────────────────────────────────────────────────
#[test]
fn map_event_type_matches_csharp_enum_try_parse() {
    let cases = cases();
    let expected = expected()["map_event"].clone();

    let rows: Vec<Value> = cases["map_event_types"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            let text = item.as_str();
            let parsed = text.and_then(try_parse_map_event_type);
            // `new MapEvent(...)` 는 실패 시 Unknown 으로 떨어진다.
            let event_type = parsed.unwrap_or(MapEventType::UNKNOWN);
            json!({
                "type": text,
                "try_parse": parsed.is_some(),
                "parsed_value": parsed.map(|value| value.value()),
                "event_type": event_type.value(),
                "event_type_name": event_type.name().map(str::to_string)
                    .unwrap_or_else(|| event_type.value().to_string()),
            })
        })
        .collect();
    assert_eq!(Value::Array(rows), expected);
}

// ── SummonPreset ────────────────────────────────────────────────────
fn summon_json(s: &SummonInfo) -> Value {
    json!({
        "mob_id": s.mob_id,
        "x": s.x,
        "y": s.y,
        "z0": s.z0,
        "z1": s.z1,
        "foothold": s.foothold,
        "flip": s.flip,
        "regen": s.regen,
    })
}

#[test]
fn summon_preset_tables_match_csharp() {
    let expected = expected()["summon_preset"].clone();

    let maps: Vec<Value> = MAP_PRESETS
        .iter()
        .map(|preset| json!({ "map_id": preset.map_id, "names": preset.names }))
        .collect();
    assert_eq!(Value::Array(maps), expected["maps"]);

    let presets: Vec<Value> = ALL_PRESETS
        .iter()
        .map(|preset| {
            json!({
                "name": preset.name,
                "summons": preset.summons.iter().map(summon_json).collect::<Vec<_>>(),
            })
        })
        .collect();
    assert_eq!(Value::Array(presets), expected["presets"]);
}

#[test]
fn summon_preset_command_matches_csharp() {
    let cases = cases();
    let expected = expected()["summon_preset"]["resolved"].clone();

    let rows: Vec<Value> = cases["summon_commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| {
            let map_id = case["map_id"].as_i64().unwrap() as i32;
            let arg = case["arg"].as_str().unwrap();
            let resolved = resolve_preset_command(map_id, arg);
            match resolved {
                PresetCommand::List(names) => json!({
                    "map_id": map_id, "arg": arg, "kind": "list",
                    "index": Value::Null, "names": names, "summons": Value::Null,
                }),
                PresetCommand::Apply { index, summons } => json!({
                    "map_id": map_id, "arg": arg, "kind": "apply",
                    "index": index, "names": Value::Null,
                    "summons": summons.iter().map(summon_json).collect::<Vec<_>>(),
                }),
                PresetCommand::InvalidIndex => json!({
                    "map_id": map_id, "arg": arg, "kind": "invalid_index",
                    "index": Value::Null, "names": Value::Null, "summons": Value::Null,
                }),
                PresetCommand::Usage => json!({
                    "map_id": map_id, "arg": arg, "kind": "usage",
                    "index": Value::Null, "names": Value::Null, "summons": Value::Null,
                }),
                PresetCommand::NoPreset => json!({
                    "map_id": map_id, "arg": arg, "kind": "no_preset",
                    "index": Value::Null, "names": Value::Null, "summons": Value::Null,
                }),
            }
        })
        .collect();
    assert_eq!(Value::Array(rows), expected);

    // 테이블 조회 헬퍼도 같은 값을 낸다 (하네스는 사전을 직접 읽는다).
    for map in cases["summon_commands"].as_array().unwrap() {
        let map_id = map["map_id"].as_i64().unwrap() as i32;
        assert_eq!(
            map_presets(map_id).is_some(),
            expected
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["map_id"].as_i64() == Some(map_id as i64))
                .map(|row| row["kind"] != "no_preset")
                .unwrap()
        );
    }
    for name in ALL_PRESETS.iter().map(|preset| preset.name) {
        assert!(all_presets(name).is_some());
    }
    assert_eq!(referenced_mob_ids().len(), 11);
}

// ── CommandParser ───────────────────────────────────────────────────
const CUSTOM_SPECS: &[ArgSpec] = &[
    ArgSpec {
        name: "Triple",
        arg_type: ArgType::Option,
        option_arg_count: 3,
        aliases: &["-t", "--triple"],
    },
    ArgSpec {
        name: "Pair",
        arg_type: ArgType::Option,
        option_arg_count: 2,
        aliases: &["-p"],
    },
    ArgSpec {
        name: "Flag",
        arg_type: ArgType::Flag,
        option_arg_count: 0,
        aliases: &["-z", "--pair-flag"],
    },
];

#[test]
fn command_parser_matches_csharp() {
    let cases = cases();
    let expected = expected()["command_parser"].clone();

    let rows: Vec<Value> = cases["command_lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| {
            let line = case["line"].as_str().unwrap();
            let spec_name = case["specs"].as_str().unwrap();
            let (specs, option_names): (&[ArgSpec], &[&str]) = match spec_name {
                "summon" => (SUMMON_SPECS, &["Flip", "Regen", "xRange"]),
                "skill" => (SKILL_SPECS, &["Flip", "Pos", "Range"]),
                "ani" => (ANI_SPECS, &["Flip", "Pos"]),
                "custom" => (CUSTOM_SPECS, &["Triple", "Pair", "Flag"]),
                other => panic!("unknown spec set {other}"),
            };

            let arguments = split_command_line(line);
            let parser = CommandParser::new(specs, &arguments);

            let options: Vec<Value> = option_names
                .iter()
                .map(|name| json!({ "name": name, "values": parser.option(name) }))
                .collect();

            let mut positionals = Vec::new();
            for index in 0..8 {
                match parser.positional(index) {
                    Some(value) => positionals.push(value.to_string()),
                    None => break,
                }
            }

            let mut unknown: Vec<String> = parser.unknown_flags().to_vec();
            unknown.sort_unstable();

            let flags: Vec<&str> = option_names
                .iter()
                .copied()
                .filter(|name| parser.has_flag(name))
                .collect();

            json!({
                "line": line,
                "specs": spec_name,
                "arguments": arguments,
                "command": parser.command(),
                "command_lower": parser.command_name(),
                "flags": flags,
                "options": options,
                "positionals": positionals,
                "unknown_flags": unknown,
            })
        })
        .collect();
    assert_eq!(Value::Array(rows), expected);
}

// ── SceneNode ───────────────────────────────────────────────────────
#[test]
fn scene_node_matches_csharp() {
    let expected = expected()["scene_node"].clone();

    let mut tree: SceneTree<&'static str> = SceneTree::new();
    let root = tree.new_node("root");
    let a = tree.new_node("a");
    let a1 = tree.new_node("a1");
    let b = tree.new_node("b");
    let c = tree.new_node("c");

    let tag = |tree: &SceneTree<&'static str>, id| *tree.value(id).unwrap();
    let parent_tag = |tree: &SceneTree<&'static str>, id| tree.parent(id).map(|p| tag(tree, p));
    let desc = |tree: &SceneTree<&'static str>, id| {
        tree.descendants(id)
            .iter()
            .map(|&node| tag(tree, node))
            .collect::<Vec<_>>()
            .join(",")
    };
    let children = |tree: &SceneTree<&'static str>, id| {
        tree.children(id)
            .iter()
            .map(|&node| tag(tree, node))
            .collect::<Vec<_>>()
            .join(",")
    };

    let mut events = Vec::new();
    events.push(json!({
        "op": "roots_parent",
        "value": [parent_tag(&tree, root), parent_tag(&tree, a)],
    }));

    tree.add_child(root, a).unwrap();
    tree.add_child(root, b).unwrap();
    tree.add_child(a, a1).unwrap();
    events.push(json!({ "op": "add", "parent": parent_tag(&tree, a), "desc": desc(&tree, root) }));
    events.push(json!({ "op": "children", "of": "root", "tags": children(&tree, root) }));

    let error = tree.add_child(b, a).unwrap_err().to_string();
    events.push(json!({ "op": "add_second_parent", "error": error }));

    tree.set_child(root, 1, c).unwrap();
    events.push(json!({
        "op": "set_child",
        "children": children(&tree, root),
        "b_parent_null": tree.parent(b).is_none(),
        "c_parent": parent_tag(&tree, c),
    }));

    let removed = tree.remove_child(root, 0).unwrap();
    events.push(json!({
        "op": "remove",
        "removed": tag(&tree, removed),
        "removed_parent_null": tree.parent(removed).is_none(),
        "removed_children": children(&tree, removed),
        "desc": desc(&tree, root),
    }));

    let d = tree.new_node("d");
    tree.add_children(root, &[a, b]).unwrap();
    tree.insert_child(root, 0, d).unwrap();
    events.push(json!({
        "op": "add_range_insert",
        "tags": children(&tree, root),
        "desc": desc(&tree, root),
    }));

    tree.clear_children(root).unwrap();
    events.push(json!({
        "op": "clear",
        "count": tree.children(root).len(),
        "a_parent_null": tree.parent(a).is_none(),
        "b_parent_null": tree.parent(b).is_none(),
        "d_parent_null": tree.parent(d).is_none(),
    }));

    let error = tree.remove_child(root, 0).map(|_| ()).unwrap_err();
    // C# `Collection<T>.RemoveAt` 는 `ArgumentOutOfRangeException` 을 던진다.
    // Rust 는 타입 있는 오류를 쓰므로, 파리티 비교에서만 C# 예외 이름으로 바꾼다.
    let error_name = match error {
        wz_db::scene_node::SceneTreeError::IndexOutOfBounds => "ArgumentOutOfRangeException",
        other => panic!("unexpected error {other}"),
    };
    events.push(json!({ "op": "remove_oob", "error": error_name }));

    assert_eq!(Value::Array(events), expected);
}

// ── FpsCounter ──────────────────────────────────────────────────────
#[test]
fn fps_counter_matches_csharp() {
    let cases = cases();
    let expected = expected()["fps"].clone();

    let rows: Vec<Value> = cases["fps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| {
            let mode = case["mode"].as_str().unwrap();
            let interval_ms = case["interval_ms"].as_i64().unwrap();
            let mut counter = FpsCounter::new();
            counter.set_use_stopwatch(mode == "stopwatch");
            counter.set_count_interval_millis(interval_ms);

            let updates: Vec<Value> = case["updates"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| {
                    counter.update(t["game"].as_i64().unwrap(), t["sw"].as_i64().unwrap());
                    json!({
                        "update_per_sec_bits": counter.update_per_sec().to_bits() as i64,
                        "update_count": counter.update_count(),
                    })
                })
                .collect();

            let draws: Vec<Value> = case["draws"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| {
                    counter.draw(t["game"].as_i64().unwrap(), t["sw"].as_i64().unwrap());
                    json!({
                        "draw_per_sec_bits": counter.draw_per_sec().to_bits() as i64,
                        "draw_count": counter.draw_count(),
                    })
                })
                .collect();

            json!({
                "mode": mode,
                "interval_ms": interval_ms,
                "updates": updates,
                "draws": draws,
            })
        })
        .collect();
    assert_eq!(Value::Array(rows), expected);
}

// ── Coroutine ───────────────────────────────────────────────────────
enum Act {
    Wait,
    Do(String),
    DoEnd(String),
    Push(Vec<Act>),
    Start(Vec<Act>),
    Stop(usize),
}

struct ScriptFrame {
    acts: VecDeque<Act>,
    log: Rc<RefCell<Vec<String>>>,
    started: Rc<RefCell<Vec<JobId>>>,
}

impl Frame for ScriptFrame {
    fn step(&mut self, cm: &mut Commands<'_>) -> Step {
        match self.acts.pop_front() {
            None => Step::Done,
            Some(Act::Wait) => Step::Wait,
            Some(Act::Do(label)) => {
                self.log.borrow_mut().push(label);
                Step::Wait
            }
            Some(Act::DoEnd(label)) => {
                self.log.borrow_mut().push(label);
                Step::Done
            }
            Some(Act::Push(acts)) => Step::Push(Box::new(ScriptFrame {
                acts: acts.into(),
                log: self.log.clone(),
                started: self.started.clone(),
            })),
            Some(Act::Start(acts)) => {
                let id = cm.start(ScriptFrame {
                    acts: acts.into(),
                    log: self.log.clone(),
                    started: self.started.clone(),
                });
                self.started.borrow_mut().push(id);
                Step::Wait
            }
            Some(Act::Stop(index)) => {
                let id = self.started.borrow()[index];
                cm.stop(id);
                Step::Wait
            }
        }
    }
}

fn parse_acts(script: &Value) -> Vec<Act> {
    script["steps"]
        .as_array()
        .unwrap_or_else(|| panic!("script steps"))
        .iter()
        .map(|step| match step["kind"].as_str().unwrap() {
            "wait" => Act::Wait,
            "do" => Act::Do(step["label"].as_str().unwrap().to_string()),
            "doend" => Act::DoEnd(step["label"].as_str().unwrap().to_string()),
            "push" => Act::Push(parse_acts(&step["script"])),
            "start" => Act::Start(parse_acts(&step["script"])),
            "stop" => Act::Stop(step["index"].as_u64().unwrap() as usize),
            other => panic!("unknown step {other}"),
        })
        .collect()
}

#[test]
fn coroutine_matches_csharp() {
    let cases = cases();
    let expected = expected()["coroutine"].clone();

    let rows: Vec<Value> = cases["coroutine"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| {
            let name = case["name"].as_str().unwrap();
            let updates = case["updates"].as_u64().unwrap() as usize;

            let log = Rc::new(RefCell::new(Vec::new()));
            let started = Rc::new(RefCell::new(Vec::new()));
            let mut scheduler = CoroutineScheduler::new();
            scheduler.start(ScriptFrame {
                acts: parse_acts(&case["script"]).into(),
                log: log.clone(),
                started: started.clone(),
            });

            let mut per_update = Vec::new();
            let mut lengths = Vec::new();
            for _ in 0..updates {
                log.borrow_mut().clear();
                scheduler.update();
                per_update.push(log.borrow().clone());
                lengths.push(scheduler.len());
            }

            json!({ "name": name, "per_update": per_update, "lengths": lengths })
        })
        .collect();
    assert_eq!(Value::Array(rows), expected);
}
