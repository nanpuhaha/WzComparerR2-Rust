//! 패치 읽기: 이전 폴더와 견줘 바뀐 것을 종류별로 늘어놓고, 하나를 골라 앞뒤를 나란히 본다.

use wz_diff::DiffType;

use super::{book, offers, parts, theme, Folder, Go, Shell};
use crate::desk::Desk;
use crate::kinds::KINDS;
use crate::library::{ArtState, Library, Subject};
use crate::patch::{self, Mark, Patch, Row};
use crate::tools::Screen;

/// 바뀐 값을 한 번에 보이는 수.
const VALUES_SHOWN: usize = 200;

const MARKS: [Mark; 4] = [Mark::Added, Mark::Changed, Mark::Redrawn, Mark::Removed];

pub fn show(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk) {
    if let Some(tool) = shell.open_in(Screen::Patch) {
        parts::tool_page(ui, shell, desk, tool, "패치 읽기");
        return;
    }
    let root = shell.library.root().map(std::path::Path::to_path_buf);
    let (Some(root), Some(_)) = (root, shell.patch.old.root()) else {
        folders(ui, shell);
        return;
    };
    shell.patch.compare(ui.ctx(), &desk.state.ops, &root);
    let Some(subject) = shell.look.subject.clone() else {
        list(ui, shell);
        return;
    };
    let row = shell.patch.find(subject.key()).cloned();
    ui.horizontal(|ui| {
        if ui.button("◀ 바뀐 것 모두").clicked() {
            shell.go = Some(Go::List);
        }
        if row.is_some() {
            steps(ui, shell, &subject);
        }
    });
    ui.add_space(2.0);
    let Some(row) = row else {
        ui.heading(&subject.name);
        if shell.patch.reading.is_some() {
            reading(ui, shell);
        } else {
            ui.label(absent(&shell.patch));
            unread(ui, &shell.patch.unread);
        }
        return;
    };
    egui::ScrollArea::vertical()
        .id_salt(("change", subject.key()))
        .auto_shrink([false, false])
        .show(ui, |ui| change(ui, shell, &row));
}

/// 바뀐 것에 없는 대상에게 하는 말. 다 견주지 못했으면 같다고 하지 않는다.
fn absent(patch: &Patch) -> &'static str {
    if patch.broken {
        "견주다가 멈춰서, 바뀌었는지 알 수 없어요. 목록의 \"더 보기\"에서 다시 견줄 수 있어요."
    } else if !patch.unread.is_empty() {
        "바뀐 것에는 없지만, 읽지 못한 파일이 있어서 이것도 견주었는지는 알 수 없어요."
    } else {
        "두 폴더에서 똑같아요. 이번에 바뀌지 않았어요."
    }
}

/// 견줄 폴더가 모자랄 때.
fn folders(ui: &mut egui::Ui, shell: &mut Shell) {
    ui.heading(Screen::Patch.question());
    if shell.library.root().is_none() {
        ui.label("먼저 지금 쓰는 게임 데이터 폴더를 골라 주세요.");
        ui.add_space(4.0);
        if parts::primary(ui, "데이터 폴더 고르기").clicked() {
            shell.pick = Some(Folder::Now);
        }
    } else {
        ui.label(
            "패치하기 전에 따로 복사해 둔 데이터 폴더를 고르면, 지금 폴더와 견줘 바뀐 것을 종류별로 보여 드려요.",
        );
        ui.add_space(4.0);
        if parts::primary(ui, "이전 폴더 고르기").clicked() {
            shell.pick = Some(Folder::Before);
        }
        ui.small("다음 패치를 견주려면 패치하기 전에 Data 폴더를 복사해 두세요.");
    }
    ui.add_space(10.0);
    ui.strong("다른 기능");
    parts::tool_shelf(ui, shell, Screen::Patch);
}

fn reading(ui: &mut egui::Ui, shell: &Shell) {
    if let Some(kind) = shell.patch.reading {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(format!("{} 견주는 중이에요.", kind.name));
        });
    }
}

