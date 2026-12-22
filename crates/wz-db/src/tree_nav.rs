//! 메인 창 트리 탐색 기록 (`WzComparerR2/HistoryList.cs`, `MainForm.tsmi2Prev/Next`).
//!
//! 원본은 두 스택으로 이전·다음 목록을 들고, 새 항목을 넣으면 다음 목록을 버린다. `Current` 는
//! 이전 스택의 맨 위다. 그래서 `PrevCount` 는 이전 스택 수에서 현재 하나를 뺀 값이다.

/// 탐색 기록.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryList<T> {
    prev: Vec<T>,
    next: Vec<T>,
}

impl<T> Default for HistoryList<T> {
    fn default() -> Self {
        Self {
            prev: Vec::new(),
            next: Vec::new(),
        }
    }
}

impl<T: Clone + PartialEq> HistoryList<T> {
    pub fn new() -> Self {
        Self::default()
    }

    /// 새 항목을 넣고 다음 목록을 버린다(`Add`).
    pub fn add(&mut self, item: T) {
        self.prev.push(item);
        self.next.clear();
    }

    /// `MainForm.advTree3_AfterNodeSelect`: 기록에서 고른 것이 아니고, 현재와 다를 때만 넣는다.
    /// 넣었으면 참.
    pub fn record(&mut self, item: T) -> bool {
        if self.current() == Some(&item) {
            return false;
        }
        self.add(item);
        true
    }

    /// 현재 항목(이전 스택의 맨 위).
    pub fn current(&self) -> Option<&T> {
        self.prev.last()
    }

    /// 돌아갈 수 있는 수(`PrevCount`).
    pub fn prev_count(&self) -> usize {
        self.prev.len().saturating_sub(1)
    }

    /// 다시 갈 수 있는 수(`NextCount`).
    pub fn next_count(&self) -> usize {
        self.next.len()
    }

    /// 전체 수(`Count`).
    pub fn count(&self) -> usize {
        self.prev.len() + self.next.len()
    }

    /// 이전 항목으로 간다(`MovePrev`). 돌아갈 곳이 없으면 `None`(원본은 호출 전에 `PrevCount` 를 본다).
    pub fn move_prev(&mut self) -> Option<&T> {
        if self.prev_count() == 0 {
            return None;
        }
        let top = self.prev.pop()?;
        self.next.push(top);
        self.current()
    }

    /// 다음 항목으로 간다(`MoveNext`).
    pub fn move_next(&mut self) -> Option<&T> {
        let item = self.next.pop()?;
        self.prev.push(item);
        self.current()
    }

    /// `keep` 이 거짓인 항목을 앞뒤 기록에서 모두 뺀다(가리키던 대상이 사라졌을 때).
    pub fn retain(&mut self, mut keep: impl FnMut(&T) -> bool) {
        self.prev.retain(&mut keep);
        self.next.retain(&mut keep);
    }

    pub fn clear(&mut self) {
        self.prev.clear();
        self.next.clear();
    }

    /// 오래된 것부터 새것까지(`GetEnumerator`: 이전 스택 아래부터, 다음 스택은 가까운 것부터).
    pub fn items(&self) -> Vec<&T> {
        self.prev.iter().chain(self.next.iter().rev()).collect()
    }
}

