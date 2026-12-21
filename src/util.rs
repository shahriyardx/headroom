use std::collections::HashSet;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

pub const GB: u64 = 1_000_000_000;

/// Files looked at during the current scan, for the live counter.
// ponytail: one process-wide counter; reset at scan start, so two scans at once would share it.
pub static FILES: AtomicU64 = AtomicU64::new(0);

/// The user's home folder ($HOME, or the user profile folder on Windows).
pub fn home() -> PathBuf {
    std::env::home_dir().expect("no home folder")
}

pub fn ago(days: u64) -> String {
    match days {
        0 => "today".into(),
        1 => "1 day ago".into(),
        n => format!("{n} days ago"),
    }
}

pub fn days_since(t: SystemTime, now: SystemTime) -> u64 {
    now.duration_since(t).map(|d| d.as_secs() / 86_400).unwrap_or(0)
}

/// Whether a program can be started by name. On Windows only real `.exe`
/// files count: `.cmd` shims (npm, pnpm) would need a shell.
pub fn on_path(program: &str) -> bool {
    let file = if cfg!(windows) { format!("{program}.exe") } else { program.to_string() };
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(&file).is_file()))
        .unwrap_or(false)
}

/// A package name: letters, digits and `@._+-`, not starting with `-`.
/// (rpm names can have capitals: `NetworkManager`.)
pub fn valid_pkg(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"@._+-".contains(&b))
}

/// Time limit for read-only commands during a scan.
pub const SCAN_TIMEOUT: Duration = Duration::from_secs(20);

/// Run a program with an argument array, killing it after `limit`.
/// A hung tool (stuck docker daemon, locked cache) can never freeze Headroom.
pub fn run_for(program: &str, args: &[&str], limit: Duration) -> Result<Output, String> {
    let mut cmd = Command::new(program);
    // Windows: a console program started from a GUI app would flash a window.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // CREATE_NO_WINDOW
    let mut child = cmd
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    // Read both pipes while waiting: a program whose output fills the pipe
    // buffer would otherwise block forever.
    let drain = |pipe: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut buf);
            }
            buf
        })
    };
    let out = drain(child.stdout.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>));
    let err = drain(child.stderr.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() >= limit => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} timed out after {} s", limit.as_secs().max(1)));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(format!("{program}: {e}")),
        }
    };
    Ok(Output { status, stdout: out.join().unwrap_or_default(), stderr: err.join().unwrap_or_default() })
}

/// Run a program with an argument array. Returns stdout when it exits 0 in time.
pub fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = run_for(program, args, SCAN_TIMEOUT).ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Windows attributes of cloud placeholders (OneDrive, iCloud, a phone shown in
/// Explorer): offline, recall on open, recall on data access.
const OFFLINE: u32 = 0x1000;
const RECALL_ON_OPEN: u32 = 0x40000;
const RECALL_ON_DATA_ACCESS: u32 = 0x400000;

/// A cloud file kept online, or a cloud folder not listed yet. It takes no
/// space here, and reading it downloads it. A folder with only some files
/// online is still entered.
pub fn cloud_attrs(attrs: u32, dir: bool) -> bool {
    attrs & if dir { RECALL_ON_OPEN } else { OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS } != 0
}

/// See `cloud_attrs`. macOS marks iCloud files kept online as "dataless".
pub fn cloud_only(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    return cloud_attrs(std::os::windows::fs::MetadataExt::file_attributes(meta), meta.is_dir());
    #[cfg(target_os = "macos")]
    return std::os::macos::fs::MetadataExt::st_flags(meta) & 0x4000_0000 != 0;
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = meta;
        false
    }
}

/// Allocated bytes under `path`. Never follows symlinks, never counts or opens
/// cloud files kept online. Files with more than one hard link are counted once
/// per `seen` set (pnpm hard-links packages). Unreadable entries count as 0.
pub fn dir_size(path: &Path, seen: &Mutex<HashSet<(u64, u64)>>) -> u64 {
    fs::symlink_metadata(path).map(|m| size_of(path, &m, seen)).unwrap_or(0)
}

// Children use the folder listing's own data: on Windows that avoids opening every file.
fn size_of(path: &Path, meta: &fs::Metadata, seen: &Mutex<HashSet<(u64, u64)>>) -> u64 {
    if meta.file_type().is_symlink() || cloud_only(meta) {
        return 0;
    }
    if meta.is_file() {
        FILES.fetch_add(1, Ordering::Relaxed);
        return file_bytes(meta, seen);
    }
    if !meta.is_dir() {
        return 0;
    }
    let mut total = dir_bytes(meta);
    if let Ok(rd) = fs::read_dir(path) {
        for e in rd.flatten() {
            if let Ok(m) = e.metadata() {
                total += size_of(&e.path(), &m, seen);
            }
        }
    }
    total
}

