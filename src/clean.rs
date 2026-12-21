use crate::model::{Action, CleanResult, Failure, Item, Step};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use crate::util::{run_for, valid_pkg};
use std::time::Duration;

/// Time limit for one cleaning command (docker prune can take a while).
const CLEAN_TIMEOUT: Duration = Duration::from_secs(600);

/// Last check before anything is deleted: inside the home folder, or inside
/// another drive the scan covers (Windows).
pub fn guard(path: &Path, home: &Path) -> Result<(), String> {
    guard_in(path, &crate::scan::roots(home))
}

pub fn guard_in(path: &Path, roots: &[PathBuf]) -> Result<(), String> {
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!("{} contains '..', not deleted", path.display()));
    }
    let Some(root) = roots.iter().find(|r| path.starts_with(r) && path != r.as_path()) else {
        return Err(format!("{} is outside your home folder, not deleted", path.display()));
    };
    let m = fs::symlink_metadata(path).map_err(|_| format!("{} no longer exists", path.display()))?;
    if m.file_type().is_symlink() {
        return Err(format!("{} is a link, not deleted", path.display()));
    }
    // The folders above it may be links too (~/.cache -> /elsewhere): resolve
    // the real parent and require it inside the real root.
    let real_root = fs::canonicalize(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let real_parent = path.parent().and_then(|p| fs::canonicalize(p).ok());
    if !real_parent.is_some_and(|p| p.starts_with(&real_root)) {
        return Err(format!("{} is outside your home folder (through a link), not deleted", path.display()));
    }
    Ok(())
}

/// The readable part of a Trash error. Windows wraps it as
/// `Os { code: .., description: "windows error: <path>: <reason> (0x..)" }`.
pub fn short_error(e: &str) -> String {
    let Some((_, d)) = e.split_once("description: \"") else { return e.to_string() };
    let d = d.trim_end_matches(['"', ' ', '}']);
    let reason = d.rsplit(": ").next().unwrap_or(d);
    reason.split(" (0x").next().unwrap_or(reason).trim().to_string()
}

/// Last check before moving an app bundle to the Trash (macOS): an `.app`
/// directly inside /Applications or ~/Applications, not a link, no `..`.
pub fn guard_app(path: &Path, home: &Path) -> Result<(), String> {
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!("{} contains '..', not removed", path.display()));
    }
    if path.extension().is_none_or(|e| e != "app") {
        return Err(format!("{} is not an app bundle, not removed", path.display()));
    }
    let parent = path.parent().unwrap_or(Path::new(""));
    if parent != Path::new("/Applications") && parent != home.join("Applications") {
        return Err(format!("{} is not in an Applications folder, not removed", path.display()));
    }
    let m = fs::symlink_metadata(path).map_err(|_| format!("{} no longer exists", path.display()))?;
    if !m.is_dir() {
        return Err(format!("{} is a link or a file, not removed", path.display()));
    }
    // An Applications folder that is itself a link must not lead elsewhere.
    let real_parent = fs::canonicalize(parent).ok();
    let allowed = [Path::new("/Applications").to_path_buf(), home.join("Applications")];
    if !allowed.iter().any(|a| fs::canonicalize(a).ok().is_some_and(|a| Some(&a) == real_parent.as_ref())) {
        return Err(format!("{} is not in an Applications folder, not removed", path.display()));
    }
    Ok(())
}

fn empty_dir(dir: &Path, home: &Path) -> Result<(), String> {
    guard(dir, home)?;
    let mut failed = 0;
    for e in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?.flatten() {
        let p = e.path();
        // file_type() does not follow links, so a symlinked dir is removed as a file (the link only).
        let r = match e.file_type() {
            Ok(t) if t.is_dir() => fs::remove_dir_all(&p),
            _ => fs::remove_file(&p),
        };
        if r.is_err() {
            failed += 1;
        }
    }
    if failed == 0 {
        Ok(())
    } else {
        Err(format!("{failed} entries in {} could not be deleted", dir.display()))
    }
}

