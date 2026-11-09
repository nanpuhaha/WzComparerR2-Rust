//! `Frame` / `FrameAnimationData` / `MultiFrameAnimationData` 의
//! `CreateFromNode`(**loadTexture=false**)를 C# 참조 출력과 비교한다.
//!
//! C# 하네스: `tools/csharp-worldmap framedata <Data> frame_data_cases.json`.
//! 원본 `Frame.CreateFromNode` 는 `loadTexture=false` 면 `GraphicsDevice` 를
//! 쓰지 않지만, 메서드 본문의 `png.ToTexture` 호출 때문에 macOS에서 JIT 이
//! SharpDX 를 찾다 실패한다. 그래서 하네스는 원본 세 메서드 본문을 그대로
//! 옮기고 텍스처 생성만 제거한 참조 구현을 쓴다 (`FrameDataReference.cs`).
//!
//! 실제 데이터: Character body(`_outlink`), Mob 캔버스, Effect 멀티 애니메이션.
//! 1,000+ 프레임 + 260 애니메이션 프레임 + 459 멀티 프레임을 전 필드 비교한다.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use wz_core::WzArchive;
use wz_db::animation::{
    find_path_descending, ArenaFind, Frame, FrameAnimationData, FrameAnimationOptions,
    FrameAnimatorState, FrameRect, MultiFrameAnimationData,
};
use wz_db::{Arena, NodeId};

#[derive(Debug, Deserialize)]
struct Cases {
    roots: Vec<RootCase>,
    cases: Vec<Case>,
}

#[derive(Debug, Deserialize)]
struct RootCase {
    prefix: String,
    path: String,
}

#[derive(Debug, Deserialize)]
struct Case {
    kind: String,
    image: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    scan_all: bool,
}

#[derive(Debug, Deserialize)]
struct Row {
    kind: String,
    image: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    found: bool,
    frame: Option<FrameJson>,
    #[serde(default)]
    frames: Option<Vec<FrameJson>>,
    #[serde(default)]
    bound: Option<[i32; 4]>,
    #[serde(default)]
    timeline: Option<Vec<i32>>,
    #[serde(default)]
    length: Option<i32>,
    #[serde(default)]
    key_frames: Option<Vec<KeyFrameJson>>,
    #[serde(default)]
    animations: Option<Vec<AnimationJson>>,
    #[serde(default)]
    names: Option<Vec<String>>,
    #[serde(default)]
    count: Option<usize>,
}

#[derive(Debug, Deserialize, PartialEq)]
struct FrameJson {
    png: Option<PngJson>,
    page: i32,
    origin: [i32; 2],
    z: i32,
    delay: i32,
    a0: i32,
    a1: i32,
    blend: bool,
    lt: [i32; 2],
    rb: [i32; 2],
    rect: [i32; 4],
}

#[derive(Debug, Deserialize, PartialEq)]
struct PngJson {
    width: i32,
    height: i32,
    format: i32,
    scale: u8,
    pages: i32,
    unknown1: i32,
    data_len: u32,
}

#[derive(Debug, Deserialize, PartialEq)]
struct KeyFrameJson {
    length: i32,
    animated: bool,
}

#[derive(Debug, Deserialize)]
struct AnimationJson {
    name: String,
    bound: [i32; 4],
    frames: Vec<FrameJson>,
    timeline: Vec<i32>,
    length: i32,
}

fn load_cases() -> Cases {
    serde_json::from_str(include_str!("fixtures/frame_data_cases.json")).expect("cases")
}

fn load_rows() -> Vec<Row> {
    serde_json::from_str(include_str!("fixtures/frame_data_expected.json")).expect("expected")
}

fn data_root() -> Option<PathBuf> {
    std::env::var_os("WZ_DATA_ROOT").map(PathBuf::from)
}

