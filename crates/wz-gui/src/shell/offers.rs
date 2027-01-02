//! 대상에서 할 수 있는 일의 표: 이어 갈 일([`NEXTS`])과 저장([`SAVES`]).
//!
//! 새 일은 여기에 한 줄을 더한다. 할 수 있는 대상에만 나오고, 메뉴는 늘어나지 않는다.

use std::path::Path;

use serde_json::{json, Value};

use crate::app_ops::AppOps;
use crate::kinds::{self, Kind};
use crate::library::{Page, Subject};
use crate::patch::Mark;
use crate::tools::Screen;

/// 지금 보고 있는 대상에 대해 아는 것.
pub struct Asking<'a> {
    pub subject: &'a Subject,
    pub page: &'a Page,
    /// 견준 패치에서 바뀐 모양. 바뀌지 않았거나 견주지 않았으면 없다.
    pub mark: Option<Mark>,
}

/// 대상을 본 다음에 궁금해질 것. 누르면 `to` 화면이 답을 보여 준다.
pub struct Next {
    pub ask: &'static str,
    pub to: Screen,
    /// 누르면 무엇이 나오는지. 이 대상에 답이 없으면 `None`.
    pub answer: fn(&Asking<'_>) -> Option<String>,
}

pub static NEXTS: &[Next] = &[
    Next {
        ask: "어디에 나오지?",
        to: Screen::Stage,
        answer: |a| {
            let maps = a
                .page
                .links
                .iter()
                .find(|group| group.title == kinds::PLACES)?;
            let count = maps.subjects.len() + maps.more;
            (a.subject.kind.id == "mob").then(|| format!("맵 {count}곳, 무대에 그 자리를 보이기"))
        },
    },
    Next {
        ask: "둘러볼까?",
        to: Screen::Stage,
        answer: |a| {
            let map = a.subject.kind.id == "map" && a.page.path.is_some();
            map.then(|| "무대에서 맵 전체 보기".to_owned())
        },
    },
    Next {
        ask: "맵 위에서는 어떻게 보이지?",
        to: Screen::Stage,
        answer: |a| {
            let skill = a.subject.kind.id == "skill" && !a.page.clips.is_empty();
            skill.then(|| "무대의 맵에 이펙트 띄우기".to_owned())
        },
    },
    Next {
        ask: "입으면 어떨까?",
        to: Screen::Stage,
        answer: |a| {
            let gear = a.subject.kind.id == "eqp" && a.page.path.is_some();
            let slot = wz_avatar::item_id_to_slot(a.subject.id).filter(|_| gear);
            slot.map(|_| "캐릭터에 입혀 보기".to_owned())
        },
    },
    Next {
        ask: "이번에 뭐가 바뀌었지?",
        to: Screen::Patch,
        answer: |a| {
            a.mark
                .map(|mark| format!("{}, 이전과 나란히 보기", mark.name()))
        },
    },
    Next {
        ask: "이건 뭐지?",
        to: Screen::Book,
        answer: |a| {
            let found = a.page.path.is_some();
            found.then(|| "도감에서 모두 읽기".to_owned())
        },
    },
    Next {
        ask: "원본에는 어떻게 들어 있지?",
        to: Screen::Bench,
        answer: |a| {
            let found = a.page.path.is_some();
            found.then(|| "작업대에서 원본 마디 보기".to_owned())
        },
    },
];

/// 저장할 대상.
#[derive(Clone)]
pub struct Source {
    /// 저장할 파일 이름의 첫머리.
    pub name: String,
    /// 도감의 대상. 작업대에서 고른 마디면 없다.
    pub subject: Option<Subject>,
    /// 데이터 폴더가 아니라 이 파일에서 읽는다.
    pub file: Option<std::path::PathBuf>,
    /// 대상 마디의 가상 경로.
    pub path: String,
    /// 보고 있는 움직이는 그림의 가상 경로.
    pub clip: Option<String>,
    /// 작업대에서 고른 마디의 그림 한 장.
    pub still: Option<String>,
}

impl Source {
    fn kind(&self) -> Option<&'static Kind> {
        self.subject.as_ref().map(|s| s.kind)
    }
}

/// 저장 한 가지.
pub struct Save {
    pub name: &'static str,
    pub extension: &'static str,
    /// 파일 이름에 붙는 말. 같은 대상을 여러 가지로 저장해도 이름이 겹치지 않게 한다.
    pub suffix: &'static str,
    pub when: fn(&Source) -> bool,
    /// 파일 내용. 뒤 스레드에서 부른다.
    pub make: fn(&AppOps, &Path, &Source) -> Result<Vec<u8>, String>,
}