pub fn run_action(action: &Action, home: &Path) -> Result<(), String> {
    match action {
        Action::None => Ok(()),
        Action::RemoveDir(p) => {
            guard(p, home)?;
            fs::remove_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))
        }
        Action::EmptyDirs(dirs) => {
            for d in dirs.iter().filter(|d| d.exists()) {
                empty_dir(d, home)?;
            }
            Ok(())
        }
        Action::EmptyOld(dirs, days) => {
            let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86_400);
            for d in dirs.iter().filter(|d| d.exists()) {
                guard(d, home)?;
                for e in fs::read_dir(d).map_err(|e| format!("{}: {e}", d.display()))?.flatten() {
                    let p = e.path();
                    if !crate::util::untouched_since(&p, cutoff) {
                        continue;
                    }
                    // In use: skipped. The next clean gets it.
                    let _ = match e.file_type() {
                        Ok(t) if t.is_dir() => fs::remove_dir_all(&p),
                        _ => fs::remove_file(&p),
                    };
                }
            }
            Ok(())
        }
        // `steam steam://...` becomes the Steam client itself when Steam is not
        // running yet, and that client keeps our output pipes open. Only hand
        // over the request: Steam shows its own confirmation dialog.
        Action::Run(program, args) if program == "steam" => {
            let mut child = std::process::Command::new(program)
                .args(args)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map_err(|e| format!("{program}: {e}"))?;
            // Reap it whenever it exits so it does not linger as a zombie.
            std::thread::spawn(move || child.wait());
            Ok(())
        }
        Action::Run(program, args) => {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let out = run_for(program, &args, CLEAN_TIMEOUT)?;
            if out.status.success() {
                Ok(())
            } else {
                let err = String::from_utf8_lossy(&out.stderr);
                Err(err.lines().last().unwrap_or("command failed").to_string())
            }
        }
        Action::TrashFile(p) => {
            guard(p, home)?;
            trash::delete(p).map_err(|e| short_error(&e.to_string()))
        }
        Action::RemoveFiles(files) => {
            for f in files {
                guard(f, home)?;
                let is_dir = fs::symlink_metadata(f).map(|m| m.is_dir()).unwrap_or(false);
                let r = if is_dir { fs::remove_dir_all(f) } else { fs::remove_file(f) };
                r.map_err(|e| format!("{}: {e}", f.display()))?;
            }
            Ok(())
        }
        Action::TrashPaths(paths) => {
            for p in paths {
                guard(p, home)?;
                trash::delete(p).map_err(|e| format!("{}: {}", p.display(), short_error(&e.to_string())))?;
            }
            Ok(())
        }
        Action::TrashApp(p) => {
            guard_app(p, home)?;
            trash::delete(p).map_err(|e| format!("{e}. If it needs admin rights, drag it to the Trash in Finder."))
        }
        #[cfg(windows)]
        Action::EmptyRecycleBin => crate::win::empty_recycle_bin(),
        #[cfg(windows)]
        Action::Uninstall(program, args, admin) => crate::win::run_and_wait(program, args, *admin),
        #[cfg(not(windows))]
        Action::EmptyRecycleBin | Action::Uninstall(..) => Err("only on Windows".into()),
        Action::Root(_) | Action::Packages(_) => Err("root commands run as one batch".into()),
    }
}

/// Whether finishing this action frees disk space. Trash moves free nothing
/// until the Trash is emptied; Steam only opens its own uninstall dialog.
fn frees_space(action: &Action) -> bool {
    match action {
        Action::TrashFile(_) | Action::TrashPaths(_) | Action::TrashApp(_) => false,
        Action::Run(program, _) if program == "steam" => false,
        // Uninstallers often hand off to a copy of themselves and return early.
        Action::Uninstall(..) => false,
        Action::EmptyDirs(dirs) => dirs.iter().any(|d| d.exists()),
        _ => true,
    }
}

fn report(res: &mut CleanResult, it: &Item, r: Result<(), String>, frees: bool, progress: &dyn Fn(&str, Step)) {
    match r {
        Ok(()) if frees => {
            res.freed += it.size;
            res.done.push(it.id.clone());
            progress(&it.id, Step::Ok);
        }
        Ok(()) => {
            res.done.push(it.id.clone());
            progress(&it.id, Step::Done);
        }
        Err(message) => {
            res.failed.push(Failure { id: it.id.clone(), name: it.name.clone(), message });
            progress(&it.id, Step::Fail);
        }
    }
}