/// Bytes a file takes on disk (its length on Windows; 0 for cloud files kept online).
pub fn allocated(meta: &fs::Metadata) -> u64 {
    if cloud_only(meta) {
        return 0;
    }
    #[cfg(unix)]
    return meta.blocks() * 512;
    #[cfg(not(unix))]
    return meta.len();
}

#[cfg(unix)]
fn file_bytes(meta: &fs::Metadata, seen: &Mutex<HashSet<(u64, u64)>>) -> u64 {
    if meta.nlink() > 1 && !seen.lock().unwrap().insert((meta.dev(), meta.ino())) {
        return 0;
    }
    allocated(meta)
}

// ponytail: no hard-link dedupe on Windows (std has no stable file id there); pnpm links get counted twice.
#[cfg(not(unix))]
fn file_bytes(meta: &fs::Metadata, _seen: &Mutex<HashSet<(u64, u64)>>) -> u64 {
    allocated(meta)
}

fn dir_bytes(meta: &fs::Metadata) -> u64 {
    if cfg!(unix) { allocated(meta) } else { 0 }
}

fn parse_size(text: &str, units: &[(&str, f64)]) -> u64 {
    let s = text.trim();
    let split = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(s.len());
    let (num, unit) = s.split_at(split);
    let Ok(n) = num.parse::<f64>() else { return 0 };
    units
        .iter()
        .find(|(u, _)| *u == unit.trim())
        .map(|(_, m)| (n * m).round() as u64)
        .unwrap_or(0)
}

/// "10.44GB (63%)" -> bytes. Docker prints decimal units.
pub fn parse_docker_size(s: &str) -> u64 {
    let first = s.split_whitespace().next().unwrap_or("");
    parse_size(
        first,
        &[("B", 1.0), ("kB", 1e3), ("KB", 1e3), ("MB", 1e6), ("GB", 1e9), ("TB", 1e12)],
    )
}

/// "... take up 3.9G in the file system." -> bytes (binary units).
pub fn parse_journal_usage(s: &str) -> u64 {
    let Some(rest) = s.split("take up ").nth(1) else { return 0 };
    let tok = rest.split_whitespace().next().unwrap_or("");
    parse_size(
        tok,
        &[("B", 1.0), ("K", 1024.0), ("M", 1048576.0), ("G", 1073741824.0), ("T", 1099511627776.0)],
    )
}

/// "431.10 MiB" -> bytes (pacman's binary units).
pub fn parse_iec(s: &str) -> u64 {
    parse_size(
        s,
        &[("B", 1.0), ("KiB", 1024.0), ("MiB", 1048576.0), ("GiB", 1073741824.0), ("TiB", 1099511627776.0)],
    )
}

/// "... (disk space saved: 1.09 GiB)" -> bytes.
pub fn parse_paccache_saved(s: &str) -> u64 {
    let Some(rest) = s.split("disk space saved: ").nth(1) else { return 0 };
    parse_iec(rest.split(')').next().unwrap_or(""))
}

/// Whether nothing in `p` (a file or a whole folder) changed since `cutoff`.
/// Only a check that saw everything says yes: a tree too deep or too big to
/// walk quickly counts as changed, so it is never deleted on a guess.
pub fn untouched_since(p: &Path, cutoff: SystemTime) -> bool {
    fn walk(p: &Path, cutoff: SystemTime, depth: u32, budget: &mut u32) -> bool {
        let Ok(m) = fs::symlink_metadata(p) else { return false };
        if m.modified().map_or(true, |t| t > cutoff) {
            return false;
        }
        if !m.is_dir() {
            return true;
        }
        if depth == 0 {
            return false;
        }
        let Ok(rd) = fs::read_dir(p) else { return false };
        for e in rd.flatten() {
            if *budget == 0 {
                return false;
            }
            *budget -= 1;
            if !walk(&e.path(), cutoff, depth - 1, budget) {
                return false;
            }
        }
        true
    }
    walk(p, cutoff, 6, &mut 5000)
}

#[cfg(test)]
mod untouched_tests {
    use super::*;

