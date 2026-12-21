//! Selection is scoped to the current page. Only leaf IDs from the current
//! scan can reach the cleanup worker.
use headroom_lib::model::{Action, Item, Risk};
use std::collections::HashSet;

pub fn leaves(item: &Item) -> &[Item] {
    if item.children.is_empty() {
        std::slice::from_ref(item)
    } else {
        &item.children
    }
}

pub fn in_scope(area: &str, page: &str) -> bool {
    if page == "overview" {
        !matches!(area, "apps" | "duplicates" | "large_files")
    } else {
        area == page
    }
}

pub fn pickable(parent: &Item, leaf: &Item) -> bool {
    !parent.locked
        && !leaf.locked
        && leaf.action != Action::None
        && !(leaf.group == "app_part" && leaf.risk == Risk::Careful)
}

pub fn quick_pick(item: &Item) -> bool {
    !item.locked
        && (item.area != "apps"
            || item
                .children
                .iter()
                .any(|c| c.group == "app_part" && c.risk == Risk::Safe))
}

pub fn recommended(parent: &Item, leaf: &Item) -> bool {
    leaf.selected
        && leaf.risk == Risk::Safe
        && in_scope(parent.area, "overview")
        && pickable(parent, leaf)
}

#[derive(Default)]
pub struct Selection(HashSet<String>);

impl Selection {
    pub fn has(&self, leaf: &Item) -> bool {
        self.0.contains(&leaf.id)
    }

    pub fn defaults(&mut self, items: &[Item]) {
        for parent in items {
            for leaf in leaves(parent) {
                if recommended(parent, leaf) {
                    self.0.insert(leaf.id.clone());
                }
            }
        }
    }

    pub fn chosen<'a>(&self, items: &'a [Item], page: &str) -> Vec<(&'a Item, &'a Item)> {
        let mut result = vec![];
        for parent in items.iter().filter(|i| in_scope(i.area, page)) {
            let parts = leaves(parent);
            if parent.area == "duplicates" && parts.iter().all(|l| self.has(l)) {
                continue;
            }
            result.extend(
                parts
                    .iter()
                    .filter(|l| self.has(l) && pickable(parent, l))
                    .map(|l| (parent, l)),
            );
        }
        result
    }

    pub fn retain(&mut self, items: &[Item]) {
        let remaining: HashSet<_> = items
            .iter()
            .flat_map(leaves)
            .map(|l| l.id.as_str())
            .collect();
        self.0.retain(|id| remaining.contains(id.as_str()));
    }

    pub fn clear(&mut self, parts: &[Item]) {
        for leaf in parts {
            self.0.remove(&leaf.id);
        }
    }

    pub fn toggle_group(&mut self, items: &[Item], group: &str) {
        let parts = items
            .iter()
            .filter(|p| in_scope(p.area, "overview"))
            .flat_map(|p| {
                leaves(p)
                    .iter()
                    .filter(move |l| l.group == group && pickable(p, l))
            })
            .collect::<Vec<_>>();
        let on = !parts.iter().all(|l| self.has(l));
        for l in parts {
            if on {
                self.0.insert(l.id.clone());
            } else {
                self.0.remove(&l.id);
            }
        }
    }

    pub fn keep_oldest(&mut self, parent: &Item) {
        if parent.area != "duplicates" {
            return;
        }
        self.clear(&parent.children);
        for leaf in parent
            .children
            .iter()
            .skip(1)
            .filter(|l| pickable(parent, l))
        {
            self.0.insert(leaf.id.clone());
        }
    }

    pub fn toggle(&mut self, parent: &Item, child: Option<usize>) {
        let parts = leaves(parent);
        if let Some(idx) = child {
            let Some(leaf) = parent.children.get(idx) else {
                return;
            };
            if !pickable(parent, leaf) || self.0.remove(&leaf.id) {
                return;
            }
            if parent.area == "duplicates" && parts.iter().filter(|l| !self.has(l)).count() <= 1 {
                return;
            }
            self.0.insert(leaf.id.clone());
        } else if quick_pick(parent) {
            let count = parts.iter().filter(|l| self.has(l)).count();
            if count == parts.len() || count > 0 && matches!(parent.area, "apps" | "duplicates") {
                self.clear(parts);
            } else if parent.area == "duplicates" {
                self.keep_oldest(parent);
            } else {
                for l in parts.iter().filter(|l| pickable(parent, l)) {
                    self.0.insert(l.id.clone());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(area: &'static str, id: &str) -> Item {
        let mut i = Item::new(
            area,
            "app_part",
            id,
            100,
            Risk::Safe,
            Action::TrashFile(id.into()),
        );
        i.id = id.into();
        i
    }

    #[test]
    fn one_duplicate_must_stay() {
        let mut group = item("duplicates", "group");
        group.children = ["old", "new", "other"]
            .map(|id| item("duplicates", id))
            .into();
        let mut s = Selection::default();
        s.toggle(&group, None);
        s.toggle(&group, Some(0));
        assert!(!s.has(&group.children[0]));
        assert!(s.has(&group.children[1]));
        s.toggle(&group, Some(1));
        s.toggle(&group, Some(0));
        assert!(s.has(&group.children[0]));
        assert!(!s.has(&group.children[1]));
    }

    #[test]
    fn locked_running_and_manual_apps_are_never_quick_picked() {
        let mut app = item("apps", "app");
        app.children.push(item("apps", "binary"));
        let mut s = Selection::default();
        app.locked = true;
        s.toggle(&app, Some(0));
        app.locked = false;
        app.children[0].risk = Risk::Careful;
        s.toggle(&app, Some(0));
        app.children[0].risk = Risk::Review;
        s.toggle(&app, None);
        assert!(s.0.is_empty());
        s.toggle(&app, Some(0));
        assert!(s.has(&app.children[0]));
    }

    #[test]
    fn overview_never_includes_uninstalls_or_personal_files() {
        let items = ["projects", "apps", "large_files", "duplicates"].map(|area| item(area, area));
        let mut s = Selection::default();
        s.defaults(&items);
        assert_eq!(s.0.len(), 1);
        s.toggle(&items[2], None);
        assert_eq!(s.chosen(&items, "overview").len(), 1);
        assert_eq!(s.chosen(&items, "large_files").len(), 1);
    }
}
