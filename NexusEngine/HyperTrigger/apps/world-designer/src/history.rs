//! 되돌리기 / 다시 하기 이력.
//!
//! 끌기 한 번, 편집 한 번이 한 단계가 된다.

use nexus_world::{EditorMeta, Map};

/// 최대 보관 단계 수.
const MAX_HISTORY: usize = 64;

/// 되돌리기 스냅샷 한 단계.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub map: Map,
    pub editor: EditorMeta,
}

/// 되돌리기 / 다시 하기 스택.
#[derive(Clone, Debug, Default)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

impl History {
    /// 새 변경 전에 현재 상태를 쌓는다.
    pub fn push(&mut self, snap: Snapshot) {
        if self.undo.last() == Some(&snap) {
            return;
        }
        self.undo.push(snap);
        if self.undo.len() > MAX_HISTORY {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// 되돌리기 — 현재 상태를 `redo` 에 넣고 이전 상태를 돌려준다.
    pub fn undo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let prev = self.undo.pop()?;
        self.redo.push(current);
        Some(prev)
    }

    /// 다시 하기 — 현재 상태를 `undo` 에 넣고 다음 상태를 돌려준다.
    pub fn redo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let next = self.redo.pop()?;
        self.undo.push(current);
        Some(next)
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_world::{BlockSpec, ExtraFields};

    #[test]
    fn undo_and_redo_preserve_byte_identical_map() {
        let mut map = Map::new_lobby("로비");
        let editor = EditorMeta::default();
        let initial_bytes = map.to_parts().unwrap();

        let mut hist = History::default();
        hist.push(Snapshot {
            map: map.clone(),
            editor: editor.clone(),
        });
        map.blocks.push(BlockSpec {
            id: String::from("added_1"),
            center: [3.0, 4.0, 1.0],
            size: [2.0, 2.0, 2.0],
            color: [0.6, 0.5, 0.4],
            extra: ExtraFields::new(),
        });
        let edited_bytes = map.to_parts().unwrap();
        assert_ne!(initial_bytes.json, edited_bytes.json);

        // 되돌리기 → 처음과 같은 바이트
        let prev = hist
            .undo(Snapshot {
                map: map.clone(),
                editor: editor.clone(),
            })
            .unwrap();
        assert_eq!(prev.map.to_parts().unwrap(), initial_bytes);

        // 다시 하기 → 고친 것과 같은 바이트
        let next = hist.redo(prev).unwrap();
        assert_eq!(next.map.to_parts().unwrap(), edited_bytes);
    }
}