    #[test]
    fn only_fully_checked_old_trees_count() {
        let t = tempfile::tempdir().unwrap();
        let past = SystemTime::now() - Duration::from_secs(10 * 86_400);
        let cutoff = SystemTime::now() - Duration::from_secs(86_400);
        let old = |p: &Path| fs::File::open(p).unwrap().set_modified(past).unwrap();
        // old/a/f: everything old -> true
        fs::create_dir_all(t.path().join("old/a")).unwrap();
        fs::write(t.path().join("old/a/f"), "x").unwrap();
        for p in ["old/a/f", "old/a", "old"] { old(&t.path().join(p)); }
        assert!(untouched_since(&t.path().join("old"), cutoff));
        // a new file deep inside -> false
        fs::create_dir_all(t.path().join("busy/a/b")).unwrap();
        fs::write(t.path().join("busy/a/b/f"), "x").unwrap();
        for p in ["busy/a/b", "busy/a", "busy"] { old(&t.path().join(p)); }
        assert!(!untouched_since(&t.path().join("busy"), cutoff));
        // deeper than the check goes -> not known to be old -> false
        let deep = t.path().join("deep/1/2/3/4/5/6/7/8/9");
        fs::create_dir_all(&deep).unwrap();
        let mut p = deep.clone();
        loop { old(&p); if p == t.path().join("deep") { break; } p = p.parent().unwrap().to_path_buf(); }
        assert!(!untouched_since(&t.path().join("deep"), cutoff));
        // a single old file -> true
        fs::write(t.path().join("x.tmp"), "x").unwrap();
        old(&t.path().join("x.tmp"));
        assert!(untouched_since(&t.path().join("x.tmp"), cutoff));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::fs;
    use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
    use std::sync::Mutex;

    #[test]
    fn parses_docker_sizes() {
        assert_eq!(parse_docker_size("10.44GB (63%)"), 10_440_000_000);
        assert_eq!(parse_docker_size("8.192kB"), 8_192);
        assert_eq!(parse_docker_size("215.2MB"), 215_200_000);
        assert_eq!(parse_docker_size("0B"), 0);
        assert_eq!(parse_docker_size("N/A"), 0);
    }

    #[test]
    fn parses_journal_usage() {
        let s = "Archived and active journals take up 3.9G in the file system.";
        assert_eq!(parse_journal_usage(s), (3.9f64 * 1073741824.0).round() as u64);
        assert_eq!(parse_journal_usage("nonsense"), 0);
    }

    #[test]
    fn parses_paccache_saved() {
        let s = "==> finished dry run: 53 candidates (disk space saved: 1.09 GiB)";
        assert_eq!(parse_paccache_saved(s), (1.09f64 * 1073741824.0).round() as u64);
        assert_eq!(parse_paccache_saved("==> no candidate packages found for pruning"), 0);
    }

    #[test]
    fn cloud_placeholders_are_not_on_disk() {
        assert!(cloud_attrs(0x400000, false), "OneDrive or phone file kept online");
        assert!(cloud_attrs(0x1000, false), "offline file");
        assert!(!cloud_attrs(0x20 | 0x400, false), "local file with a reparse point");
        assert!(cloud_attrs(0x40000, true), "folder not listed yet");
        assert!(!cloud_attrs(0x400000, true), "folder with some local files is still entered");
    }

    #[test]
    fn ago_reads_well() {
        assert_eq!(ago(0), "today");
        assert_eq!(ago(1), "1 day ago");
        assert_eq!(ago(41), "41 days ago");
    }

    #[test]
    fn dir_size_skips_symlinks_and_counts_hardlinks_once() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("d");
        fs::create_dir(&d).unwrap();
        fs::write(d.join("a"), vec![1u8; 100_000]).unwrap();
        fs::hard_link(d.join("a"), d.join("b")).unwrap();
        symlink(t.path(), d.join("loop")).unwrap(); // points back up: must not be followed
        let seen = Mutex::new(HashSet::new());
        let one = fs::metadata(d.join("a")).unwrap().blocks() * 512;
        let dir = fs::symlink_metadata(&d).unwrap().blocks() * 512;
        assert_eq!(dir_size(&d, &seen), one + dir);
    }

    #[test]
    fn dir_size_survives_unreadable_dirs() {
        let t = tempfile::tempdir().unwrap();
        let locked = t.path().join("locked");
        fs::create_dir(&locked).unwrap();
        fs::write(locked.join("f"), b"x").unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let seen = Mutex::new(HashSet::new());
        let _ = dir_size(t.path(), &seen); // must not panic
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn commands_are_stopped_after_their_time_limit() {
        let t = std::time::Instant::now();
        let r = run_for("sleep", &["5"], std::time::Duration::from_millis(200));
        assert!(r.unwrap_err().contains("timed out"));
        assert!(t.elapsed() < std::time::Duration::from_secs(2));
        let ok = run_for("echo", &["hi"], std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(String::from_utf8_lossy(&ok.stdout).trim(), "hi");
    }

    #[test]
    fn large_command_output_does_not_block() {
        // More output than a pipe holds (64 KB): the runner must read while it waits.
        let out = run_for("head", &["-c", "2000000", "/dev/zero"], std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(out.stdout.len(), 2_000_000);
    }
}