fn mount(arena: &mut Arena, root: NodeId, prefix: &str, path: &Path) {
    let archive = WzArchive::open(path).expect("WZ open");
    let mut cur = root;
    for seg in prefix.split('/').filter(|s| !s.is_empty()) {
        cur = match arena.find_child(cur, seg) {
            Some(node) => node,
            None => arena.add_node(cur, seg, None),
        };
    }
    arena.ingest_archive_into(cur, &archive);
}

fn find_relative(arena: &Arena, root: NodeId, path: &str) -> Option<NodeId> {
    let mut cur = root;
    for seg in path.split('/').filter(|s| !s.is_empty()) {
        cur = arena.find_child(cur, seg)?;
        cur = arena.descend_image(cur);
    }
    Some(cur)
}

fn frame_json(
    arena: &Arena,
    node: NodeId,
    options: FrameAnimationOptions,
    find: &ArenaFind,
) -> Option<FrameJson> {
    let frame = Frame::create_from_node(arena, node, options, Some(find))?;
    Some(actual_frame_json(&frame))
}

fn actual_frame_json(frame: &Frame) -> FrameJson {
    let rect = frame.rectangle();
    FrameJson {
        png: frame.png.as_ref().map(|png| PngJson {
            width: png.width,
            height: png.height,
            format: png.format,
            scale: png.scale,
            pages: png.pages,
            unknown1: png.unknown1,
            data_len: png.data_len,
        }),
        page: frame.page,
        origin: [frame.origin.x, frame.origin.y],
        z: frame.z,
        delay: frame.delay,
        a0: frame.a0,
        a1: frame.a1,
        blend: frame.blend,
        lt: [frame.lt.x, frame.lt.y],
        rb: [frame.rb.x, frame.rb.y],
        rect: [rect.x, rect.y, rect.width, rect.height],
    }
}

fn rect_array(rect: FrameRect) -> [i32; 4] {
    [rect.x, rect.y, rect.width, rect.height]
}

fn timeline(frames: &[Frame]) -> Vec<i32> {
    let delays: Vec<i32> = frames.iter().map(|f| f.delay).collect();
    wz_db::common_controls::create_timeline(&delays)
}

