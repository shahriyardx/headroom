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

/// Windows: memory dumps apps leave when they crash, and Windows' error reports.
#[cfg(windows)]
pub fn scan_logs(home: &Path, seen: &Mutex<HashSet<(u64, u64)>>) -> Vec<Item> {
    let dir = home.join(r"AppData\Local\CrashDumps");
    let size = dir_size(&dir, seen);
    let dumps = (size >= 1_000_000).then(|| {
        Item::new("logs", "logs", "Crash dumps", size, Risk::Safe, Action::EmptyDirs(vec![dir.clone()]))
            .at(&dir)
            .meta("Memory dumps from apps that crashed")
            .why(vec![Reason::ok("Only useful to debug old crashes")])
    });
    dumps.into_iter().chain(error_reports_item(&home.join(r"AppData\Local\Microsoft\Windows\WER"), seen)).collect()
}

/// Windows Error Reporting's saved and queued reports.
#[cfg(any(windows, test))]
pub fn error_reports_item(wer: &Path, seen: &Mutex<HashSet<(u64, u64)>>) -> Option<Item> {
    let dirs: Vec<_> = ["ReportArchive", "ReportQueue"].iter().map(|d| wer.join(d)).filter(|d| d.is_dir()).collect();
    let size: u64 = dirs.iter().map(|d| dir_size(d, seen)).sum();
    (size >= 1_000_000).then(|| {
        Item::new("logs", "error_reports", "Error reports", size, Risk::Safe, Action::EmptyDirs(dirs))
            .at(wer)
            .meta("Reports Windows made when apps stopped working")
            .why(vec![Reason::ok("Windows already sent or no longer needs them")])
    })
}

/// Size of the entries in `dir` not changed for `days` (what `EmptyOld` removes).
#[cfg(any(windows, test))]
pub fn old_size(dir: &Path, days: u64, now: std::time::SystemTime, seen: &Mutex<HashSet<(u64, u64)>>) -> u64 {
    let cutoff = now - std::time::Duration::from_secs(days * 86_400);
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| crate::util::untouched_since(p, cutoff))
        .map(|p| if p.is_dir() { dir_size(&p, seen) } else { p.metadata().map(|m| crate::util::allocated(&m)).unwrap_or(0) })
        .sum()
}

/// Temporary files older than a day. Newer ones may belong to running apps.
#[cfg(any(windows, test))]
pub fn temp_item(dir: &Path, now: std::time::SystemTime, seen: &Mutex<HashSet<(u64, u64)>>) -> Option<Item> {
    let size = old_size(dir, 1, now, seen);
    (size >= 1_000_000).then(|| {
        Item::new("packages", "temp", "Temporary files", size, Risk::Safe, Action::EmptyOld(vec![dir.to_path_buf()], 1))
            .at(dir)
            .meta("Older than a day")
            .why(vec![Reason::ok("Apps leave these behind after installs and updates"), Reason::ok("Files from the last day and files in use stay")])
    })
}

/// Stops the update service, removes downloaded updates, starts it again.
/// Runs with the admin prompt. No double quotes: it is passed in quotes.
#[cfg(windows)]
/// A failed delete stops it with an error (so it is not counted as freed); the
/// service starts again either way.
pub const WIN_UPDATE_CLEAN: &str = "Stop-Service wuauserv -Force; try { Remove-Item $env:SystemRoot\\SoftwareDistribution\\Download\\* -Recurse -Force -EA Stop } finally { Start-Service wuauserv }";

/// Windows: temporary files, and updates Windows already installed.
#[cfg(windows)]
pub fn scan_packages(seen: &Mutex<HashSet<(u64, u64)>>) -> Vec<Item> {
    let home = crate::util::home();
    let mut out: Vec<Item> = temp_item(&home.join(r"AppData\Local\Temp"), std::time::SystemTime::now(), seen).into_iter().collect();
    let root = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap_or_else(|| r"C:\Windows".into());
    let dl = root.join(r"SoftwareDistribution\Download");
    let size = dir_size(&dl, seen);
    if size >= 1_000_000 {
        out.push(
            Item::new("packages", "win_update", "Windows Update downloads", size, Risk::Safe, Action::Root(WIN_UPDATE_CLEAN))
                .at(&dl)
                .meta("Updates Windows already installed")
                .why(vec![Reason::ok("Windows downloads them again if it needs them"), Reason::ok("Needs admin rights")]),
        );
    }
    out
}

