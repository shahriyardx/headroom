use crate::model::{Action, Item, Reason, Risk};
#[allow(unused_imports)]
use crate::util::{dir_size, on_path, output, parse_journal_usage, parse_paccache_saved};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

pub const JOURNAL_KEEP: u64 = 200 * 1024 * 1024;

pub fn logs_item(usage: &str) -> Option<Item> {
    let size = parse_journal_usage(usage).saturating_sub(JOURNAL_KEEP);
    (size > 0).then(|| {
        Item::new("logs", "logs", "System logs", size, Risk::Safe, Action::Root("journalctl --vacuum-size=200M"))
            .meta("Keeps the newest 200 MB")
            .why(vec![Reason::ok("Only old log entries are removed"), Reason::ok("The newest 200 MB are kept")])
    })
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn scan_logs(_home: &Path, _seen: &Mutex<HashSet<(u64, u64)>>) -> Option<Item> {
    logs_item(&output("journalctl", &["--disk-usage"])?)
}

/// macOS: logs apps write in ~/Library/Logs.
#[cfg(target_os = "macos")]
pub fn scan_logs(home: &Path, seen: &Mutex<HashSet<(u64, u64)>>) -> Option<Item> {
    let dir = home.join("Library/Logs");
    let size = dir_size(&dir, seen);
    (size >= 1_000_000).then(|| {
        Item::new("logs", "logs", "App logs", size, Risk::Safe, Action::EmptyDirs(vec![dir.clone()]))
            .at(&dir)
            .meta("Log files your apps wrote")
            .why(vec![Reason::ok("Apps write new logs when they need them")])
    })
}

pub fn packages_item(dry_run: &str) -> Option<Item> {
    let size = parse_paccache_saved(dry_run);
    (size > 0).then(|| {
        Item::new("packages", "packages", "Old package versions", size, Risk::Safe, Action::Root("paccache -rk2"))
            .meta("Keeps the 2 newest versions of each package")
            .why(vec![
                Reason::ok("Installed packages are not touched"),
                Reason::ok("The 2 newest versions stay, so you can roll back"),
            ])
    })
}

/// Windows: memory dumps apps leave when they crash.
#[cfg(windows)]
pub fn scan_logs(home: &Path, seen: &Mutex<HashSet<(u64, u64)>>) -> Option<Item> {
    let dir = home.join(r"AppData\Local\CrashDumps");
    let size = dir_size(&dir, seen);
    (size >= 1_000_000).then(|| {
        Item::new("logs", "logs", "Crash dumps", size, Risk::Safe, Action::EmptyDirs(vec![dir.clone()]))
            .at(&dir)
            .meta("Memory dumps from apps that crashed")
            .why(vec![Reason::ok("Only useful to debug old crashes")])
    })
}

/// Windows has no package cache Headroom cleans.
#[cfg(windows)]
pub fn scan_packages(_seen: &Mutex<HashSet<(u64, u64)>>) -> Option<Item> {
    None
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn scan_packages(_seen: &Mutex<HashSet<(u64, u64)>>) -> Option<Item> {
    if !on_path("paccache") {
        return None;
    }
    packages_item(&output("paccache", &["-dk2"])?)
}

/// macOS: Homebrew's download cache and old versions (`brew cleanup`).
#[cfg(target_os = "macos")]
pub fn scan_packages(seen: &Mutex<HashSet<(u64, u64)>>) -> Option<Item> {
    if !on_path("brew") {
        return None;
    }
    let cache = std::path::PathBuf::from(output("brew", &["--cache"])?.trim());
    let size = dir_size(&cache, seen);
    (size >= 1_000_000).then(|| {
        Item::new("packages", "packages", "Homebrew downloads", size, Risk::Safe, Action::Run("brew".into(), vec!["cleanup".into(), "--prune=all".into(), "-s".into()]))
            .at(&cache)
            .meta("Old downloads and versions")
            .why(vec![Reason::ok("Installed formulae and casks are not touched"), Reason::ok("Homebrew downloads them again if needed")])
    })
}

/// Windows: the Recycle Bins of all drives.
#[cfg(windows)]
pub fn scan_trash(_home: &Path, _seen: &Mutex<HashSet<(u64, u64)>>) -> Option<Item> {
    let (size, count) = crate::win::recycle_bin()?;
    (size >= 1_000_000).then(|| {
        Item::new("trash", "trash", "Recycle Bin", size, Risk::Safe, Action::EmptyRecycleBin)
            .meta(format!("{count} deleted item{}", if count == 1 { "" } else { "s" }))
            .why(vec![Reason::ok("You already deleted these files")])
    })
}

#[cfg(not(windows))]
pub fn scan_trash(home: &Path, seen: &Mutex<HashSet<(u64, u64)>>) -> Option<Item> {
    #[cfg(target_os = "macos")]
    let (base, dirs) = (home.join(".Trash"), vec![home.join(".Trash")]);
    #[cfg(not(target_os = "macos"))]
    let (base, dirs) = {
        let base = home.join(".local/share/Trash");
        let dirs = vec![base.join("files"), base.join("info")];
        (base, dirs)
    };
    let size: u64 = dirs.iter().filter(|d| d.is_dir()).map(|d| dir_size(d, seen)).sum();
    (size >= 1_000_000).then(|| {
        Item::new("trash", "trash", "Trash", size, Risk::Safe, Action::EmptyDirs(dirs))
            .at(&base)
            .meta("Files you already deleted")
            .why(vec![Reason::ok("You already deleted these files")])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn logs_keep_200_mb() {
        let it = logs_item("Archived and active journals take up 3.9G in the file system.").unwrap();
        assert_eq!(it.size, (3.9f64 * 1073741824.0).round() as u64 - JOURNAL_KEEP);
        assert_eq!(it.action, Action::Root("journalctl --vacuum-size=200M"));
        assert!(logs_item("Archived and active journals take up 120.0M in the file system.").is_none());
    }

    #[test]
    fn packages_from_dry_run() {
        let it = packages_item("==> finished dry run: 53 candidates (disk space saved: 1.09 GiB)").unwrap();
        assert_eq!(it.action, Action::Root("paccache -rk2"));
        assert!(packages_item("==> no candidate packages found for pruning").is_none());
    }

    #[test]
    fn trash_covers_files_and_info() {
        let t = tempfile::tempdir().unwrap();
        let base = t.path().join(".local/share/Trash");
        fs::create_dir_all(base.join("files")).unwrap();
        fs::create_dir_all(base.join("info")).unwrap();
        fs::write(base.join("files/old.iso"), vec![1u8; 2_000_000]).unwrap();
        let seen = Mutex::new(HashSet::new());
        let it = scan_trash(t.path(), &seen).unwrap();
        assert_eq!(it.action, Action::EmptyDirs(vec![base.join("files"), base.join("info")]));
        assert!(it.selected);
    }
}