#[test]
fn frame_data_matches_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let cases = load_cases();
    let rows = load_rows();

    // WZ 파일이 없으면 조용히 건너뛴다 (다른 실데이터 테스트와 같은 규칙).
    for r in &cases.roots {
        if !root.join(&r.path).exists() {
            eprintln!("skip: {} 없음", r.path);
            return;
        }
    }

    let mut arena = Arena::with_root("");
    let arena_root = arena.root();
    // C# `FindImage`/`FindNode` 는 fixture 의 root 순서대로 **첫** 매치를 고른다.
    // arena 의 `find_child` 는 마지막 자식을 고르므로, 같은 prefix 아래 중복
    // 이미지 이름(Effect_000/Effect_001)이 첫 root 를 가리키도록 역순으로
    // 마운트한다.
    for r in cases.roots.iter().rev() {
        mount(&mut arena, arena_root, &r.prefix, &root.join(&r.path));
    }
    let find = ArenaFind {
        arena: &arena,
        root: arena_root,
    };

    let mut checked_frames = 0usize;
    let mut checked_anime_frames = 0usize;
    let mut checked_multi_frames = 0usize;

    for row in &rows {
        let image_root = find_path_descending(&arena, arena_root, &row.image)
            .unwrap_or_else(|| panic!("이미지 없음: {}", row.image));
        let node = find_relative(&arena, image_root, &row.path);
        let ctx = format!("{} {} {}", row.kind, row.image, row.path);
        assert_eq!(node.is_some(), row.found, "{ctx} found");

        match row.kind.as_str() {
            "frame" => {
                let actual = node
                    .and_then(|n| frame_json(&arena, n, FrameAnimationOptions::default(), &find));
                assert_eq!(actual, row.frame, "{ctx}");
                checked_frames += 1;
            }
            "frames" => {
                // `frames` 행의 scan_all 은 expected 에 없다. 같은 (image,path)
                // 입력 케이스에서 가져온다.
                let scan_all = cases
                    .cases
                    .iter()
                    .find(|c| c.kind == "frames" && c.image == row.image && c.path == row.path)
                    .map(|c| c.scan_all)
                    .unwrap_or(false);
                let options = FrameAnimationOptions {
                    scan_all_children_frames: scan_all,
                    read_blend: false,
                };
                let actual = node.and_then(|n| {
                    FrameAnimationData::create_from_node(&arena, n, options, Some(&find))
                });
                match (&actual, &row.frames) {
                    (None, None) => {}
                    (Some(anime), Some(frames)) => {
                        assert_eq!(Some(anime.frames.len()), row.count, "{ctx} count");
                        let actual_frames: Vec<FrameJson> =
                            anime.frames.iter().map(actual_frame_json).collect();
                        assert_eq!(actual_frames, *frames, "{ctx} frames");
                        assert_eq!(
                            rect_array(anime.get_bound()),
                            row.bound.expect("bound"),
                            "{ctx} bound"
                        );
                        let tl = timeline(&anime.frames);
                        let length = *tl.last().unwrap_or(&0);
                        assert_eq!(Some(tl), row.timeline, "{ctx} timeline");
                        assert_eq!(row.length, Some(length), "{ctx} length");
                        let keys: Vec<KeyFrameJson> = FrameAnimatorState::key_frames(&anime.frames)
                            .into_iter()
                            .map(|(length, animated)| KeyFrameJson { length, animated })
                            .collect();
                        assert_eq!(Some(keys), row.key_frames, "{ctx} key frames");
                        checked_anime_frames += anime.frames.len();
                    }
                    _ => panic!(
                        "{ctx}: 실제 {:?}, 기대 {:?}",
                        actual.is_some(),
                        row.frames.is_some()
                    ),
                }
            }
            "multi" => {
                let actual = node.and_then(|n| {
                    MultiFrameAnimationData::create_from_node(
                        &arena,
                        n,
                        FrameAnimationOptions::default(),
                        Some(&find),
                    )
                });
                let expected = row.animations.as_ref().expect("animations");
                let actual = actual.expect("multi data");
                assert_eq!(actual.len(), expected.len(), "{ctx} count");
                for want in expected {
                    let frames = actual.get(&want.name).expect("animation name");
                    let actual_frames: Vec<FrameJson> =
                        frames.iter().map(actual_frame_json).collect();
                    assert_eq!(actual_frames, want.frames, "{ctx}/{} frames", want.name);
                    assert_eq!(
                        rect_array(actual.get_bound(&want.name)),
                        want.bound,
                        "{ctx}/{} bound",
                        want.name
                    );
                    assert_eq!(
                        timeline(frames),
                        want.timeline,
                        "{ctx}/{} timeline",
                        want.name
                    );
                    assert_eq!(
                        want.length,
                        *timeline(frames).last().unwrap_or(&0),
                        "{ctx}/{} length",
                        want.name
                    );
                    checked_multi_frames += frames.len();
                }
                assert_eq!(Some(actual.len()), row.count, "{ctx} count");
            }
            "multilist" => {
                let actual = node.and_then(|n| {
                    MultiFrameAnimationData::create_list_from_node(&arena, n, Some(&find))
                });
                assert_eq!(actual, row.names, "{ctx} names");
            }
            other => panic!("알 수 없는 kind: {other}"),
        }
    }

    assert!(checked_frames >= 500, "frame 케이스 부족: {checked_frames}");
    assert!(
        checked_anime_frames >= 100,
        "애니메이션 프레임 부족: {checked_anime_frames}"
    );
    assert!(
        checked_multi_frames >= 100,
        "멀티 프레임 부족: {checked_multi_frames}"
    );
    eprintln!("frame={checked_frames} anime={checked_anime_frames} multi={checked_multi_frames}");
}
