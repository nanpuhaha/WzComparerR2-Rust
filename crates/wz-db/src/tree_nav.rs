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

    pub fn clear(&mut self) {
        self.prev.clear();
        self.next.clear();
    }

    /// 오래된 것부터 새것까지(`GetEnumerator`: 이전 스택 아래부터, 다음 스택은 가까운 것부터).
    pub fn items(&self) -> Vec<&T> {
        self.prev.iter().chain(self.next.iter().rev()).collect()
    }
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
}