/// Linux: old pacman package versions, old snap versions, unused Flatpak runtimes.
#[cfg(not(any(target_os = "macos", windows)))]
pub fn scan_packages(_seen: &Mutex<HashSet<(u64, u64)>>) -> Vec<Item> {
    let mut out = vec![];
    if on_path("paccache") {
        out.extend(output("paccache", &["-dk2"]).and_then(|o| packages_item(&o)));
    }
    if on_path("snap") {
        let old = parse_snap_disabled(&output("snap", &["list", "--all"]).unwrap_or_default());
        let size: u64 = old.iter().filter_map(|(n, r)| std::fs::metadata(format!("/var/lib/snapd/snaps/{n}_{r}.snap")).ok()).map(|m| m.len()).sum();
        if size >= 1_000_000 {
            out.push(
                Item::new("packages", "snap_old", "Old snap versions", size, Risk::Safe, Action::Root(SNAP_OLD))
                    .meta(format!("{} old version{}", old.len(), if old.len() == 1 { "" } else { "s" }))
                    .why(vec![Reason::ok("Snap keeps these after updates, switched off"), Reason::ok("The version you use stays")]),
            );
        }
    }
    if on_path("flatpak") {
        // `yes n` answers its prompt: it lists what it would remove and stops
        // (exit 1, so `true` keeps the listing).
        let prompt = output("sh", &["-c", "yes n | flatpak uninstall --unused 2>&1; true"]).unwrap_or_default();
        let size = flatpak_unused_size(&prompt, &output("flatpak", &["list", "--columns=ref,size"]).unwrap_or_default());
        if size >= 1_000_000 {
            out.push(
                Item::new("packages", "flatpak_unused", "Unused Flatpak runtimes", size, Risk::Safe, Action::Run("flatpak".into(), vec!["uninstall".into(), "--unused".into(), "-y".into(), "--noninteractive".into()]))
                    .meta("No installed app needs them")
                    .why(vec![Reason::ok("Left behind when apps were removed or updated"), Reason::ok("Flatpak installs them again if an app needs them")]),
            );
        }
    }
    out
}

#[cfg(any(target_os = "linux", test))]
/// Removes switched-off revisions of snaps that also have an active one (a snap
/// the user switched off has no active revision and is kept). Fixed text, run as root.
pub const SNAP_OLD: &str = r#"snap list --all | awk 'NR>1 { if ($NF ~ /(^|,)disabled(,|$)/) old[$1" "$3]=$1; else on[$1]=1 } END { for (k in old) if (old[k] in on) print k }' | while read -r n r; do snap remove "$n" --revision="$r"; done"#;

#[cfg(any(target_os = "linux", test))]
/// `snap list --all` -> (name, revision) of switched-off (old) revisions.
pub fn parse_snap_disabled(text: &str) -> Vec<(String, String)> {
    let rows: Vec<(&str, &str, bool)> = text
        .lines()
        .skip(1)
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            (w.len() >= 6).then(|| (w[0], w[2], w[w.len() - 1].split(',').any(|n| n == "disabled")))
        })
        .collect();
    // Only snaps that also have an active revision: the same rule as SNAP_OLD.
    rows.iter()
        .filter(|(n, _, off)| *off && rows.iter().any(|(m, _, o)| m == n && !o))
        .map(|(n, r, _)| (n.to_string(), r.to_string()))
        .collect()
}

#[cfg(any(target_os = "linux", test))]
/// "763.9 kB" -> bytes (Flatpak's units are powers of 1000).
pub fn parse_si(s: &str) -> u64 {
    let num: String = s.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let unit = s[num.len()..].trim_start_matches(|c: char| !c.is_ascii_alphabetic());
    let mult = match unit.chars().next() {
        Some('k') | Some('K') => 1e3,
        Some('M') => 1e6,
        Some('G') => 1e9,
        Some('T') => 1e12,
        _ => 1.0,
    };
    (num.parse::<f64>().unwrap_or(0.0) * mult).round() as u64
}

