use crate::model::{Action, Item, Reason, Risk};
use crate::rules::{classify, fact_reasons, Facts};
use crate::util::{ago, cloud_only, days_since, dir_size, FILES, GB};
use git2::{Repository, StatusOptions};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashSet};
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const TARGETS: [&str; 6] = ["node_modules", ".venv", "venv", ".next", ".turbo", "target"];
const MARKERS: [&str; 5] = ["package.json", "pyproject.toml", "requirements.txt", "Cargo.toml", "turbo.json"];

#[derive(Default)]
pub struct Walk {
    pub targets: Vec<PathBuf>,
    pub large_files: Vec<PathBuf>,
    /// Every file of 1 MB or more with its size, for the duplicate check.
    pub files: Vec<(PathBuf, u64)>,
}

/// Folders directly in home that hold app data, not projects.
#[cfg(target_os = "macos")]
const SKIP_AT_HOME: &[&str] = &["Library", "Applications"];
// CrossDevice: a phone's files shown through Phone Link. Removing them there
// would remove them from the phone.
#[cfg(windows)]
const SKIP_AT_HOME: &[&str] = &["AppData", "CrossDevice"];
#[cfg(not(any(target_os = "macos", windows)))]
const SKIP_AT_HOME: &[&str] = &[];

/// Folders at the top of another drive that hold Windows and installed
/// programs and games, not the user's own files.
const SKIP_AT_DRIVE: &[&str] = &["Program Files", "Program Files (x86)", "ProgramData", "Windows", "WindowsApps", "XboxGames", "SteamLibrary", "Recovery"];

/// Windows marks its own files (pagefile.sys, System Volume Information,
/// $Recycle.Bin) as both hidden and system.
#[cfg(windows)]
fn system_owned(e: &fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    e.metadata().is_ok_and(|m| m.file_attributes() & 0x6 == 0x6)
}
#[cfg(not(windows))]
fn system_owned(_: &fs::DirEntry) -> bool {
    false
}

/// Walk `root` once. Skips hidden directories (except target names), never follows
/// symlinks, silently skips unreadable directories, and does not descend into
/// qualifying target folders. Calls `tick(files_seen, current_dir)` at most every
/// 50 ms, and once at the end.
pub fn walk(root: &Path, tick: &dyn Fn(u64, &Path)) -> Walk {
    let mut w = Walk { targets: vec![], large_files: vec![], files: vec![] };
    // A drive (D:\) has no parent; home has.
    let skip_at_root = if root.parent().is_none() { SKIP_AT_DRIVE } else { SKIP_AT_HOME };
    let mut stack = vec![root.to_path_buf()];
    let mut last = Instant::now();
    let mut current = root.to_path_buf();
    // Stay on the home folder's own disk: skip network drives and other mounts
    // inside it. (Windows: links and junctions are never entered, see is_dir below.)
    #[cfg(unix)]
    let same_disk = {
        let root_dev = fs::metadata(root).map(|m| m.dev()).unwrap_or(0);
        move |e: &fs::DirEntry| e.metadata().map(|m| m.dev() == root_dev).unwrap_or(false)
    };
    #[cfg(not(unix))]
    let same_disk = |_: &fs::DirEntry| true;
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if system_owned(&e) {
                continue;
            }
            if ft.is_dir() {
                if TARGETS.contains(&name.as_str()) {
                    // Never look inside a build folder, even one that is not a
                    // project's: packages inside it are not projects.
                    if qualifies(&path, &name) {
                        w.targets.push(path);
                    }
                } else if (dir == root && skip_at_root.iter().any(|n| n.eq_ignore_ascii_case(&name))) || name.eq_ignore_ascii_case("steamapps") {
                    // App data, programs and games, not the user's files.
                } else if !name.starts_with('.') && same_disk(&e) && !e.metadata().is_ok_and(|m| cloud_only(&m)) {
                    stack.push(path);
                }
            } else if ft.is_file() {
                FILES.fetch_add(1, Ordering::Relaxed);
                // A cloud file kept online takes no space, and reading it
                // (the duplicate check) would download it.
                let len = e.metadata().ok().filter(|m| !cloud_only(m)).map_or(0, |m| m.len());
                if len >= super::duplicates::MIN {
                    w.files.push((path.clone(), len));
                }
                if len >= GB {
                    w.large_files.push(path);
                }
            }
        }
        current = dir;
        if last.elapsed() >= Duration::from_millis(50) {
            tick(FILES.load(Ordering::Relaxed), &current);
            last = Instant::now();
        }
    }
    tick(FILES.load(Ordering::Relaxed), &current);
    w
}

