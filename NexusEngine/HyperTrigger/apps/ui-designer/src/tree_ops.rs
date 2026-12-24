//! 위젯 트리 조작(찾기·이름 바꾸기·부모 바꾸기·순서·복제·정렬·간격 고르게·부품 묶기)과 되돌리기/다시 기록.

use std::collections::BTreeSet;

use nexus_ui::{Anchor, FORMAT_VERSION, Screen, Theme, Widget, WidgetKind};

/// 되돌리기 기록 상한.
const HISTORY_LIMIT: usize = 80;

/// 되돌리기/다시 한 스냅샷.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub screen: Screen,
    pub theme: Theme,
}

/// 되돌리기 / 다시 스택.
#[derive(Clone, Debug, Default)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

impl History {
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    pub fn push(&mut self, snap: Snapshot) {
        if self.undo.last() == Some(&snap) {
            return;
        }
        self.undo.push(snap);
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let prev = self.undo.pop()?;
        self.redo.push(current);
        Some(prev)
    }

    pub fn redo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let next = self.redo.pop()?;
        self.undo.push(current);
        Some(next)
    }
}

/// 트리에서 id 로 위젯을 찾는다.
#[must_use]
pub fn find<'a>(widgets: &'a [Widget], id: &str) -> Option<&'a Widget> {
    for w in widgets {
        if w.id == id {
            return Some(w);
        }
        if let Some(found) = find(&w.children, id) {
            return Some(found);
        }
    }
    None
}

/// 트리에서 id 로 가변 위젯을 찾는다.
pub fn find_mut<'a>(widgets: &'a mut [Widget], id: &str) -> Option<&'a mut Widget> {
    for w in widgets {
        if w.id == id {
            return Some(w);
        }
        if let Some(found) = find_mut(&mut w.children, id) {
            return Some(found);
        }
    }
    None
}

/// 트리에서 위젯을 떼어내 돌려준다.
pub fn take(widgets: &mut Vec<Widget>, id: &str) -> Option<Widget> {
    if let Some(pos) = widgets.iter().position(|w| w.id == id) {
        return Some(widgets.remove(pos));
    }
    for w in widgets {
        if let Some(found) = take(&mut w.children, id) {
            return Some(found);
        }
    }
    None
}

/// 지정한 부모 아래에 위젯을 넣는다 (`None` 이면 최상위).
pub fn insert_into(widgets: &mut Vec<Widget>, parent: Option<&str>, widget: Widget) {
    if let Some(pid) = parent
        && let Some(p) = find_mut(widgets, pid)
    {
        p.children.push(widget);
        return;
    }
    widgets.push(widget);
}

/// 위젯의 부모 id 를 찾는다 (`None` 이면 최상위).
#[must_use]
pub fn parent_of(widgets: &[Widget], id: &str) -> Option<String> {
    for w in widgets {
        if w.children.iter().any(|c| c.id == id) {
            return Some(w.id.clone());
        }
        if let Some(p) = parent_of(&w.children, id) {
            return Some(p);
        }
    }
    None
}