#[cfg(any(target_os = "linux", test))]
/// The listed size of the runtimes `flatpak uninstall --unused` would remove.
/// `prompt` is its listing (" 1.\t\tID\tBranch\tOp"), `list` is `flatpak list --columns=ref,size`.
pub fn flatpak_unused_size(prompt: &str, list: &str) -> u64 {
    let unused: Vec<(&str, &str)> = prompt
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').map(str::trim).filter(|f| !f.is_empty()).collect();
            let numbered = f.first().is_some_and(|n| n.ends_with('.') && n[..n.len() - 1].bytes().all(|b| b.is_ascii_digit()));
            (numbered && f.len() >= 3).then(|| (f[1], f[2]))
        })
        .collect();
    list.lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(r, _)| unused.iter().any(|(id, branch)| r.starts_with(&format!("{id}/")) && r.ends_with(&format!("/{branch}"))))
        .map(|(_, size)| parse_si(size))
        .sum()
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
    fn windows_temp_and_error_reports() {
        let t = tempfile::tempdir().unwrap();
        let temp = t.path().join("Temp");
        fs::create_dir_all(temp.join("setup-old")).unwrap();
        fs::write(temp.join("setup-old/a.msi"), vec![1u8; 2_000_000]).unwrap();
        fs::write(temp.join("fresh.tmp"), vec![1u8; 3_000_000]).unwrap();
        let seen = Mutex::new(HashSet::new());
        let now = std::time::SystemTime::now() + std::time::Duration::from_secs(2 * 86_400);
        fs::File::options().write(true).open(temp.join("fresh.tmp")).unwrap().set_modified(now).unwrap();
        let it = temp_item(&temp, now, &seen).unwrap();
        assert!(it.size >= 2_000_000 && it.size < 3_000_000, "only the old setup counts");
        assert_eq!(it.action, Action::EmptyOld(vec![temp.clone()], 1));
        let wer = t.path().join("WER");
        fs::create_dir_all(wer.join("ReportArchive/x")).unwrap();
        fs::write(wer.join("ReportArchive/x/r.wer"), vec![1u8; 2_000_000]).unwrap();
        let er = error_reports_item(&wer, &seen).unwrap();
        assert_eq!((er.area, er.group), ("logs", "error_reports"));
        assert_eq!(er.action, Action::EmptyDirs(vec![wer.join("ReportArchive")]));
    }

    #[test]
    fn old_snap_revisions() {
        let list = "Name    Version   Rev    Tracking       Publisher   Notes\n\
                    core20  20230801  2015   latest/stable  canonical✓  base,disabled\n\
                    core20  20240111  2182   latest/stable  canonical✓  base\n\
                    firefox 120.0     3504   latest/stable  mozilla✓    disabled\n\
                    firefox 121.0     3600   latest/stable  mozilla✓    -\n\
                    spotify 1.2       80     latest/stable  spotify✓    disabled\n";
        // spotify was switched off on purpose: its only revision is not an old one.
        assert_eq!(parse_snap_disabled(list), vec![("core20".to_string(), "2015".to_string()), ("firefox".to_string(), "3504".to_string())]);
        assert!(parse_snap_disabled("No snaps are installed yet.").is_empty());
    }

    #[test]
    fn unused_flatpak_runtimes() {
        let prompt = "\n\n 1.\t   \torg.freedesktop.Platform.openh264\t2.4.1\tr\n 2.\t   \torg.gnome.Platform\t46\tr\n\nProceed with these changes to the system installation? [Y/n]: n\n";
        let list = "org.freedesktop.Platform.openh264/x86_64/2.4.1\t763.9\u{a0}kB\norg.freedesktop.Platform.openh264/x86_64/2.5.1\t789.5 kB\norg.gnome.Platform/x86_64/46\t1.2?GB\n";
        assert_eq!(flatpak_unused_size(prompt, list), 763_900 + 1_200_000_000);
        assert_eq!(flatpak_unused_size("Nothing unused to uninstall\n", list), 0);
        assert_eq!(parse_si("12 B"), 12);
        assert_eq!(parse_si("1.5 MB"), 1_500_000);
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