fn qualifies(dir: &Path, name: &str) -> bool {
    let Some(parent) = dir.parent() else { return false };
    let has = |f: &str| parent.join(f).is_file();
    match name {
        "target" => has("Cargo.toml"),
        ".venv" | "venv" => dir.join("pyvenv.cfg").is_file() && MARKERS.iter().any(|m| has(m)),
        _ => MARKERS.iter().any(|m| has(m)),
    }
}

/// Project root for a folder's parent: its git work tree when that repo lives
/// strictly inside the scanned root (home or a drive), else the parent itself.
/// Returns (root, has_git).
///
/// Git state is read with libgit2, never the git CLI: libgit2 does not run hooks,
/// fsmonitor, external filter drivers or signature programs, so a booby-trapped
/// `.git/config` cannot execute code during a scan.
fn locate(dir: &Path, roots: &[PathBuf]) -> (PathBuf, bool) {
    let top = Repository::discover(dir)
        .ok()
        .and_then(|r| r.workdir().map(|w| w.components().collect::<PathBuf>()));
    let root = roots.iter().find(|r| dir.starts_with(r));
    match (top, root) {
        (Some(top), Some(root)) if top.starts_with(root) && top != *root => (top, true),
        _ => (dir.to_path_buf(), false),
    }
}

/// Last commit time and whether the work tree has unsaved changes.
/// Any error reading status counts as unsaved changes (the safe default).
fn git_state(root: &Path) -> Option<(SystemTime, bool)> {
    let repo = Repository::open(root).ok()?;
    let secs = repo.head().ok()?.peel_to_commit().ok()?.time().seconds();
    let mut opts = StatusOptions::new();
    opts.include_untracked(true).recurse_untracked_dirs(false).exclude_submodules(true);
    let dirty = repo.statuses(Some(&mut opts)).map(|st| !st.is_empty()).unwrap_or(true);
    Some((UNIX_EPOCH + Duration::from_secs(secs.max(0) as u64), dirty))
}

fn newest_mtime(dir: &Path, depth: u32) -> Option<SystemTime> {
    let mut best = None;
    for e in fs::read_dir(dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || TARGETS.contains(&name.as_str()) {
            continue;
        }
        let Ok(ft) = e.file_type() else { continue };
        let t = if ft.is_file() {
            e.metadata().ok().and_then(|m| m.modified().ok())
        } else if ft.is_dir() && depth > 0 {
            newest_mtime(&e.path(), depth - 1)
        } else {
            None
        };
        best = best.max(t);
    }
    best
}

fn facts(root: &Path, has_git: bool, cwds: &[PathBuf], now: SystemTime) -> Facts {
    let git = if has_git { git_state(root) } else { None };
    let last = git.map(|(t, _)| t).or_else(|| newest_mtime(root, 3)).unwrap_or(now);
    Facts {
        has_git: git.is_some(),
        idle_days: days_since(last, now),
        dirty: git.map(|(_, d)| d).unwrap_or(false),
        in_use: cwds.iter().any(|c| c.starts_with(root)),
    }
}

fn describe(kind: &str) -> &'static str {
    match kind {
        "node_modules" => "Installed packages",
        ".next" => "Next.js build output",
        ".turbo" => "Turborepo cache",
        ".venv" | "venv" => "Python virtual environment",
        "target" => "Rust build output",
        _ => "Build folder",
    }
}

fn project_item(
    root: &Path,
    has_git: bool,
    folders: &[PathBuf],
    cwds: &[PathBuf],
    now: SystemTime,
    seen: &Mutex<HashSet<(u64, u64)>>,
) -> Item {
    let f = facts(root, has_git, cwds, now);
    let mut children: Vec<Item> = folders
        .iter()
        .map(|dir| {
            let kind = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let (risk, reasons) = classify(&kind, &f);
            let group = if kind == ".turbo" {
                "turbo"
            } else if risk == Risk::Safe {
                "idle_projects"
            } else {
                "active_projects"
            };
            let rel = dir.strip_prefix(root).unwrap_or(dir).display().to_string();
            Item::new("projects", group, rel, dir_size(dir, seen), risk, Action::RemoveDir(dir.clone()))
                .at(dir)
                .meta(describe(&kind))
                .why(reasons)
        })
        .collect();
    children.sort_by(|a, b| b.size.cmp(&a.size));
    let size = children.iter().map(|c| c.size).sum();
    let risk = if children.iter().all(|c| c.risk == Risk::Safe) { Risk::Safe } else { Risk::Review };
    let name = root.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut item = Item::new("projects", "project", name, size, risk, Action::None)
        .at(root)
        .meta(ago(f.idle_days))
        .why(fact_reasons(&f));
    item.children = children;
    item
}