/// A readable message for a failed `pkexec` run.
#[cfg(not(windows))]
fn root_error(code: Option<i32>, stderr: &str) -> String {
    match code {
        Some(126) => "Password prompt was cancelled".into(),
        Some(127) => "Not allowed: wrong password or no admin rights".into(),
        _ => stderr.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("An admin command failed").trim().to_string(),
    }
}

/// Arguments for `pkexec`: one `sh -c` running the fixed commands, then
/// `remove` (the package tool's removal line) on the packages. Package names
/// are positional arguments (`"$@"`), never part of the script text.
pub fn root_command(fixed: &[&str], pkgs: &[String], remove: &str) -> Result<Vec<String>, String> {
    if let Some(bad) = pkgs.iter().find(|p| !valid_pkg(p)) {
        return Err(format!("refusing package name {bad:?}"));
    }
    let mut parts: Vec<String> = fixed.iter().map(|c| c.to_string()).collect();
    if !pkgs.is_empty() {
        parts.push(remove.into());
    }
    let mut args = vec!["sh".to_string(), "-c".into(), parts.join(" && ")];
    if !pkgs.is_empty() {
        args.push("sh".into());
        args.extend(pkgs.iter().cloned());
    }
    Ok(args)
}

/// The system's package removal line (only Linux removes packages).
#[cfg(not(windows))]
fn remove_line() -> &'static str {
    #[cfg(target_os = "linux")]
    if let Some(t) = crate::apps::pkgs::Tool::current() {
        return t.remove_line();
    }
    r#"pacman -Rn --noconfirm "$@""#
}

/// Clean the items whose ids were picked. Failures never stop the run.
/// Root commands run together in one pkexec call, so there is one password prompt.
pub fn clean(items: &[Item], ids: &[String], home: &Path, progress: &dyn Fn(&str, Step)) -> CleanResult {
    clean_with(items, ids, home, progress, &run_root)
}

/// Windows: one PowerShell script with the admin prompt.
#[cfg(windows)]
fn run_root(args: &[String]) -> Result<(), String> {
    crate::win::run_and_wait("powershell.exe", &format!("-NoProfile -NonInteractive -Command \"{}\"", args[0]), true)
}

/// Linux: pkexec with the root command line.
#[cfg(not(windows))]
fn run_root(args: &[String]) -> Result<(), String> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    // Generous limit: the user has to type a password first.
    let o = run_for("pkexec", &args, CLEAN_TIMEOUT)?;
    if o.status.success() { Ok(()) } else { Err(root_error(o.status.code(), &String::from_utf8_lossy(&o.stderr))) }
}