/// 화면의 모든 위젯을 `(id, 깊이, 종류 라벨)` 순으로 펼친다.
#[must_use]
pub fn flatten_tree(widgets: &[Widget]) -> Vec<(String, usize, &'static str)> {
    fn walk(widgets: &[Widget], depth: usize, out: &mut Vec<(String, usize, &'static str)>) {
        for w in widgets {
            out.push((w.id.clone(), depth, w.kind.label()));
            walk(&w.children, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(widgets, 0, &mut out);
    out
}

/// 화면 안에서 겹치지 않는 위젯 id 를 만든다.
#[must_use]
pub fn unique_widget_id(widgets: &[Widget], base: &str) -> String {
    let base = base.trim();
    let base = if base.is_empty() { "widget" } else { base };
    if find(widgets, base).is_none() {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base}_{n}"))
        .find(|cand| find(widgets, cand).is_none())
        .unwrap_or_else(|| format!("{base}_copy"))
}

/// 복제·붙여넣기 시 자식까지 모두 고유한 id 로 바꾼다.
pub fn freshen_ids(existing: &[Widget], widget: &mut Widget) {
    let mut taken = BTreeSet::new();
    collect_ids(existing, &mut taken);
    rename_recursive(widget, &mut taken);
}

fn collect_ids(widgets: &[Widget], out: &mut BTreeSet<String>) {
    for w in widgets {
        out.insert(w.id.clone());
        collect_ids(&w.children, out);
    }
}

fn rename_recursive(w: &mut Widget, taken: &mut BTreeSet<String>) {
    if taken.contains(&w.id) {
        let base = w.id.clone();
        let new_id = (2..)
            .map(|n| format!("{base}_{n}"))
            .find(|c| !taken.contains(c))
            .unwrap_or_else(|| format!("{base}_copy"));
        w.id = new_id;
    }
    taken.insert(w.id.clone());
    for c in &mut w.children {
        rename_recursive(c, taken);
    }
}

/// 위젯을 다른 부모 아래로 옮긴다 (자기 자손 밑으로는 거절).
pub fn reparent(
    widgets: &mut Vec<Widget>,
    id: &str,
    new_parent: Option<&str>,
) -> Result<(), String> {
    if new_parent == Some(id) {
        return Err(String::from("자기 자신을 부모로 삼을 수 없습니다"));
    }
    if let Some(np) = new_parent
        && let Some(sub) = find(widgets, id)
        && find(&sub.children, np).is_some()
    {
        return Err(String::from("자기 자손을 부모로 삼을 수 없습니다"));
    }
    if let Some(sub) = take(widgets, id) {
        insert_into(widgets, new_parent, sub);
    }
    Ok(())
}

/// 같은 부모 안에서 위젯의 순서를 바꾼다 (`delta` = -1 위로, +1 아래로).
pub fn reorder(widgets: &mut Vec<Widget>, id: &str, delta: i32) -> bool {
    let parent = parent_of(widgets, id);
    let list = match parent.as_deref() {
        Some(pid) => match find_mut(widgets, pid) {
            Some(p) => &mut p.children,
            None => return false,
        },
        None => widgets,
    };
    let Some(i) = list.iter().position(|w| w.id == id) else {
        return false;
    };
    let target = i as i32 + delta;
    if target < 0 || target as usize >= list.len() {
        return false;
    }
    list.swap(i, target as usize);
    true
}

/// 드래그 앤 드롭으로 `source_id` 를 `target_id` 바로 앞(형제)으로 옮긴다.
pub fn move_before(
    widgets: &mut Vec<Widget>,
    source_id: &str,
    target_id: &str,
) -> Result<(), String> {
    if source_id == target_id {
        return Ok(());
    }
    if let Some(sub) = find(widgets, source_id)
        && find(&sub.children, target_id).is_some()
    {
        return Err(String::from("자기 자손 위치로 옮길 수 없습니다"));
    }
    let Some(item) = take(widgets, source_id) else {
        return Ok(());
    };
    let target_parent = parent_of(widgets, target_id);
    let list = match target_parent.as_deref() {
        Some(pid) => match find_mut(widgets, pid) {
            Some(p) => &mut p.children,
            None => {
                widgets.push(item);
                return Ok(());
            }
        },
        None => widgets,
    };
    if let Some(idx) = list.iter().position(|w| w.id == target_id) {
        list.insert(idx, item);
    } else {
        list.push(item);
    }
    Ok(())
}

/// 여러 위젯 정렬 방식.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignOp {
    Left,
    CenterX,
    Right,
    Top,
    CenterY,
    Bottom,
    DistributeH,
    DistributeV,
}

/// 선택된 여러 위젯을 정렬하거나 간격을 고르게 맞춘다 (`pos` 기준).
pub fn align_widgets(widgets: &mut [Widget], selected: &BTreeSet<String>, op: AlignOp) -> bool {
    if selected.len() < 2 {
        return false;
    }
    let mut items: Vec<(String, i32, i32, i32, i32)> = Vec::new();
    for id in selected {
        if let Some(w) = find(widgets, id) {
            let (sw, sh) = w.size.unwrap_or((80, 24));
            items.push((id.clone(), w.pos.0, w.pos.1, sw as i32, sh as i32));
        }
    }
    if items.len() < 2 {
        return false;
    }

    match op {
        AlignOp::Left => {
            let min_x = items.iter().map(|i| i.1).min().unwrap_or(0);
            for (id, ..) in &items {
                if let Some(w) = find_mut(widgets, id) {
                    w.pos.0 = min_x;
                }
            }
        }
        AlignOp::Right => {
            let max_r = items.iter().map(|i| i.1 + i.3).max().unwrap_or(0);
            for (id, _, _, sw, _) in &items {
                if let Some(w) = find_mut(widgets, id) {
                    w.pos.0 = max_r - *sw;
                }
            }
        }
        AlignOp::CenterX => {
            let avg_cx = items.iter().map(|i| i.1 + i.3 / 2).sum::<i32>() / items.len() as i32;
            for (id, _, _, sw, _) in &items {
                if let Some(w) = find_mut(widgets, id) {
                    w.pos.0 = avg_cx - *sw / 2;
                }
            }
        }
        AlignOp::Top => {
            let min_y = items.iter().map(|i| i.2).min().unwrap_or(0);
            for (id, ..) in &items {
                if let Some(w) = find_mut(widgets, id) {
                    w.pos.1 = min_y;
                }
            }
        }
        AlignOp::Bottom => {
            let max_b = items.iter().map(|i| i.2 + i.4).max().unwrap_or(0);
            for (id, _, _, _, sh) in &items {
                if let Some(w) = find_mut(widgets, id) {
                    w.pos.1 = max_b - *sh;
                }
            }
        }
        AlignOp::CenterY => {
            let avg_cy = items.iter().map(|i| i.2 + i.4 / 2).sum::<i32>() / items.len() as i32;
            for (id, _, _, _, sh) in &items {
                if let Some(w) = find_mut(widgets, id) {
                    w.pos.1 = avg_cy - *sh / 2;
                }
            }
        }
        AlignOp::DistributeH => {
            if items.len() < 3 {
                return false;
            }
            items.sort_by_key(|i| i.1);
            let first = items.first().unwrap().1;
            let last_end = items.last().unwrap().1 + items.last().unwrap().3;
            let sum_w: i32 = items.iter().map(|i| i.3).sum();
            let gap = ((last_end - first - sum_w) as f32 / (items.len() - 1) as f32).round() as i32;
            let mut x = first;
            for (id, _, _, sw, _) in &items {
                if let Some(w) = find_mut(widgets, id) {
                    w.pos.0 = x;
                }
                x += *sw + gap;
            }
        }
        AlignOp::DistributeV => {
            if items.len() < 3 {
                return false;
            }
            items.sort_by_key(|i| i.2);
            let first = items.first().unwrap().2;
            let last_end = items.last().unwrap().2 + items.last().unwrap().4;
            let sum_h: i32 = items.iter().map(|i| i.4).sum();
            let gap = ((last_end - first - sum_h) as f32 / (items.len() - 1) as f32).round() as i32;
            let mut y = first;
            for (id, _, _, _, sh) in &items {
                if let Some(w) = find_mut(widgets, id) {
                    w.pos.1 = y;
                }
                y += *sh + gap;
            }
        }
    }
    true
}

/// 선택한 위젯(들)을 새 부품(`Screen`)으로 묶고, 원래 자리에 `Part` 위젯을 끼워 넣는다.
pub fn extract_to_part(
    screen: &mut Screen,
    selected: &BTreeSet<String>,
    part_name: &str,
) -> Result<(Screen, String), String> {
    if selected.is_empty() {
        return Err(String::from("부품으로 묶을 위젯을 먼저 고르세요"));
    }
    // 선택된 위젯 중 다른 선택된 위젯의 자손은 제외(부모가 같이 딸려 간다)
    let roots: Vec<String> = selected
        .iter()
        .filter(|id| {
            let mut cur = parent_of(&screen.widgets, id);
            while let Some(p) = cur {
                if selected.contains(&p) {
                    return false;
                }
                cur = parent_of(&screen.widgets, &p);
            }
            true
        })
        .cloned()
        .collect();
    if roots.is_empty() {
        return Err(String::from("부품으로 묶을 위젯을 찾지 못했습니다"));
    }

    let first_parent = parent_of(&screen.widgets, &roots[0]);
    let mut pulled = Vec::new();
    for id in &roots {
        if let Some(w) = take(&mut screen.widgets, id) {
            pulled.push(w);
        }
    }
    let anchor = pulled[0].anchor;
    let min_x = pulled.iter().map(|w| w.pos.0).min().unwrap_or(0);
    let min_y = pulled.iter().map(|w| w.pos.1).min().unwrap_or(0);
    let max_x = pulled
        .iter()
        .map(|w| w.pos.0 + w.size.map_or(100, |s| s.0 as i32))
        .max()
        .unwrap_or(min_x + 120);
    let max_y = pulled
        .iter()
        .map(|w| w.pos.1 + w.size.map_or(32, |s| s.1 as i32))
        .max()
        .unwrap_or(min_y + 40);

    for w in &mut pulled {
        w.anchor = Anchor::TopLeft;
        w.pos = (w.pos.0 - min_x, w.pos.1 - min_y);
    }

    let part_screen = Screen {
        version: FORMAT_VERSION,
        name: format!("부품 {part_name}"),
        transition: None,
        modal: false,
        pause: false,
        cursor: false,
        widgets: pulled,
    };

    let part_widget_id = unique_widget_id(&screen.widgets, &format!("part_{part_name}"));
    let part_widget = Widget {
        id: part_widget_id.clone(),
        anchor,
        pos: (min_x, min_y),
        size: Some((
            (max_x - min_x).max(20) as u32,
            (max_y - min_y).max(20) as u32,
        )),
        kind: WidgetKind::Part {
            name: part_name.to_owned(),
        },
        ..Widget::new(part_widget_id.clone(), WidgetKind::Panel { frame: false })
    };
    insert_into(&mut screen.widgets, first_parent.as_deref(), part_widget);
    Ok((part_screen, part_widget_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel(id: &str, x: i32, y: i32, w: u32, h: u32) -> Widget {
        Widget {
            pos: (x, y),
            size: Some((w, h)),
            ..Widget::new(id, WidgetKind::Panel { frame: true })
        }
    }

    #[test]
    fn align_and_distribute_and_extract_part_work() {
        let mut screen = Screen::new("test");
        screen.widgets = vec![
            panel("a", 10, 20, 40, 20),
            panel("b", 80, 50, 40, 20),
            panel("c", 210, 10, 40, 20),
        ];
        let sel: BTreeSet<String> = ["a", "b", "c"].into_iter().map(String::from).collect();
        assert!(align_widgets(&mut screen.widgets, &sel, AlignOp::Top));
        assert_eq!(find(&screen.widgets, "a").unwrap().pos.1, 10);
        assert_eq!(find(&screen.widgets, "b").unwrap().pos.1, 10);

        assert!(align_widgets(
            &mut screen.widgets,
            &sel,
            AlignOp::DistributeH
        ));
        // 전체 폭 10..250 (240), 위젯 합 120 -> 간격 60 -> 10, 110, 210
        assert_eq!(find(&screen.widgets, "b").unwrap().pos.0, 110);

        let sub_sel: BTreeSet<String> = ["a", "b"].into_iter().map(String::from).collect();
        let (part, new_id) = extract_to_part(&mut screen, &sub_sel, "pair").unwrap();
        assert_eq!(part.widgets.len(), 2);
        assert_eq!(part.widgets[0].pos, (0, 0));
        assert!(find(&screen.widgets, &new_id).is_some());
        assert!(find(&screen.widgets, "a").is_none());
    }

    #[test]
    fn history_undo_and_redo_round_trip() {
        let mut hist = History::default();
        let s1 = Snapshot {
            screen: Screen::new("one"),
            theme: Theme::default(),
        };
        let s2 = Snapshot {
            screen: Screen::new("two"),
            theme: Theme::default(),
        };
        hist.push(s1.clone());
        assert!(hist.can_undo());
        let undone = hist.undo(s2.clone()).unwrap();
        assert_eq!(undone, s1);
        assert!(hist.can_redo());
        let redone = hist.redo(s1).unwrap();
        assert_eq!(redone, s2);
    }
}