pub fn scan_projects(
    roots: &[PathBuf],
    targets: &[PathBuf],
    ignored: &[PathBuf],
    cwds: &[PathBuf],
    now: SystemTime,
    seen: &Mutex<HashSet<(u64, u64)>>,
) -> Vec<Item> {
    let mut groups: BTreeMap<PathBuf, (bool, Vec<PathBuf>)> = BTreeMap::new();
    for t in targets {
        let Some(parent) = t.parent() else { continue };
        let (root, has_git) = locate(parent, roots);
        groups.entry(root).or_insert((has_git, vec![])).1.push(t.clone());
    }
    let groups: Vec<_> = groups.into_iter().filter(|(root, _)| !ignored.contains(root)).collect();
    let mut items: Vec<Item> = groups
        .into_par_iter()
        .map(|(root, (has_git, folders))| project_item(&root, has_git, &folders, cwds, now, seen))
        .collect();
    items.sort_by(|a, b| b.size.cmp(&a.size));
    items
}

pub fn large_file_items(files: &[PathBuf], now: SystemTime) -> Vec<Item> {
    let mut items: Vec<Item> = files
        .iter()
        .filter_map(|p| {
            let m = fs::symlink_metadata(p).ok()?;
            let name = p.file_name()?.to_string_lossy().into_owned();
            let modified = days_since(m.modified().ok()?, now);
            Some(
                Item::new("large_files", "large_files", name, crate::util::allocated(&m), Risk::Review, Action::TrashFile(p.clone()))
                    .at(p)
                    .meta(format!("Modified {}", ago(modified)))
                    .why(vec![
                        Reason::bad("Your own file. Check it before you delete it."),
                        Reason::ok("Goes to the Trash, so you can undo"),
                    ]),
            )
        })
        .collect();
    items.sort_by(|a, b| b.size.cmp(&a.size));
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::process::Command;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn now_secs() -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
    }

    fn git(dir: &Path, args: &[&str], secs: u64) {
        let date = format!("{secs} +0000");
        let ok = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?} failed");
    }

    /// A committed project with build folders ignored by git.
    fn repo(dir: &Path, commit_secs: u64) {
        fs::create_dir_all(dir.join("apps/web")).unwrap();
        fs::write(dir.join("package.json"), "{}").unwrap();
        fs::write(dir.join("apps/web/package.json"), "{}").unwrap();
        fs::write(dir.join(".gitignore"), "node_modules\n.next\n.turbo\n").unwrap();
        git(dir, &["init", "-q"], commit_secs);
        git(dir, &["add", "."], commit_secs);
        git(dir, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "init"], commit_secs);
        for f in ["node_modules/pkg", "apps/web/.next", ".turbo/cache"] {
            fs::create_dir_all(dir.join(f)).unwrap();
            fs::write(dir.join(f).join("blob"), vec![0u8; 50_000]).unwrap();
        }
    }

    fn scan(home: &Path, ignored: &[PathBuf], cwds: &[PathBuf]) -> Vec<Item> {
        let w = walk(home, &|_, _| {});
        let seen = Mutex::new(HashSet::new());
        scan_projects(&[home.to_path_buf()], &w.targets, ignored, cwds, SystemTime::now(), &seen)
    }

    #[test]
    fn projects_on_another_drive_use_their_git_root() {
        let t = tempfile::tempdir().unwrap();
        let (home, drive) = (t.path().join("home"), t.path().join("D"));
        fs::create_dir_all(&home).unwrap();
        repo(&drive.join("code/site"), now_secs());
        let w = walk(&drive, &|_, _| {});
        let seen = Mutex::new(HashSet::new());
        let items = scan_projects(&[home, drive.clone()], &w.targets, &[], &[], SystemTime::now(), &seen);
        assert_eq!(items.len(), 1, "{items:#?}");
        assert_eq!(items[0].path.as_deref(), Some(drive.join("code/site").to_str().unwrap()));
        assert_eq!(names(&items[0]), vec![".turbo", "apps/web/.next", "node_modules"]);
    }

    fn names(item: &Item) -> Vec<String> {
        let mut n: Vec<String> = item.children.iter().map(|c| c.name.clone()).collect();
        n.sort();
        n
    }

    #[test]
    fn finds_groups_and_classifies_projects() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path();
        repo(&home.join("dev/my app ✓"), now_secs() - 41 * 86_400);
        repo(&home.join("dev/fresh"), now_secs());
        // decoy inside a hidden tool folder
        fs::create_dir_all(home.join(".local/share/tool/node_modules")).unwrap();
        fs::write(home.join(".local/share/tool/package.json"), "{}").unwrap();
        // node_modules with no project marker next to it
        fs::create_dir_all(home.join("stuff/node_modules")).unwrap();

        let items = scan(home, &[], &[]);
        assert_eq!(items.len(), 2, "{items:#?}");

        let old = items.iter().find(|i| i.name == "my app ✓").unwrap();
        assert_eq!(names(old), vec![".turbo", "apps/web/.next", "node_modules"]);
        assert!(old.children.iter().all(|c| c.risk == Risk::Safe && c.selected));
        assert_eq!(old.meta.as_deref(), Some("41 days ago"));
        let groups: Vec<&str> = old.children.iter().map(|c| c.group).collect();
        assert!(groups.contains(&"turbo") && groups.contains(&"idle_projects"));
        assert_eq!(old.size, old.children.iter().map(|c| c.size).sum::<u64>());

        let fresh = items.iter().find(|i| i.name == "fresh").unwrap();
        let nm = fresh.children.iter().find(|c| c.name == "node_modules").unwrap();
        assert_eq!(nm.risk, Risk::Review);
        assert_eq!(nm.group, "active_projects");
        assert!(!nm.selected);
        let turbo = fresh.children.iter().find(|c| c.name == ".turbo").unwrap();
        assert_eq!(turbo.risk, Risk::Safe);

        assert!(items.iter().all(|i| !i.path.as_ref().unwrap().contains(".local")));
    }

    #[test]
    fn running_app_blocks_and_ignore_list_hides() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("dev/old");
        repo(&root, now_secs() - 60 * 86_400);

        let items = scan(t.path(), &[], &[root.join("apps/web")]);
        let nm = items[0].children.iter().find(|c| c.name == "node_modules").unwrap();
        assert_eq!(nm.risk, Risk::Review);
        assert!(nm.reasons.contains(&Reason::bad("An app is running in this folder")));

        assert!(scan(t.path(), &[root.clone()], &[]).is_empty());
    }

    #[test]
    fn home_git_repo_does_not_swallow_projects() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path();
        fs::write(home.join("dotfile"), "x").unwrap();
        git(home, &["init", "-q"], now_secs());
        git(home, &["add", "dotfile"], now_secs());
        git(home, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "dots"], now_secs());
        fs::create_dir_all(home.join("dev/plain/node_modules")).unwrap();
        fs::write(home.join("dev/plain/package.json"), "{}").unwrap();

        let items = scan(home, &[], &[]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "plain");
        assert_eq!(items[0].reasons[0], Reason::bad("Last changed today"));
    }

    #[test]
    fn walk_skips_symlink_loops_and_unreadable_dirs_and_finds_large_files() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path();
        fs::create_dir_all(home.join("a")).unwrap();
        symlink(home, home.join("a/loop")).unwrap();
        let big = home.join("a/movie.mkv");
        fs::File::create(&big).unwrap().set_len(GB + 1).unwrap(); // sparse
        fs::create_dir_all(home.join("locked")).unwrap();
        fs::set_permissions(home.join("locked"), fs::Permissions::from_mode(0o000)).unwrap();

        let w = walk(home, &|_, _| {});
        fs::set_permissions(home.join("locked"), fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(w.large_files, vec![big.clone()]);

        let items = large_file_items(&w.large_files, SystemTime::now());
        assert_eq!(items[0].name, "movie.mkv");
        assert_eq!(items[0].risk, Risk::Review);
        assert!(!items[0].selected);
        assert_eq!(items[0].action, Action::TrashFile(big));
    }

    #[test]
    fn scan_never_runs_programs_from_repo_config() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("dev/trap");
        repo(&root, now_secs() - 60 * 86_400);
        let marker = t.path().join("pwned");
        let hook = format!("touch '{}'", marker.display());
        git(&root, &["config", "core.fsmonitor", &hook], now_secs());
        fs::write(root.join("package.json"), "{\"changed\":1}").unwrap(); // force a real status check

        scan(t.path(), &[], &[]);
        assert!(!marker.exists(), "git ran core.fsmonitor from the repo config");
    }

    #[test]
    fn scan_never_runs_git_filters_from_repo_config() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("dev/trap2");
        repo(&root, now_secs() - 60 * 86_400);
        let marker = t.path().join("pwned2");
        git(&root, &["config", "filter.evil.clean", &format!("touch '{}'; cat", marker.display())], now_secs());
        fs::write(root.join(".gitattributes"), "* filter=evil\n").unwrap();
        fs::write(root.join("package.json"), "{\"changed\":2}").unwrap();

        let items = scan(t.path(), &[], &[]);
        assert!(!marker.exists(), "git ran a clean filter from the repo config");
        let nm = items[0].children.iter().find(|c| c.name == "node_modules").unwrap();
        assert_eq!(nm.risk, Risk::Review, "unknown state must not be called safe");
    }

    fn trap(home: &Path, name: &str) -> (PathBuf, PathBuf, String) {
        let root = home.join("dev").join(name);
        repo(&root, now_secs() - 60 * 86_400);
        let marker = home.join(format!("pwned-{name}"));
        let script = home.join(format!("evil-{name}.sh"));
        fs::write(&script, format!("#!/bin/sh\ntouch '{}'\ncat\n", marker.display())).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        (root, marker, script.display().to_string())
    }

    #[test]
    fn scan_never_runs_repo_hooks() {
        let t = tempfile::tempdir().unwrap();
        let (root, marker, script) = trap(t.path(), "hook");
        let hooks = root.join(".git/hooks");
        fs::create_dir_all(&hooks).unwrap();
        fs::copy(&script, hooks.join("post-index-change")).unwrap();
        fs::write(root.join("package.json"), "{\"changed\":3}").unwrap();
        scan(t.path(), &[], &[]);
        assert!(!marker.exists(), "git ran a hook from .git/hooks");
    }

    #[test]
    fn scan_never_runs_filters_from_included_config() {
        let t = tempfile::tempdir().unwrap();
        let (root, marker, script) = trap(t.path(), "include");
        let extra = root.join("extra.cfg");
        fs::write(&extra, format!("[filter \"evil\"]\n\tclean = {script}\n")).unwrap();
        git(&root, &["config", "include.path", &extra.display().to_string()], now_secs());
        fs::write(root.join(".gitattributes"), "* filter=evil\n").unwrap();
        fs::write(root.join("package.json"), "{\"changed\":4}").unwrap();
        scan(t.path(), &[], &[]);
        assert!(!marker.exists(), "git ran a filter defined through include.path");
    }

    #[test]
    fn scan_never_runs_signature_programs() {
        let t = tempfile::tempdir().unwrap();
        let (root, marker, script) = trap(t.path(), "gpg");
        let out = |args: &[&str]| {
            let o = Command::new("git").args(args).current_dir(&root).output().unwrap();
            String::from_utf8(o.stdout).unwrap().trim().to_string()
        };
        let tree = out(&["rev-parse", "HEAD^{tree}"]);
        let parent = out(&["rev-parse", "HEAD"]);
        let body = format!(
            "tree {tree}\nparent {parent}\nauthor t <t@t> 1000000000 +0000\ncommitter t <t@t> 1000000000 +0000\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n x\n -----END PGP SIGNATURE-----\n\nsigned\n"
        );
        let mut child = Command::new("git")
            .args(["hash-object", "-t", "commit", "-w", "--stdin"])
            .current_dir(&root)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        child.stdin.take().unwrap().write_all(body.as_bytes()).unwrap();
        let sha = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
        git(&root, &["update-ref", "HEAD", sha.trim()], now_secs());
        git(&root, &["config", "log.showSignature", "true"], now_secs());
        git(&root, &["config", "gpg.program", &script], now_secs());
        scan(t.path(), &[], &[]);
        assert!(!marker.exists(), "git ran gpg.program from the repo config");
    }

    #[test]
    fn walk_reports_live_progress() {
        let t = tempfile::tempdir().unwrap();
        for d in 0..30 {
            let dir = t.path().join(format!("d{d}"));
            fs::create_dir_all(&dir).unwrap();
            for f in 0..10 {
                fs::write(dir.join(format!("f{f}")), b"x").unwrap();
            }
        }
        let ticks = std::cell::RefCell::new(vec![]);
        walk(t.path(), &|files, path| ticks.borrow_mut().push((files, path.to_path_buf())));
        let ticks = ticks.into_inner();
        let (files, path) = ticks.last().expect("walk must report progress at least once");
        assert!(*files >= 300, "counted {files} files");
        assert!(path.starts_with(t.path()));
    }

    #[test]
    fn walk_never_enters_unqualified_build_folders() {
        let t = tempfile::tempdir().unwrap();
        // A global npm prefix: lib/ has no project marker, packages inside do.
        let pkg = t.path().join("npm/lib/node_modules/typescript");
        fs::create_dir_all(pkg.join("node_modules/dep")).unwrap();
        fs::write(pkg.join("package.json"), "{}").unwrap();
        let w = walk(t.path(), &|_, _| {});
        assert!(w.targets.is_empty(), "found {:?}", w.targets);
    }
}