/// `clean` with the root runner passed in, so the order of work can be tested.
///
/// Order: the root batch first (it may be cancelled), then app parts, then the
/// rest. An app's leftovers are kept when its App part was picked but failed,
/// so a cancelled password never leaves an installed app without its data.
pub fn clean_with(
    items: &[Item],
    ids: &[String],
    home: &Path,
    progress: &dyn Fn(&str, Step),
    run_root: &dyn Fn(&[String]) -> Result<(), String>,
) -> CleanResult {
    let selected: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let parent: HashMap<&str, &Item> = items.iter().flat_map(|p| p.children.iter().map(move |c| (c.id.as_str(), p))).collect();
    let mut chosen: Vec<&Item> = items
        .iter()
        .flat_map(|i| std::iter::once(i).chain(i.children.iter()))
        .filter(|i| i.action != Action::None && selected.contains(i.id.as_str()))
        .collect();
    let mut res = CleanResult::default();
    let mut failed_apps: HashSet<&str> = HashSet::new();

    // Locked apps are refused here too, not only in the UI.
    chosen.retain(|it| {
        let locked = parent.get(it.id.as_str()).is_some_and(|p| p.locked);
        if locked {
            progress(&it.id, Step::Start);
            report(&mut res, it, Err("Locked: Headroom will not remove it".into()), true, progress);
        }
        !locked
    });

    // Duplicates: when every copy of a file is picked, the first (oldest) stays.
    let chosen_ids: HashSet<&str> = chosen.iter().map(|i| i.id.as_str()).collect();
    let mut keep = HashSet::new();
    for group in items.iter().filter(|i| i.group == "duplicates" && !i.children.is_empty()) {
        if group.children.iter().all(|c| chosen_ids.contains(c.id.as_str())) {
            let oldest = &group.children[0];
            keep.insert(oldest.id.as_str());
            progress(&oldest.id, Step::Start);
            report(&mut res, oldest, Err("Kept: one copy always stays".into()), true, progress);
        }
    }
    if !keep.is_empty() {
        chosen.retain(|x| !keep.contains(x.id.as_str()));
    }

    let (root, mut user): (Vec<&Item>, Vec<&Item>) =
        chosen.into_iter().partition(|i| matches!(i.action, Action::Root(_) | Action::Packages(_)));
    if !root.is_empty() {
        for it in &root {
            progress(&it.id, Step::Start);
        }
        let fixed: Vec<&str> = root.iter().filter_map(|i| match i.action { Action::Root(c) => Some(c), _ => None }).collect();
        let pkgs: Vec<String> = root
            .iter()
            .filter_map(|i| match &i.action { Action::Packages(p) => Some(p.clone()), _ => None })
            .flatten()
            .collect();
        // Windows: the fixed commands are PowerShell, run once with the admin prompt.
        #[cfg(windows)]
        let r = {
            debug_assert!(pkgs.is_empty(), "Windows has no package removal");
            run_root(&[fixed.join("; ")])
        };
        #[cfg(not(windows))]
        let r = root_command(&fixed, &pkgs, remove_line()).and_then(|args| run_root(&args));
        for it in root {
            if r.is_err() && it.group == "app_part" {
                if let Some(p) = parent.get(it.id.as_str()) {
                    failed_apps.insert(p.id.as_str());
                }
            }
            report(&mut res, it, r.clone(), true, progress);
        }
    }

    // App parts before leftovers, so a failed removal can keep the leftovers.
    user.sort_by_key(|i| i.group != "app_part");
    for it in user {
        progress(&it.id, Step::Start);
        let app = parent.get(it.id.as_str()).map(|p| p.id.as_str());
        if it.group != "app_part" && app.is_some_and(|a| failed_apps.contains(a)) {
            report(&mut res, it, Err("Kept because the app itself could not be removed".into()), true, progress);
            continue;
        }
        let frees = frees_space(&it.action);
        let r = run_action(&it.action, home);
        if r.is_err() && it.group == "app_part" {
            if let Some(a) = app {
                failed_apps.insert(a);
            }
        }
        report(&mut res, it, r, frees, progress);
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_old_keeps_recent_entries() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path();
        let tmp = home.join("Temp");
        fs::create_dir_all(tmp.join("old-dir")).unwrap();
        fs::write(tmp.join("old-dir/f"), "x").unwrap();
        fs::write(tmp.join("old.tmp"), "x").unwrap();
        fs::write(tmp.join("new.tmp"), "x").unwrap();
        let past = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 86_400);
        for p in ["old-dir/f", "old.tmp"] {
            fs::File::options().write(true).open(tmp.join(p)).unwrap().set_modified(past).unwrap();
        }
        fs::File::open(tmp.join("old-dir")).unwrap().set_modified(past).unwrap();
        run_action(&Action::EmptyOld(vec![tmp.clone()], 1), home).unwrap();
        assert!(!tmp.join("old.tmp").exists() && !tmp.join("old-dir").exists());
        assert!(tmp.join("new.tmp").exists() && tmp.exists());
    }
    use crate::model::Risk;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    fn setup() -> (tempfile::TempDir, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("home");
        fs::create_dir(&home).unwrap();
        (t, home)
    }

    #[test]
    fn guard_refuses_unsafe_paths() {
        let (t, home) = setup();
        let outside = t.path().join("outside");
        fs::create_dir(&outside).unwrap();
        assert!(guard(&outside, &home).unwrap_err().contains("outside"));
        assert!(guard(&home, &home).is_err());
        assert!(guard(&home.join("a/../../outside"), &home).is_err());
        symlink(&outside, home.join("link")).unwrap();
        assert!(guard(&home.join("link"), &home).unwrap_err().contains("link"));
        assert!(guard(&home.join("gone"), &home).unwrap_err().contains("no longer exists"));
        fs::create_dir(home.join("ok")).unwrap();
        assert!(guard(&home.join("ok"), &home).is_ok());
    }

    #[test]
    fn trash_errors_are_short() {
        let windows = r#"Error during a `trash` operation: Os { code: -2147024501, description: "windows error: C:\\Users\\a\\x.png: Access to the cloud file is denied. (0x8007018b)" }"#;
        assert_eq!(short_error(windows), "Access to the cloud file is denied.");
        assert_eq!(short_error("Permission denied (os error 13)"), "Permission denied (os error 13)");
    }

    #[test]
    fn guard_allows_every_scanned_drive_but_not_the_drive_itself() {
        let (t, home) = setup();
        let drive = t.path().join("D");
        fs::create_dir_all(drive.join("Movies")).unwrap();
        let roots = [home.clone(), drive.clone()];
        assert!(guard_in(&drive.join("Movies"), &roots).is_ok());
        assert!(guard_in(&drive, &roots).is_err());
        assert!(guard_in(&t.path().join("E"), &roots).unwrap_err().contains("outside"));
    }

    #[test]
    fn remove_dir_and_empty_dirs() {
        let (_t, home) = setup();
        fs::create_dir_all(home.join("p/node_modules/x")).unwrap();
        run_action(&Action::RemoveDir(home.join("p/node_modules")), &home).unwrap();
        assert!(!home.join("p/node_modules").exists());

        fs::create_dir_all(home.join("keep")).unwrap();
        fs::write(home.join("keep/precious"), "x").unwrap();
        fs::create_dir_all(home.join("cache/sub")).unwrap();
        fs::write(home.join("cache/file"), "x").unwrap();
        symlink(home.join("keep"), home.join("cache/link")).unwrap();
        run_action(&Action::EmptyDirs(vec![home.join("cache")]), &home).unwrap();
        assert!(home.join("cache").is_dir());
        assert_eq!(fs::read_dir(home.join("cache")).unwrap().count(), 0);
        assert!(home.join("keep/precious").exists(), "symlink target must survive");
    }

    #[test]
    fn run_passes_arguments_without_a_shell() {
        let (_t, home) = setup();
        fs::create_dir(home.join("y")).unwrap();
        let weird = home.join("x; rm -rf y");
        run_action(&Action::Run("touch".into(), vec![weird.display().to_string()]), &home).unwrap();
        assert!(weird.exists());
        assert!(home.join("y").exists());
    }

    fn item(id: &str, size: u64, action: Action) -> Item {
        let mut it = Item::new("projects", "idle_projects", id, size, Risk::Safe, action);
        it.id = id.into();
        it
    }

    #[test]
    fn clean_continues_after_a_failure_and_only_touches_selected() {
        let (_t, home) = setup();
        fs::create_dir_all(home.join("a")).unwrap();
        fs::create_dir_all(home.join("c")).unwrap();
        let mut project = item("p", 0, Action::None);
        project.children = vec![item("1", 10, Action::RemoveDir(home.join("a"))), item("2", 5, Action::RemoveDir(home.join("gone")))];
        let items = vec![project, item("3", 7, Action::RemoveDir(home.join("c")))];

        let r = clean(&items, &["1".into(), "2".into()], &home, &|_, _| {});
        assert_eq!(r.freed, 10);
        assert_eq!(r.failed.len(), 1);
        assert_eq!(r.failed[0].id, "2");
        assert!(r.failed[0].message.contains("no longer exists"));
        assert!(!home.join("a").exists());
        assert!(home.join("c").exists(), "unselected item must stay");
    }

    #[test]
    fn clean_reports_start_then_result_for_each_item() {
        let (_t, home) = setup();
        fs::create_dir_all(home.join("a")).unwrap();
        let items = vec![item("1", 10, Action::RemoveDir(home.join("a"))), item("2", 5, Action::RemoveDir(home.join("gone")))];
        let steps = std::cell::RefCell::new(vec![]);
        clean(&items, &["1".into(), "2".into()], &home, &|id, step| steps.borrow_mut().push((id.to_string(), step)));
        assert_eq!(
            steps.into_inner(),
            vec![("1".into(), Step::Start), ("1".into(), Step::Ok), ("2".into(), Step::Start), ("2".into(), Step::Fail)]
        );
    }

    #[test]
    fn remove_files_honours_guard() {
        let (t, home) = setup();
        fs::write(home.join("app.AppImage"), "x").unwrap();
        fs::write(home.join("app.desktop"), "x").unwrap();
        run_action(&Action::RemoveFiles(vec![home.join("app.AppImage"), home.join("app.desktop")]), &home).unwrap();
        assert!(!home.join("app.AppImage").exists() && !home.join("app.desktop").exists());
        let outside = t.path().join("outside.desktop");
        fs::write(&outside, "x").unwrap();
        assert!(run_action(&Action::RemoveFiles(vec![outside.clone()]), &home).is_err());
        assert!(outside.exists());
    }

    const PAC: &str = r#"pacman -Rn --noconfirm "$@""#;

    #[test]
    fn root_command_passes_packages_as_separate_args() {
        let args = root_command(&["paccache -rk2"], &["chromium".into(), "signal-desktop".into()], PAC).unwrap();
        assert_eq!(args[0], "sh");
        assert_eq!(args[1], "-c");
        assert!(args[2].contains("paccache -rk2") && args[2].contains(r#"pacman -Rn --noconfirm "$@""#));
        assert_eq!(&args[3..], &["sh", "chromium", "signal-desktop"]);
        let only_fixed = root_command(&["journalctl --vacuum-size=200M"], &[], PAC).unwrap();
        assert_eq!(only_fixed, vec!["sh", "-c", "journalctl --vacuum-size=200M"]);
    }

    #[test]
    fn root_command_rejects_bad_package_names() {
        assert!(root_command(&[], &["ok-name".into(), "evil; rm -rf /".into()], PAC).is_err());
        assert!(root_command(&[], &["-Syu".into()], PAC).is_err());
    }

    #[test]
    fn guard_app_allows_only_app_bundles_in_applications_folders() {
        let (t, home) = setup();
        let apps = home.join("Applications");
        fs::create_dir_all(apps.join("Spotify.app/Contents")).unwrap();
        assert!(guard_app(&apps.join("Spotify.app"), &home).is_ok());
        fs::create_dir_all(apps.join("notes")).unwrap();
        assert!(guard_app(&apps.join("notes"), &home).is_err(), "not an .app");
        fs::create_dir_all(home.join("Other/X.app")).unwrap();
        assert!(guard_app(&home.join("Other/X.app"), &home).is_err(), "not in an Applications folder");
        assert!(guard_app(&apps.join("../Applications/Spotify.app"), &home).is_err());
        fs::create_dir_all(t.path().join("real.app")).unwrap();
        symlink(t.path().join("real.app"), apps.join("Link.app")).unwrap();
        assert!(guard_app(&apps.join("Link.app"), &home).is_err(), "symlink");
        assert!(guard_app(Path::new("/etc/Evil.app"), &home).is_err());
    }

    #[test]
    fn leftovers_stay_when_the_app_itself_was_not_removed() {
        let (_t, home) = setup();
        fs::create_dir_all(home.join(".config/chrome")).unwrap();
        let mut app = item("apps:app:/x", 0, Action::None);
        let mut part = item("apps:app_part:/x", 100, Action::Packages(vec!["google-chrome".into()]));
        part.group = "app_part";
        let mut data = item("apps:app_data:/x", 50, Action::RemoveDir(home.join(".config/chrome")));
        data.group = "app_data";
        app.children = vec![part, data];
        // The password prompt is cancelled.
        let r = clean_with(&[app], &["apps:app_part:/x".into(), "apps:app_data:/x".into()], &home, &|_, _| {}, &|_| Err("cancelled".into()));
        assert_eq!(r.freed, 0);
        assert_eq!(r.failed.len(), 2);
        assert!(home.join(".config/chrome").exists(), "profile must survive a failed uninstall");
    }

    #[test]
    fn locked_apps_are_never_touched() {
        let (_t, home) = setup();
        fs::create_dir_all(home.join(".config/nvim")).unwrap();
        let mut app = item("apps:app:/n", 0, Action::None);
        app.locked = true;
        let mut data = item("apps:app_data:/n", 50, Action::RemoveDir(home.join(".config/nvim")));
        data.group = "app_data";
        app.children = vec![data];
        let r = clean_with(&[app], &["apps:app_data:/n".into()], &home, &|_, _| {}, &|_| Ok(()));
        assert_eq!(r.failed.len(), 1);
        assert!(home.join(".config/nvim").exists());
    }

    #[test]
    fn guard_refuses_paths_whose_parent_folder_links_outside_home() {
        let (t, home) = setup();
        let outside = t.path().join("outside");
        fs::create_dir_all(outside.join("victim")).unwrap();
        // ~/.cache is a link to a folder outside home.
        symlink(&outside, home.join(".cache")).unwrap();
        assert!(guard(&home.join(".cache/victim"), &home).unwrap_err().contains("outside"));
        assert!(run_action(&Action::RemoveDir(home.join(".cache/victim")), &home).is_err());
        assert!(outside.join("victim").exists());
    }

    #[test]
    fn trash_moves_steam_and_missing_folders_do_not_count_as_freed() {
        let (_t, home) = setup();
        assert!(!frees_space(&Action::TrashFile(home.join("big.iso"))));
        assert!(!frees_space(&Action::TrashPaths(vec![home.join("zed.app")])));
        assert!(!frees_space(&Action::TrashApp(home.join("Applications/X.app"))));
        assert!(!frees_space(&Action::Run("steam".into(), vec!["steam://uninstall/1".into()])));
        assert!(!frees_space(&Action::EmptyDirs(vec![home.join("no-cache")])));
        assert!(frees_space(&Action::RemoveDir(home.join("a"))));

        let items = vec![item("1", 5, Action::EmptyDirs(vec![home.join("no-cache")]))];
        let steps = std::cell::RefCell::new(vec![]);
        let r = clean(&items, &["1".into()], &home, &|id, step| steps.borrow_mut().push((id.to_string(), step)));
        assert_eq!(r.freed, 0);
        assert!(r.failed.is_empty());
        assert_eq!(r.done, vec!["1".to_string()], "done without freeing space still counts as done");
        assert_eq!(steps.into_inner().last(), Some(&("1".to_string(), Step::Done)));
    }

    #[test]
    fn root_errors_say_what_went_wrong() {
        assert_eq!(root_error(Some(126), ""), "Password prompt was cancelled");
        assert_eq!(root_error(Some(127), ""), "Not allowed: wrong password or no admin rights");
        assert_eq!(root_error(Some(1), "warning: x\nerror: target not found: foo\n"), "error: target not found: foo");
        assert_eq!(root_error(None, ""), "An admin command failed");
    }

    #[test]
    fn one_copy_of_a_duplicate_always_stays() {
        let (_t, home) = setup();
        for f in ["a.mov", "b.mov"] {
            fs::write(home.join(f), "x").unwrap();
        }
        let mut group = item("duplicates:duplicates:/a", 1, Action::None);
        group.group = "duplicates";
        let copy = |id: &str, f: &str| {
            let mut c = item(id, 1, Action::RemoveFiles(vec![home.join(f)]));
            c.group = "dup_copy";
            c
        };
        group.children = vec![copy("c1", "a.mov"), copy("c2", "b.mov")];
        let r = clean_with(&[group], &["c1".into(), "c2".into()], &home, &|_, _| {}, &|_| Ok(()));
        assert!(home.join("a.mov").exists(), "the first (oldest) copy is kept");
        assert!(!home.join("b.mov").exists());
        assert_eq!(r.failed.len(), 1);
        assert_eq!(r.failed[0].id, "c1");
    }
}