pub static SAVES: &[Save] = &[
    Save {
        name: "맵 그림 저장",
        extension: "png",
        suffix: "맵",
        when: |s| s.kind().is_some_and(|k| k.id == "map"),
        make: |ops, root, s| artifact(ops, "map.render", root, &s.path, json!({}), "/png"),
    },
    Save {
        name: "미니맵 저장",
        extension: "png",
        suffix: "미니맵",
        when: |s| s.kind().is_some_and(|k| k.id == "map"),
        make: |ops, root, s| match s.kind() {
            Some(kind) => crate::library::still_png(ops, root, kind, &s.path),
            None => Err("그림이 없어요.".into()),
        },
    },
    Save {
        name: "PNG로 저장",
        extension: "png",
        suffix: "",
        when: |s| {
            let thing = s.kind().is_some_and(|k| k.id != "map");
            thing || s.clip.is_some() || s.still.is_some()
        },
        make: |ops, root, s| match (s.clip.as_ref().or(s.still.as_ref()), s.kind()) {
            (Some(path), _) => ops.export_png(root, path).map_err(|err| err.message),
            (None, Some(kind)) => crate::library::still_png(ops, root, kind, &s.path),
            (None, None) => Err("그림이 없어요.".into()),
        },
    },
    Save {
        name: "GIF로 저장",
        extension: "gif",
        suffix: "",
        when: |s| s.clip.is_some(),
        make: |ops, root, s| clip(ops, root, s, "gif"),
    },
    Save {
        name: "APNG로 저장",
        extension: "png",
        suffix: "움직임",
        when: |s| s.clip.is_some(),
        make: |ops, root, s| clip(ops, root, s, "apng"),
    },
    Save {
        name: "설명창 그림 저장",
        extension: "png",
        suffix: "설명창",
        when: |s| s.kind().is_some_and(|k| k.window.is_some()),
        make: |ops, root, s| match s.kind() {
            Some(kind) => crate::library::window_png(ops, root, kind, &s.path),
            None => Err("설명창이 없어요.".into()),
        },
    },
    Save {
        name: "원본 마디를 XML로",
        extension: "xml",
        suffix: "",
        when: |_| true,
        make: |ops, root, s| artifact(ops, "node.export_xml", root, &s.path, json!({}), "/xml"),
    },
];

fn clip(ops: &AppOps, root: &Path, s: &Source, format: &str) -> Result<Vec<u8>, String> {
    let path = s.clip.as_deref().unwrap_or(&s.path);
    let more = json!({ "format": format });
    artifact(ops, "canvas.export_anim", root, path, more, "/animation")
}

fn artifact(
    ops: &AppOps,
    op: &str,
    root: &Path,
    path: &str,
    mut input: Value,
    at: &str,
) -> Result<Vec<u8>, String> {
    input["root"] = Value::from(root.to_string_lossy());
    input["path"] = Value::from(path);
    ops.call_with(op, &input, |out| {
        wz_app::read_artifact(out.pointer(at).unwrap_or(&Value::Null))
    })
    .map_err(|err| err.message)
}

/// 저장 대화상자에 처음 적어 둘 이름. 파일 이름에 못 쓰는 글자는 뺀다.
pub fn file_name(save: &Save, source: &Source) -> String {
    let mut parts = vec![source.name.clone()];
    if let Some(clip) = &source.clip {
        let action = clip.strip_prefix(source.path.as_str()).unwrap_or_default();
        parts.push(action.trim_matches('/').replace('/', "_"));
    }
    parts.push(save.suffix.to_owned());
    parts.retain(|p| !p.is_empty());
    let name: String = parts
        .join("_")
        .chars()
        .filter(|c| !c.is_control() && !r#"\/:*?"<>|"#.contains(*c))
        .collect();
    format!("{}.{}", name.trim(), save.extension)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source() -> (tempfile::TempDir, std::path::PathBuf, Source) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Data");
        corpus_builder::demo::write_data_root(&root, corpus_builder::demo::Edition::New).unwrap();
        let source = Source {
            name: "풀잎: 젤리?".into(),
            file: None,
            still: None,
            subject: Some(Subject {
                kind: kinds::find("mob").unwrap(),
                id: 100_100,
                name: "풀잎: 젤리?".into(),
                street: None,
                desc: None,
                full_path: "Mob.img/100100".into(),
                at: None,
            }),
            path: "Mob/0100100.img".into(),
            clip: Some("Mob/0100100.img/stand".into()),
        };
        (dir, root, source)
    }

    /// 표의 저장이 저마다 그 형식의 파일을 낸다(설명창은 게임 글꼴이 있어야 해서 뺀다).
    #[test]
    fn every_save_makes_its_format() {
        let (_dir, root, source) = source();
        let ops = AppOps::default();
        let heads: [(&str, &[u8]); 3] =
            [("png", b"\x89PNG"), ("gif", b"GIF89a"), ("xml", b"<?xml")];
        for save in SAVES {
            if save.suffix == "설명창" || !(save.when)(&source) {
                continue;
            }
            let bytes = (save.make)(&ops, &root, &source).expect(save.name);
            let head = heads.iter().find(|(ext, _)| *ext == save.extension);
            assert!(bytes.starts_with(head.unwrap().1), "{}", save.name);
        }
    }

    #[test]
    fn a_map_is_saved_as_a_picture() {
        let (_dir, root, mut source) = source();
        source.subject.as_mut().unwrap().kind = kinds::find("map").unwrap();
        source.path = "Map/Map/Map1/100000100.img".into();
        source.clip = None;
        let save = SAVES.iter().find(|s| (s.when)(&source)).unwrap();
        let png = (save.make)(&AppOps::default(), &root, &source).unwrap();
        let (w, h, _) = wz_image::decode_png_rgba8(&png).unwrap();
        assert!(w > 1000 && h > 500, "{w}x{h}");
    }

    #[test]
    fn file_names_differ_and_drop_bad_letters() {
        let (_dir, _root, source) = source();
        let mut names: Vec<String> = SAVES
            .iter()
            .filter(|s| (s.when)(&source))
            .map(|s| file_name(s, &source))
            .collect();
        assert_eq!(names[0], "풀잎 젤리_stand.png");
        let all = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all);
    }
}