/// 거른 줄의 차례([`patch::Patch::rows`]).
pub fn shown(shell: &Shell) -> Vec<usize> {
    let words = shell.library.query.trim().to_lowercase();
    let wanted = |row: &Row| {
        let kind = shell
            .library
            .kind
            .is_none_or(|id| id == row.subject.kind.id);
        let mark = shell.mark.is_none_or(|mark| mark == row.change.mark);
        let word = words.is_empty()
            || row.subject.name.to_lowercase().contains(&words)
            || row.subject.id.to_string().contains(&words);
        kind && mark && word
    };
    let rows = shell.patch.rows.iter().enumerate();
    rows.filter(|(_, row)| wanted(row))
        .map(|(i, _)| i)
        .collect()
}

fn list(ui: &mut egui::Ui, shell: &mut Shell) {
    reading(ui, shell);
    filters(ui, shell);
    unread(ui, &shell.patch.unread);
    if shell.patch.broken {
        ui.label("견주다가 멈췄어요. 아래 목록은 일부예요. \"더 보기\"에서 다시 견줄 수 있어요.");
    }
    let rows = shown(shell);
    ui.horizontal(|ui| {
        ui.weak(format!("{}개", rows.len()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.menu_button("더 보기", |ui| {
                ui.set_min_width(300.0);
                for (name, folder, root) in [
                    ("이전 폴더", Folder::Before, shell.patch.old.root()),
                    ("지금 폴더", Folder::Now, shell.library.root()),
                ] {
                    let about = root.map_or(String::new(), |root| root.display().to_string());
                    if parts::two_line(ui, &format!("{name} 바꾸기"), &about).clicked() {
                        shell.pick = Some(folder);
                        ui.close();
                    }
                }
                if parts::two_line(ui, "다시 견주기", "폴더 안의 파일이 바뀌었을 때").clicked()
                {
                    shell.patch.again(&mut shell.library);
                    ui.close();
                }
                ui.separator();
                parts::tool_list(ui, shell, Screen::Patch);
            });
        });
    });
    if rows.is_empty() {
        if shell.patch.reading.is_none() && !shell.patch.broken {
            ui.label(if shell.patch.rows.is_empty() {
                "두 폴더에서 바뀐 것을 찾지 못했어요."
            } else {
                "이 조건에 맞는 것은 바뀌지 않았어요."
            });
        }
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt(("changes", shell.library.kind, shell.mark.map(Mark::name)))
        .auto_shrink([false, false])
        .show_rows(ui, book::ROW, rows.len(), |ui, range| {
            for i in &rows[range] {
                let row = shell.patch.rows[*i].clone();
                let sub = format!("{} · {}", row.change.mark.name(), row.subject.kind.name);
                let library = side(shell, row.change.mark == Mark::Removed);
                if book::row_with(ui, library, &row.subject, &sub).clicked() {
                    shell.go = Some(Go::Change(row.subject.clone()));
                }
            }
        });
}

/// 그 버전의 자료실.
fn side(shell: &mut Shell, before: bool) -> &mut Library {
    if before {
        &mut shell.patch.old
    } else {
        &mut shell.library
    }
}

/// 종류와 바뀐 모양으로 거르기. 없는 것은 나오지 않는다.
fn filters(ui: &mut egui::Ui, shell: &mut Shell) {
    let rows = &shell.patch.rows;
    let kinds: Vec<(&'static str, &'static str, usize)> = KINDS
        .iter()
        .map(|kind| {
            let count = rows.iter().filter(|r| r.subject.kind.id == kind.id).count();
            (kind.id, kind.name, count)
        })
        .filter(|(id, _, count)| *count > 0 || shell.library.kind == Some(*id))
        .collect();
    let in_kind = |row: &&Row| {
        let kind = shell.library.kind;
        kind.is_none_or(|id| id == row.subject.kind.id)
    };
    let marks = MARKS.map(|mark| {
        let same = rows.iter().filter(in_kind);
        (mark, same.filter(|r| r.change.mark == mark).count())
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let all = egui::Button::selectable(shell.library.kind.is_none(), "모두");
        if ui.add(all).clicked() {
            shell.library.kind = None;
        }
        for (id, name, count) in kinds {
            let on = shell.library.kind == Some(id);
            let chip = egui::Button::selectable(on, format!("{name} {count}"));
            if ui.add(chip).clicked() {
                shell.library.kind = if on { None } else { Some(id) };
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (mark, count) in marks {
            let on = shell.mark == Some(mark);
            if count == 0 && !on {
                continue;
            }
            let chip = egui::Button::selectable(on, format!("{} {count}", mark.name()));
            if ui.add(chip).clicked() {
                shell.mark = if on { None } else { Some(mark) };
            }
        }
    });
}

/// 읽지 못한 것이 있으면 알린다. 그 안의 것은 목록이 틀릴 수 있다.
fn unread(ui: &mut egui::Ui, files: &[String]) {
    if files.is_empty() {
        return;
    }
    egui::CollapsingHeader::new(format!(
        "파일 {}개를 읽지 못해서, 그 안의 것은 견주지 못했어요",
        files.len()
    ))
    .id_salt("patch_unread")
    .show(ui, |ui| {
        for file in files.iter().take(VALUES_SHOWN) {
            ui.add(egui::Label::new(file).wrap());
        }
    });
}

/// 목록의 앞뒤 것으로.
fn steps(ui: &mut egui::Ui, shell: &mut Shell, subject: &Subject) {
    let rows = shown(shell);
    let of = |i: &usize| &shell.patch.rows[*i].subject;
    let Some(at) = rows.iter().position(|i| of(i) == subject) else {
        return;
    };
    let near = |to: Option<usize>| to.and_then(|i| rows.get(i)).map(|i| of(i).clone());
    let (before, after) = (near(at.checked_sub(1)), near(Some(at + 1)));
    let count = format!("{} / {}", at + 1, rows.len());
    for (name, to) in [("이전 것", before), ("다음 것", after)] {
        if ui
            .add_enabled(to.is_some(), egui::Button::new(name))
            .clicked()
        {
            shell.go = to.map(Go::Change);
        }
    }
    ui.weak(count);
}

/// 대상 하나의 앞뒤.
fn change(ui: &mut egui::Ui, shell: &mut Shell, row: &Row) {
    let (subject, mark) = (&row.subject, row.change.mark);
    ui.horizontal(|ui| {
        ui.weak(subject.kind.name);
        ui.weak(subject.id.to_string());
        ui.strong(mark.name());
    });
    ui.add(egui::Label::new(egui::RichText::new(&subject.name).heading()).wrap());
    ui.add_space(4.0);
    // 이전 폴더에서는 다른 자리에 있었을 수 있다.
    let was = Subject {
        at: Some(row.change.was.clone()),
        ..subject.clone()
    };
    pictures(ui, shell, [&was, subject], mark);
    values(ui, shell, [&was, subject], mark);
    raw_values(ui, shell, subject);
    if mark != Mark::Removed {
        let page = shell.library.page(subject);
        let asking = offers::Asking {
            subject,
            page,
            mark: Some(mark),
        };
        book::nexts(ui, &asking, &mut shell.go, Screen::Patch);
    }
}

/// 이전과 지금의 그림을 나란히.
fn pictures(ui: &mut egui::Ui, shell: &mut Shell, [was, now]: [&Subject; 2], mark: Mark) {
    let p = theme::palette(ui.ctx());
    let mut clips = match mark {
        Mark::Removed => Vec::new(),
        _ => shell.library.page(now).clips.clone(),
    };
    if mark != Mark::Added {
        // 자리를 옮긴 것은 같은 움직임이라도 경로가 다르므로 이름으로 맞춘다.
        for clip in shell.patch.old.page(was).clips.clone() {
            if clip_of(&clips, &clip.0).is_none() {
                clips.push(clip);
            }
        }
    }
    let picked = (clips.iter()).find(|(_, path)| shell.look.clip.as_ref() == Some(path));
    let picked = picked.or(clips.first()).cloned();
    shell.look.clip = picked.as_ref().map(|(_, path)| path.clone());
    ui.columns(2, |columns| {
        for (ui, before) in columns.iter_mut().zip([true, false]) {
            ui.weak(if before { "이전" } else { "지금" });
            let size = egui::vec2(ui.available_width(), 130.0);
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            ui.painter().rect_filled(rect, 8.0, p.stage);
            let area = rect.shrink(6.0);
            let missing = match mark {
                Mark::Added if before => Some("없었어요"),
                Mark::Removed if !before => Some("없어졌어요"),
                _ => None,
            };
            if let Some(why) = missing {
                book::paint_state(ui, area, &ArtState::Missing(why.to_owned()));
                continue;
            }
            let library = side(shell, before);
            let subject = if before { was } else { now };
            let page = library.page(subject);
            let own = picked
                .as_ref()
                .and_then(|(name, _)| clip_of(&page.clips, name));
            if !page.loading && picked.is_some() && own.is_none() {
                book::paint_state(ui, area, &ArtState::Missing("이 움직임은 없어요".into()));
                continue;
            }
            let own = own.map(str::to_owned);
            book::picture_in(ui, library, subject, own.as_deref(), area);
        }
    });
    book::clip_chips(ui, &clips, &mut shell.look.clip);
}

/// 이름이 `name` 인 움직임의 경로.
fn clip_of<'a>(clips: &'a [(String, String)], name: &str) -> Option<&'a str> {
    let found = clips.iter().find(|(own, _)| own == name);
    found.map(|(_, path)| path.as_str())
}

/// 도감이 보이는 값 가운데 바뀐 것.
fn values(ui: &mut egui::Ui, shell: &mut Shell, [was, now]: [&Subject; 2], mark: Mark) {
    let facts = |library: &mut Library, subject: &Subject, there: bool| {
        if !there {
            return (Vec::new(), false);
        }
        let page = library.page(subject);
        (page.detail.facts.clone(), page.loading)
    };
    let (old, old_loading) = facts(&mut shell.patch.old, was, mark != Mark::Added);
    let (new, new_loading) = facts(&mut shell.library, now, mark != Mark::Removed);
    ui.add_space(8.0);
    if old_loading || new_loading {
        ui.spinner();
        return;
    }
    let (moved, same) = facts_apart(&old, &new);
    if !moved.is_empty() {
        table(ui, "facts", &moved);
    }
    if !same.is_empty() {
        egui::CollapsingHeader::new(format!("그대로인 값 {}개", same.len()))
            .id_salt("patch_same")
            .show(ui, |ui| {
                for (name, value) in &same {
                    ui.add(egui::Label::new(format!("{name}: {value}")).wrap());
                }
            });
    }
}

/// 이름, 이전 값, 지금 값.
type Moved = (String, Option<String>, Option<String>);

/// 바뀐 값과 그대로인 값을 나눈다. 지금의 순서를 따르고, 없어진 값은 뒤에 둔다.
fn facts_apart(
    old: &[(String, String)],
    new: &[(String, String)],
) -> (Vec<Moved>, Vec<(String, String)>) {
    let find = |facts: &[(String, String)], name: &str| {
        let found = facts.iter().find(|(n, _)| n == name);
        found.map(|(_, value)| value.clone())
    };
    let (mut moved, mut same) = (Vec::new(), Vec::new());
    for (name, value) in new {
        let before = find(old, name);
        if before.as_ref() == Some(value) {
            same.push((name.clone(), value.clone()));
        } else {
            moved.push((name.clone(), before, Some(value.clone())));
        }
    }
    for (name, value) in old {
        if find(new, name).is_none() {
            moved.push((name.clone(), Some(value.clone()), None));
        }
    }
    (moved, same)
}

fn table(ui: &mut egui::Ui, id: &str, rows: &[Moved]) {
    let p = theme::palette(ui.ctx());
    let width = (ui.available_width() - 40.0) / 3.0;
    egui::Grid::new(("moved", id))
        .num_columns(3)
        .spacing([14.0, 4.0])
        .striped(true)
        .max_col_width(width)
        .show(ui, |ui| {
            ui.weak("");
            ui.weak("이전");
            ui.weak("지금");
            ui.end_row();
            for (name, before, after) in rows {
                ui.add(egui::Label::new(name).wrap());
                ui.add(egui::Label::new(before.as_deref().unwrap_or("없음")).wrap());
                let now = egui::RichText::new(after.as_deref().unwrap_or("없음")).color(p.accent);
                ui.add(egui::Label::new(now).wrap());
                ui.end_row();
            }
        });
}

/// 원본 마디에서 바뀐 것. 도감이 모르는 값도 여기에는 모두 나온다.
fn raw_values(ui: &mut egui::Ui, shell: &mut Shell, subject: &Subject) {
    let Some(details) = shell.patch.details(ui.ctx(), subject.key()) else {
        return;
    };
    if details.loading {
        ui.spinner();
        return;
    }
    unread(ui, &details.unread);
    let values: Vec<Moved> = details
        .items
        .iter()
        .filter(|item| patch::is_value(item))
        .map(|item| {
            let path = item.path.trim_matches('/');
            let name = if path.is_empty() { "전체" } else { path };
            let there = |value: &Option<String>, missing: DiffType| {
                let gone = item.diff_type == missing;
                (!gone).then(|| value.clone().unwrap_or_else(|| "있음".into()))
            };
            let before = there(&item.old_value, DiffType::Append);
            let mut after = there(&item.new_value, DiffType::Delete);
            // 점이 여럿인 값은 개수만 적혀 있어 글자가 같을 수 있다.
            if before == after {
                after = after.map(|value| format!("{value} (내용이 달라요)"));
            }
            (name.to_owned(), before, after)
        })
        .collect();
    let pictures = details.items.len() - values.len();
    ui.add_space(4.0);
    if pictures > 0 {
        ui.label(format!("그림이나 소리 {pictures}개가 바뀌었어요."));
    }
    if values.is_empty() {
        return;
    }
    egui::CollapsingHeader::new(format!("원본에서 바뀐 값 {}개", values.len()))
        .id_salt(("patch_raw", subject.key()))
        .show(ui, |ui| {
            table(ui, "raw", &values[..values.len().min(VALUES_SHOWN)]);
            if values.len() > VALUES_SHOWN {
                ui.weak(format!(
                    "이 밖에 {}개가 더 있어요.",
                    values.len() - VALUES_SHOWN
                ));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thing_is_the_same_only_when_everything_was_read() {
        let mut patch = Patch::default();
        assert!(absent(&patch).contains("똑같아요"));
        patch.unread.push("Npc_000.wz".to_owned());
        assert!(absent(&patch).contains("알 수 없어요"));
        patch.broken = true;
        assert!(absent(&patch).contains("멈춰서"));
    }

    #[test]
    fn facts_split_into_moved_and_same() {
        let f = |rows: &[(&str, &str)]| -> Vec<(String, String)> {
            let own = |(a, b): &(&str, &str)| ((*a).to_owned(), (*b).to_owned());
            rows.iter().map(own).collect()
        };
        let old = f(&[("레벨", "3"), ("HP", "40"), ("옛 값", "1")]);
        let new = f(&[("레벨", "3"), ("HP", "48"), ("새 값", "2")]);
        let (moved, same) = facts_apart(&old, &new);
        let some = |v: &str| Some(v.to_owned());
        assert_eq!(
            moved,
            [
                ("HP".to_owned(), some("40"), some("48")),
                ("새 값".to_owned(), None, some("2")),
                ("옛 값".to_owned(), some("1"), None),
            ]
        );
        assert_eq!(same, f(&[("레벨", "3")]));
    }
}
