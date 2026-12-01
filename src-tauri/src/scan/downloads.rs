//! Old downloads: files and folders in Downloads nobody changed for 90 days.
//! They are the person's own files, so nothing is ticked and removal moves
//! them to the Trash.

use crate::model::{Action, Item, Reason, Risk};
use crate::util::{ago, days_since, dir_size};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

pub const IDLE_DAYS: u64 = 90;
const MIN: u64 = 1_000_000;

/// The Downloads folder. Linux can name it in another language
/// (`XDG_DOWNLOAD_DIR` in ~/.config/user-dirs.dirs). `None` when it is a link
/// out of home: the Trash step refuses files there, so nothing is listed.
pub fn dir(home: &Path) -> Option<PathBuf> {
    #[cfg(not(any(target_os = "macos", windows)))]
    let d = fs::read_to_string(home.join(".config/user-dirs.dirs")).ok().and_then(|t| parse_user_dirs(&t, home)).unwrap_or_else(|| home.join("Downloads"));
    #[cfg(any(target_os = "macos", windows))]
    let d = home.join("Downloads");
    let real_home = fs::canonicalize(home).ok()?;
    fs::canonicalize(&d).ok()?.starts_with(real_home).then_some(d)
}

/// `XDG_DOWNLOAD_DIR="$HOME/Downloads"` -> the path. Only folders inside home count.
pub fn parse_user_dirs(text: &str, home: &Path) -> Option<PathBuf> {
    let v = text.lines().find_map(|l| l.trim().strip_prefix("XDG_DOWNLOAD_DIR="))?.trim().trim_matches('"');
    let rel = v.strip_prefix("$HOME/")?;
    (!rel.is_empty() && !rel.split('/').any(|p| p == "..")).then(|| home.join(rel))
}

/// Last change, or when it arrived if that is later (browsers can keep the
/// server's date on a file downloaded today).
fn last_touched(p: &Path) -> Option<SystemTime> {
    let m = fs::symlink_metadata(p).ok()?;
    let arrived = m.created().ok();
    let changed = if m.is_dir() { super::leftovers::newest(p, 3, &mut 2000) } else { m.modified().ok() };
    changed.max(arrived)
}

/// Each entry in `dir` (1 MB or more) not touched for `IDLE_DAYS`.
pub fn find(dir: &Path, now: SystemTime, seen: &Mutex<HashSet<(u64, u64)>>) -> Vec<Item> {
    let Ok(rd) = fs::read_dir(dir) else { return vec![] };
    let mut items: Vec<Item> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            let ft = e.file_type().ok()?;
            if name.starts_with('.') || ft.is_symlink() || e.metadata().is_ok_and(|m| crate::util::cloud_only(&m)) {
                return None;
            }
            let days = days_since(last_touched(&p)?, now);
            if days < IDLE_DAYS {
                return None;
            }
            let size = if ft.is_dir() { dir_size(&p, seen) } else { crate::util::allocated(&e.metadata().ok()?) };
            if size < MIN {
                return None;
            }
            let mut it = Item::new("downloads", "downloads", name, size, Risk::Review, Action::TrashPaths(vec![p.clone()]))
                .at(&p)
                .meta(format!("Not changed {}", ago(days)))
                .why(vec![
                    Reason::ok(format!("Not changed {}", ago(days))),
                    Reason::bad("Your own download. Check it before you remove it."),
                    Reason::ok("Goes to the Trash, so you can undo"),
                ]);
            it.selected = false;
            Some(it)
        })
        .collect();
    items.sort_by_key(|i| std::cmp::Reverse(i.size));
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn finds_old_downloads_only() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("Downloads");
        fs::create_dir_all(d.join("old-folder")).unwrap();
        fs::write(d.join("old-folder/a.bin"), vec![1u8; 1_500_000]).unwrap();
        fs::write(d.join("old.iso"), vec![1u8; 2_000_000]).unwrap();
        fs::write(d.join("tiny.txt"), "x").unwrap();
        fs::write(d.join("new.zip"), vec![1u8; 2_000_000]).unwrap();
        fs::write(d.join(".hidden"), vec![1u8; 2_000_000]).unwrap();
        // "Now" is a year ahead; "new.zip" was changed in that future.
        let now = SystemTime::now() + Duration::from_secs(365 * 86_400);
        fs::File::options().write(true).open(d.join("new.zip")).unwrap().set_modified(now).unwrap();
        let seen = Mutex::new(HashSet::new());
        let items = find(&d, now, &seen);
        assert_eq!(items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["old.iso", "old-folder"]);
        assert!(items.iter().all(|i| !i.selected));
        assert_eq!(items[0].action, Action::TrashPaths(vec![d.join("old.iso")]));
    }

    #[test]
    #[cfg(unix)]
    fn a_downloads_link_out_of_home_is_skipped() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("home");
        let other = t.path().join("disk/Downloads");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&other).unwrap();
        std::os::unix::fs::symlink(&other, home.join("Downloads")).unwrap();
        assert_eq!(dir(&home), None, "the Trash step would refuse every item");
        fs::remove_file(home.join("Downloads")).unwrap();
        fs::create_dir_all(home.join("Downloads")).unwrap();
        assert_eq!(dir(&home), Some(home.join("Downloads")));
    }

    #[test]
    fn reads_the_download_folder_name() {
        let home = Path::new("/home/u");
        let text = "# comment\nXDG_DESKTOP_DIR=\"$HOME/Desktop\"\nXDG_DOWNLOAD_DIR=\"$HOME/Téléchargements\"\n";
        assert_eq!(parse_user_dirs(text, home), Some(home.join("Téléchargements")));
        assert_eq!(parse_user_dirs("XDG_DOWNLOAD_DIR=\"/tmp\"\n", home), None);
        assert_eq!(parse_user_dirs("XDG_DOWNLOAD_DIR=\"$HOME/../x\"\n", home), None);
        assert_eq!(parse_user_dirs("XDG_DOWNLOAD_DIR=\"$HOME/\"\n", home), None);
    }
}
