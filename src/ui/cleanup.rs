//! A cleanup is read-only in the UI until its final result replaces the scan.
//! Keep indices into that scan so progress doesn't need to search it each time.
use super::{Item, Step, leaves};
use std::{
    collections::{HashMap, HashSet},
    time::Instant,
};

pub(super) struct Cleanup {
    pub started: Instant,
    pub total: usize,
    pub processed: usize,
    pub failed: usize,
    pub freed: u64,
    /// Every leaf id in this job, finished or not.
    pub ids: HashSet<String>,
    pending: HashMap<String, (usize, usize)>,
    active: HashMap<String, (usize, usize)>,
}
impl Cleanup {
    pub fn new(items: &[Item], ids: &[String]) -> Self {
        let selected: HashSet<_> = ids.iter().collect();
        let mut pending = HashMap::with_capacity(ids.len());
        for (p, parent) in items.iter().enumerate() {
            for (l, leaf) in leaves(parent).iter().enumerate() {
                if selected.contains(&leaf.id) {
                    pending.insert(leaf.id.clone(), (p, l));
                }
            }
        }
        Self {
            started: Instant::now(),
            total: pending.len(),
            processed: 0,
            failed: 0,
            freed: 0,
            ids: pending.keys().cloned().collect(),
            pending,
            active: HashMap::new(),
        }
    }

    pub fn record(&mut self, items: &[Item], id: String, step: Step) {
        if step == Step::Start {
            if let Some(key) = self.pending.remove(&id) {
                self.active.insert(id, key);
            }
        } else if let Some((p, l)) = self.active.remove(&id) {
            self.processed += 1;
            match step {
                Step::Ok => self.freed += leaves(&items[p])[l].size,
                Step::Fail => self.failed += 1,
                _ => {}
            }
        }
    }

    pub fn current<'a>(&self, items: &'a [Item]) -> Option<(&'a Item, &'a Item)> {
        let &(p, l) = self.active.values().next()?;
        Some((&items[p], &leaves(&items[p])[l]))
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }
}

pub(super) fn item_name(parent: &Item, leaf: &Item) -> String {
    if parent.children.is_empty() {
        leaf.name.clone()
    } else {
        format!("{} / {}", parent.name, leaf.name)
    }
}

// Only call on a dedicated worker. Linux applies both hints to the calling
// thread (who = 0). Unsupported schedulers may ignore the I/O hint.
pub(super) fn background_priority() {
    #[cfg(target_os = "linux")]
    {
        const WHO_PROCESS: libc::c_int = 1;
        const CLASS_IDLE: libc::c_int = 3 << 13;
        // SAFETY: both calls take only integer arguments. They are optional
        // scheduling hints and neither requires raising privileges.
        unsafe {
            libc::nice(10);
            libc::syscall(libc::SYS_ioprio_set, WHO_PROCESS, 0, CLASS_IDLE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use headroom_lib::model::{Action, Risk};
    fn sample(id: &str) -> Item {
        let mut item = Item::new(
            "projects",
            "idle_projects",
            id,
            300,
            Risk::Safe,
            Action::RemoveDir(id.into()),
        );
        item.id = id.into();
        item
    }

    #[test]
    fn identifies_the_project_and_counts_only_freed_bytes() {
        let mut project = sample("worktree");
        project.children.push(sample("target"));
        let items = vec![project, sample("moved"), sample("failed")];
        let mut c = Cleanup::new(&items, &["target".into(), "moved".into(), "failed".into()]);
        c.record(&items, "target".into(), Step::Start);
        let (p, l) = c.current(&items).unwrap();
        assert_eq!(item_name(p, l), "worktree / target");
        assert_eq!(c.processed, 0);
        c.record(&items, "target".into(), Step::Ok);
        c.record(&items, "moved".into(), Step::Start);
        c.record(&items, "failed".into(), Step::Start);
        assert_eq!(c.active_count(), 2);
        c.record(&items, "failed".into(), Step::Fail);
        c.record(&items, "moved".into(), Step::Done);
        assert_eq!((c.total, c.processed, c.failed, c.freed), (3, 3, 1, 300));
        assert!(c.current(&items).is_none());
    }
}