/// 문자열 검색 결과(ID, `StringResult.full_path`)가 가리킬 객체 노드 경로 후보
/// (원본 `MainForm.detectObjPathByStringPath`).
///
/// 각 후보는 `[WZ 종류, 폴더…, 이미지, 이미지 안 경로…]` 다. 빈 조각은 "아무 폴더"다(장비 종류
/// 폴더를 믿을 수 없을 때 원본이 덧붙이는 예비 경로). 모르는 문자열 이미지면 빈 목록이다.
#[must_use]
pub fn object_paths_for_string(id: &str, string_path: &str) -> Vec<Vec<String>> {
    let parts: Vec<&str> = string_path.split(['/', '\\']).collect();
    let pad = |width: usize| format!("{id:0>width$}");
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<String>>();
    let mut out = Vec::new();
    match parts.first().copied().unwrap_or("") {
        first @ ("Cash.img" | "Consume.img" | "Etc.img" | "Pet.img") => {
            let kind = first.trim_end_matches(".img");
            if first == "Pet.img" {
                let pet = format!("{}.img", id.trim_start_matches('0'));
                out.push(s(&["Item", kind, &pet]));
            } else {
                let id = pad(8);
                let image = format!("{}.img", &id[..4.min(id.len())]);
                out.push(s(&["Item", kind, &image, &id]));
            }
        }
        // KMST1066
        "Ins.img" => {
            let id = pad(8);
            for len in 4..=6 {
                let image = format!("{}.img", &id[..len.min(id.len())]);
                out.push(s(&["Item", "Install", &image, &id]));
            }
        }
        "Eqp.img" => {
            let image = format!("{}.img", pad(8));
            let mut path = vec!["Character".to_owned()];
            match parts.get(2).copied() {
                Some("Taming") => path.push("TamingMob".to_owned()),
                Some("Skin") | None => {}
                Some(other) => path.push(other.to_owned()),
            }
            path.push(image.clone());
            out.push(path);
            // 원본: 종류 폴더가 자주 틀려서 "아무 폴더" 경로를 하나 더 둔다.
            out.push(vec!["Character".to_owned(), String::new(), image]);
        }
        "Map.img" => {
            let id = pad(9);
            let group = format!("Map{}", &id[..1]);
            out.push(s(&["Map", "Map", &group, &format!("{id}.img")]));
        }
        "Mob.img" => out.push(s(&["Mob", &format!("{}.img", pad(7))])),
        "Npc.img" => out.push(s(&["Npc", &format!("{}.img", pad(7))])),
        "Skill.img" => {
            let id = pad(7);
            let book = format!("{}.img", &id[..id.len() - 4]);
            out.push(s(&["Skill", &book, "skill", &id]));
            // KMST 새 스킬(80xxxxxx)은 앞 여섯 자리 이미지에 있다.
            let is_new =
                id.len() == 8 && id.starts_with("80") && id.bytes().all(|b| b.is_ascii_digit());
            if is_new {
                out.push(s(&["Skill", &format!("{}.img", &id[..6]), "skill", &id]));
            }
        }
        "0910.img" => out.push(s(&["Item", "Special", "0910.img", id])),
        "SetItemInfo.img" => out.push(s(&["Etc", "SetItemInfo.img", id])),
        "QuestData" => out.push(s(&["Quest", "QuestData", &format!("{id}.img")])),
        "QuestInfo.img" => out.push(s(&["Quest", "QuestInfo.img", id])),
        "AchievementData" => out.push(s(&[
            "Etc",
            "Achievement",
            "AchievementData",
            &format!("{id}.img"),
        ])),
        "Reactor" => out.push(s(&["Reactor", &format!("{}.img", pad(7))])),
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_moves_like_the_original_two_stacks() {
        let mut h = HistoryList::new();
        assert_eq!(h.current(), None);
        assert_eq!(h.prev_count(), 0);
        assert!(h.move_prev().is_none());

        for p in ["a", "b", "c"] {
            assert!(h.record(p));
        }
        // 같은 것을 다시 고르면 넣지 않는다.
        assert!(!h.record("c"));
        assert_eq!((h.prev_count(), h.next_count(), h.count()), (2, 0, 3));

        assert_eq!(h.move_prev(), Some(&"b"));
        assert_eq!(h.move_prev(), Some(&"a"));
        assert!(h.move_prev().is_none(), "첫 항목에서 더 돌아가지 않는다");
        assert_eq!((h.prev_count(), h.next_count()), (0, 2));
        assert_eq!(h.items(), vec![&"a", &"b", &"c"]);

        assert_eq!(h.move_next(), Some(&"b"));
        // 새로 고르면 다음 목록은 버린다.
        assert!(h.record("d"));
        assert_eq!(h.next_count(), 0);
        assert_eq!(h.items(), vec![&"a", &"b", &"d"]);
        assert!(h.move_next().is_none());

        h.clear();
        assert_eq!(h.count(), 0);
    }

    #[test]
    fn string_paths_map_to_objects_like_the_original() {
        let p = |id: &str, path: &str| object_paths_for_string(id, path);
        let v = |x: &[&str]| x.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            p("2000000", "Consume.img/2000000"),
            vec![v(&["Item", "Consume", "0200.img", "02000000"])]
        );
        assert_eq!(
            p("05000000", "Pet.img/5000000"),
            vec![v(&["Item", "Pet", "5000000.img"])]
        );
        assert_eq!(
            p("1302000", "Eqp.img\\Eqp\\Weapon\\1302000"),
            vec![
                v(&["Character", "Weapon", "01302000.img"]),
                v(&["Character", "", "01302000.img"])
            ]
        );
        assert_eq!(
            p("1902000", "Eqp.img/Eqp/Taming/1902000")[0],
            v(&["Character", "TamingMob", "01902000.img"])
        );
        assert_eq!(
            p("100000000", "Map.img/victoria/100000000"),
            vec![v(&["Map", "Map", "Map1", "100000000.img"])]
        );
        assert_eq!(
            p("100100", "Mob.img/100100"),
            vec![v(&["Mob", "0100100.img"])]
        );
        assert_eq!(
            p("1001003", "Skill.img/1001003"),
            vec![v(&["Skill", "100.img", "skill", "1001003"])]
        );
        assert_eq!(
            p("80001000", "Skill.img/80001000"),
            vec![
                v(&["Skill", "8000.img", "skill", "80001000"]),
                v(&["Skill", "800010.img", "skill", "80001000"])
            ]
        );
        assert_eq!(p("3010000", "Ins.img/3010000").len(), 3);
        assert_eq!(
            p("1000", "QuestInfo.img/1000"),
            vec![v(&["Quest", "QuestInfo.img", "1000"])]
        );
        assert_eq!(
            p("2000000", "Reactor/2000000"),
            vec![v(&["Reactor", "2000000.img"])]
        );
        assert!(p("1", "Unknown.img/1").is_empty());
    }
}
