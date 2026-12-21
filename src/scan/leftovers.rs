//! Leftovers: settings and data folders from apps that are no longer installed.
//! Headroom only guesses from folder names, so every item needs a look, nothing is
//! ticked, and removal moves the folder to the Trash.

use crate::model::{Action, Item, Reason, Risk};
use crate::util::{ago, days_since, dir_size};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

/// Folders untouched for this long count as abandoned.
pub const IDLE_DAYS: u64 = 90;
const MIN: u64 = 1_000_000;

/// Where apps keep settings and data.
pub fn roots(home: &Path) -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    return vec![home.join("Library/Application Support"), home.join("Library/Containers")];
    #[cfg(windows)]
    return vec![home.join(r"AppData\Roaming"), home.join(r"AppData\Local"), home.join(r"AppData\LocalLow")];
    #[cfg(not(any(target_os = "macos", windows)))]
    return vec![home.join(".config"), home.join(".local/share"), home.join(".local/state")];
}

/// Lower-case letters and digits only: "Google Chrome" and "google-chrome" match.
pub fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Whether a folder name belongs to something installed (`claimed`, normalised):
/// the same name, or one starts with the other (5+ letters, "code" never claims "codecs").
pub fn is_claimed(name: &str, claimed: &HashSet<String>) -> bool {
    let n = norm(name);
    if n.is_empty() || claimed.contains(&n) {
        return true;
    }
    claimed.iter().any(|c| (c.len() >= 5 && n.starts_with(c.as_str())) || (n.len() >= 5 && c.starts_with(n.as_str())))
}

/// Folder names on macOS that can be leftovers: reverse-DNS app ids only
/// (`com.vendor.App`), never Apple's own. Plain names there are mostly macOS's.
pub fn mac_candidate(name: &str) -> bool {
    name.matches('.').count() >= 2 && !name.starts_with("com.apple.") && !name.starts_with("group.com.apple.")
}

/// The newest change time in a folder, looking `depth` levels down and at most
/// `budget` entries. Works on a file too (its own time).
pub fn newest(dir: &Path, depth: u32, budget: &mut u32) -> Option<SystemTime> {
    let mut best = fs::metadata(dir).and_then(|m| m.modified()).ok();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let Ok(ft) = e.file_type() else { continue };
        let t = if ft.is_dir() && depth > 0 { newest(&e.path(), depth - 1, budget) } else { e.metadata().ok().and_then(|m| m.modified().ok()) };
        best = best.max(t);
    }
    best
}

/// Unclaimed folders in `roots` not changed for `IDLE_DAYS`, 1 MB or more.
/// `candidate` limits which names are considered at all (see `mac_candidate`).
pub fn find(roots: &[PathBuf], claimed: &HashSet<String>, candidate: &dyn Fn(&str) -> bool, home: &Path, now: SystemTime, seen: &Mutex<HashSet<(u64, u64)>>) -> Vec<Item> {
    let mut items = vec![];
    for root in roots {
        let Ok(rd) = fs::read_dir(root) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !e.file_type().map(|t| t.is_dir()).unwrap_or(false) || !candidate(&name) || is_claimed(&name, claimed) {
                continue;
            }
            let p = e.path();
            let Some(days) = newest(&p, 3, &mut 5000).map(|t| days_since(t, now)) else { continue };
            if days < IDLE_DAYS {
                continue;
            }
            let size = dir_size(&p, seen);
            if size < MIN {
                continue;
            }
            let shown = root.strip_prefix(home).map(|r| format!("~/{}", r.display())).unwrap_or_else(|_| root.display().to_string());
            let mut it = Item::new("leftovers", "leftovers", name, size, Risk::Review, Action::TrashPaths(vec![p.clone()]))
                .at(&p)
                .meta(format!("{shown} · not changed {}", ago(days)))
                .why(vec![
                    Reason::ok(format!("Not changed {}", ago(days))),
                    Reason::ok("No installed app or command has this name"),
                    Reason::bad("Headroom guesses from the name. Check it before you remove it."),
                ]);
            it.selected = false;
            items.push(it);
        }
    }
    items.sort_by(|a, b| b.size.cmp(&a.size));
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn names_match_loosely_but_not_too_loosely() {
        let claimed: HashSet<String> = ["googlechrome", "code", "spotify"].iter().map(|s| s.to_string()).collect();
        assert!(is_claimed("google-chrome", &claimed));
        assert!(is_claimed("Google Chrome Beta", &claimed));
        assert!(is_claimed("Code", &claimed));
        assert!(!is_claimed("codecs", &claimed), "short names only match exactly");
        assert!(is_claimed("spotify-launcher", &claimed));
        assert!(!is_claimed("OldEditor", &claimed));
    }

    #[test]
    fn mac_only_considers_app_ids() {
        assert!(mac_candidate("com.tinyspeck.slackmacgap"));
        assert!(!mac_candidate("com.apple.Safari"));
        assert!(!mac_candidate("AddressBook"));
    }

    #[test]
    fn finds_old_unclaimed_folders_only() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path();
        let cfg = home.join(".config");
        for (d, kb) in [("oldeditor", 2000), ("spotify", 2000), ("tiny", 10), ("fresh", 2000)] {
            fs::create_dir_all(cfg.join(d)).unwrap();
            fs::write(cfg.join(d).join("f"), vec![1u8; kb * 1024]).unwrap();
        }
        let claimed: HashSet<String> = ["spotify".to_string()].into();
        // "Now" is a year ahead, except "fresh" was just touched in that future.
        let now = SystemTime::now() + Duration::from_secs(365 * 86_400);
        let f = fs::File::options().write(true).open(cfg.join("fresh/f")).unwrap();
        f.set_modified(now).unwrap();
        let seen = Mutex::new(HashSet::new());
        let items = find(&[cfg.clone()], &claimed, &|_| true, home, now, &seen);
        assert_eq!(items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["oldeditor"]);
        assert!(!items[0].selected);
        assert_eq!(items[0].action, Action::TrashPaths(vec![cfg.join("oldeditor")]));
    }
}
