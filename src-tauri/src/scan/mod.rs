pub mod docker;
pub mod duplicates;
pub mod iphone;
pub mod downloads;
pub mod leftovers;
pub mod projects;
pub mod system;
pub mod toolchains;

use crate::config::Config;
use crate::model::{Disk, Item, Progress, Risk, ScanError, ScanResult};
#[allow(unused_imports)]
use crate::util::{output, FILES};
use std::sync::atomic::Ordering;
use std::collections::HashSet;
#[allow(unused_imports)]
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

/// A drive scanned besides home: a fixed internal disk. Not pen drives, USB or
/// FireWire disks, SD cards, mounted ISO or VHD files, network or CD drives.
/// `drive_type` is GetDriveTypeW's answer, `bus` the disk's STORAGE_BUS_TYPE.
pub fn is_data_drive(drive_type: u32, bus: i32, removable: bool) -> bool {
    const FIXED: u32 = 3;
    // FireWire, USB, iSCSI (network), SD, MMC, file-backed (mounted VHD or ISO).
    const OUTSIDE: [i32; 6] = [4, 7, 9, 12, 13, 15];
    drive_type == FIXED && !removable && !OUTSIDE.contains(&bus)
}

/// Folders the scan covers: home, and on Windows every other internal drive
/// (people keep their files on D: and the like).
pub fn roots(home: &Path) -> Vec<PathBuf> {
    let home = vec![home.to_path_buf()];
    #[cfg(windows)]
    return [home.clone(), crate::win::data_drives(&home[0])].concat();
    #[cfg(not(windows))]
    home
}

/// Disk size, used and free for the home folder's disk and the other drives scanned.
#[cfg(windows)]
pub fn disk(home: &Path) -> Disk {
    roots(home)
        .iter()
        .filter_map(|r| crate::win::disk(r))
        .fold(Disk::default(), |d, (total, free)| Disk { total: d.total + total, used: d.used + total.saturating_sub(free), free: d.free + free })
}

/// Disk size, used and free for the home folder's disk. `df -kP` works the
/// same on Linux and macOS (POSIX output, 1 KB blocks).
#[cfg(not(windows))]
pub fn disk(home: &Path) -> Disk {
    let Some(out) = output("df", &["-kP", &home.to_string_lossy()]) else {
        return Disk::default();
    };
    let n: Vec<u64> = out
        .lines()
        .nth(1)
        .unwrap_or("")
        .split_whitespace()
        .skip(1)
        .take(3)
        .filter_map(|s| s.parse::<u64>().ok().map(|k| k * 1024))
        .collect();
    match n[..] {
        [total, used, free] => Disk { total, used, free },
        _ => Disk::default(),
    }
}

/// Working folders of running processes (for "an app is running in this folder").
#[cfg(target_os = "linux")]
fn process_cwds() -> Vec<PathBuf> {
    fs::read_dir("/proc")
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
                .filter_map(|e| fs::read_link(e.path().join("cwd")).ok())
                .collect()
        })
        .unwrap_or_default()
}

/// macOS has no /proc: ask lsof for every process's working folder.
#[cfg(target_os = "macos")]
fn process_cwds() -> Vec<PathBuf> {
    output("lsof", &["-a", "-d", "cwd", "-Fn"])
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.strip_prefix('n'))
        .map(PathBuf::from)
        .collect()
}

/// Windows has no cheap way to read another process's working folder.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn process_cwds() -> Vec<PathBuf> {
    vec![]
}

/// Ids come from what an item is (area, group, and its path or name), never from
/// its position. An id kept from an older scan therefore means the same thing or
/// nothing at all, so a stale id can never point at a different item.
fn assign_ids(items: &mut [Item]) {
    let id = |i: &Item| format!("{}:{}:{}", i.area, i.group, i.path.as_deref().unwrap_or(&i.name));
    for it in items.iter_mut() {
        it.id = id(it);
        for c in it.children.iter_mut() {
            c.id = id(c);
        }
    }
}

/// The stored scan without the `gone` items: groups shrink, empty groups go,
/// and a set of duplicates with one copy left is no longer listed.
pub fn without(items: Vec<Item>, gone: &HashSet<String>) -> Vec<Item> {
    items
        .into_iter()
        .filter(|i| !gone.contains(&i.id))
        .filter_map(|mut i| {
            let before = i.children.len();
            i.children.retain(|c| !gone.contains(&c.id));
            let n = i.children.len();
            if n == before {
                return Some(i);
            }
            if i.group == "duplicates" {
                if n < 2 {
                    return None;
                }
                i.size = i.children[0].size * (n as u64 - 1);
                i.meta = Some(format!("{n} copies"));
            } else {
                if n == 0 {
                    return None;
                }
                i.size = i.children.iter().map(|c| c.size).sum();
            }
            Some(i)
        })
        .collect()
}

/// The installed apps, from the system's own list.
fn apps(home: &Path, seen: &Mutex<HashSet<(u64, u64)>>) -> Vec<Item> {
    #[cfg(target_os = "linux")]
    return crate::apps::linux::scan(home, seen);
    #[cfg(target_os = "macos")]
    return crate::apps::macos::scan(home, seen);
    #[cfg(windows)]
    return crate::apps::windows::scan(home, seen);
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = (home, seen);
        vec![]
    }
}

/// After a clean, instead of a full scan: drop what is gone, measure the
/// Trash and the disk again. Uninstallers hand off and may be cancelled, so
/// after one ran the app list is read again.
pub fn after_clean(items: Vec<Item>, done: &[String], home: &Path) -> (Vec<Item>, Disk) {
    use crate::model::Action;
    let handed_off: HashSet<&str> = items
        .iter()
        .flat_map(|i| std::iter::once(i).chain(i.children.iter()))
        .filter(|i| matches!(&i.action, Action::Uninstall(..)) || matches!(&i.action, Action::Run(p, _) if p == "steam"))
        .map(|i| i.id.as_str())
        .collect();
    let recheck_apps = done.iter().any(|d| handed_off.contains(d.as_str()));
    let gone: HashSet<String> = done.iter().filter(|d| !handed_off.contains(d.as_str())).cloned().collect();
    let mut items = without(items, &gone);
    items.retain(|i| i.area != "trash" && !(recheck_apps && i.area == "apps"));
    let seen = Mutex::new(HashSet::new());
    let mut fresh: Vec<Item> = system::scan_trash(home, &seen).into_iter().collect();
    if recheck_apps {
        fresh.extend(apps(home, &seen));
    }
    assign_ids(&mut fresh);
    items.extend(fresh);
    (items, disk(home))
}

/// Scan only Docker, for the Docker page's own Rescan.
pub fn rescan_docker() -> Result<Vec<Item>, String> {
    let mut items = docker::scan_docker()?;
    assign_ids(&mut items);
    Ok(items)
}

/// Normalised names of everything installed or already shown: apps (name,
/// details, their folders), commands on PATH, installed packages, and names
/// apps share. A folder with one of these names is never a leftover.
fn claimed_names(items: &[Item]) -> HashSet<String> {
    use leftovers::norm;
    let mut out: HashSet<String> = HashSet::new();
    for it in items.iter().flat_map(|i| std::iter::once(i).chain(i.children.iter())) {
        out.insert(norm(&it.name));
        if let Some(p) = &it.path {
            out.extend(Path::new(p).file_name().map(|f| norm(&f.to_string_lossy())));
        }
        if it.area == "apps" {
            // "pacman · chromium", "App · com.vendor.app · 1.2", "App · Publisher · 3.0"
            for part in it.meta.as_deref().unwrap_or("").split(" · ").skip(1) {
                if part.chars().any(|c| c.is_alphabetic()) {
                    out.insert(norm(part));
                }
            }
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            for e in fs::read_dir(dir).into_iter().flatten().flatten() {
                let n = e.file_name().to_string_lossy().to_lowercase();
                out.insert(norm(n.strip_suffix(".exe").unwrap_or(&n)));
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        out.extend(crate::apps::pkgs::Tool::current().map(|t| t.installed()).unwrap_or_default().iter().map(|s| norm(s)));
        out.extend(crate::apps::linux::SHARED.iter().map(|s| norm(s)));
        out.extend(LINUX_COMMON.iter().map(|s| norm(s)));
        for dir in crate::apps::linux::entry_dirs(&crate::util::home()) {
            for e in fs::read_dir(dir).into_iter().flatten().flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if let Some(stem) = n.strip_suffix(".desktop") {
                    out.insert(norm(stem));
                    out.extend(stem.rsplit('.').next().map(norm));
                }
            }
        }
    }
    #[cfg(windows)]
    out.extend(crate::apps::windows::GENERIC.iter().map(|s| norm(s)));
    out.remove("");
    out
}

/// Folders desktops and common tools keep in ~/.config and ~/.local/share.
#[cfg(target_os = "linux")]
const LINUX_COMMON: &[&str] = &[
    "applications", "icons", "fonts", "themes", "sounds", "backgrounds", "desktop-directories", "mime", "systemd", "dconf", "pulse",
    "gvfs-metadata", "gnome-shell", "kde", "plasma", "xfce4", "tracker", "tracker3", "evolution", "keyrings", "user-places.xbel",
    "recently-used.xbel", "Trash", "nautilus", "flatpak", "containers", "gtk-2.0", "gtk-3.0", "gtk-4.0", "qt5ct", "qt6ct", "fontconfig",
    "ibus", "fcitx", "fcitx5", "xdg-desktop-portal", "autostart", "menus", "environment.d", "user-dirs.dirs", "go", "nvim", "vim",
];

/// Summary of one finished area for the scanning screen. Works on leaves
/// (project folders, not projects).
fn area_done(area: &str, items: &[Item]) -> Progress {
    let leaves: Vec<&Item> = items
        .iter()
        .flat_map(|i| if i.children.is_empty() { vec![i] } else { i.children.iter().collect() })
        .collect();
    let bytes = |r: Risk| leaves.iter().filter(|l| l.risk == r).map(|l| l.size).sum();
    Progress::Area {
        area: area.into(),
        size: leaves.iter().map(|l| l.size).sum(),
        count: leaves.len() as u32,
        safe: bytes(Risk::Safe),
        review: bytes(Risk::Review),
        careful: bytes(Risk::Careful),
        items: {
            let mut v = items.to_vec();
            assign_ids(&mut v);
            v
        },
    }
}

/// Run every scanner in parallel. One scanner failing or panicking becomes an
/// entry in `errors`; the others still return their items. Every area reports
/// `Progress::Area` exactly once, even when it finds nothing.
pub fn scan_all(home: &Path, cfg: &Config, progress: &(dyn Fn(Progress) + Sync)) -> ScanResult {
    FILES.store(0, Ordering::Relaxed);
    let now = SystemTime::now();
    let cwds = process_cwds();
    let seen = Mutex::new(HashSet::new());
    let mut items = vec![];
    let mut errors = vec![];
    // One scanner thread can fill several areas: a crash is shown on each of them.
    let crashed = |areas: &[&str]| areas.iter().map(|a| ScanError { area: (*a).into(), message: "The scanner crashed".into() }).collect::<Vec<_>>();
    let done = |area: &str, v: &[Item]| progress(area_done(area, v));

    std::thread::scope(|s| {
        let walk = s.spawn(|| {
            // One walker per drive: drives are read at the same time.
            let roots = roots(home);
            let tick = |files, dir: &Path| progress(Progress::Tick { files, path: dir.display().to_string() });
            let w = std::thread::scope(|s| {
                let hs: Vec<_> = roots.iter().map(|r| s.spawn(|| projects::walk(r, &tick))).collect();
                hs.into_iter().fold(projects::Walk::default(), |mut w, h| {
                    let part = h.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
                    w.targets.extend(part.targets);
                    w.large_files.extend(part.large_files);
                    w.files.extend(part.files);
                    w
                })
            });
            let p = projects::scan_projects(&roots, &w.targets, &cfg.ignored_projects, &cwds, now, &seen);
            done("projects", &p);
            let l = projects::large_file_items(&w.large_files, now);
            done("large_files", &l);
            let d = duplicates::find(w.files, now);
            done("duplicates", &d);
            (p, l, d)
        });
        let docker = s.spawn(|| {
            let r = docker::scan_docker();
            done("docker", r.as_deref().unwrap_or(&[]));
            r
        });
        let tools = s.spawn(|| {
            let mut v = toolchains::scan_toolchains(home, &seen);
            done("toolchains", &v);
            let a = toolchains::scan_app_caches(home, &seen);
            done("app_caches", &a);
            v.extend(a);
            v
        });
        let apps = s.spawn(|| {
            let v = apps(home, &seen);
            done("apps", &v);
            v
        });
        let sys = s.spawn(|| {
            // Each returns one item or a list, depending on the system.
            let parts: [(&str, Vec<Item>); 3] = [
                ("logs", system::scan_logs(home, &seen).into_iter().collect()),
                ("trash", system::scan_trash(home, &seen).into_iter().collect()),
                ("packages", system::scan_packages(&seen).into_iter().collect()),
            ];
            let mut v: Vec<Item> = parts
                .into_iter()
                .flat_map(|(area, it)| {
                    let v: Vec<Item> = it.into_iter().collect();
                    done(area, &v);
                    v
                })
                .collect();
            let b = iphone::scan_backups(&iphone::backup_roots(home), now, &seen);
            done("iphone", &b);
            v.extend(b);
            let dl = downloads::dir(home).map(|d| downloads::find(&d, now, &seen)).unwrap_or_default();
            done("downloads", &dl);
            v.extend(dl);
            v
        });

        match walk.join() {
            Ok((p, l, d)) => {
                items.extend(p);
                items.extend(l);
                items.extend(d);
            }
            Err(_) => errors.extend(crashed(&["projects", "large_files", "duplicates"])),
        }
        match docker.join() {
            Ok(Ok(v)) => items.extend(v),
            Ok(Err(message)) => errors.push(ScanError { area: "docker".into(), message }),
            Err(_) => errors.extend(crashed(&["docker"])),
        }
        match tools.join() {
            Ok(v) => items.extend(v),
            Err(_) => errors.extend(crashed(&["toolchains", "app_caches"])),
        }
        match apps.join() {
            Ok(v) => items.extend(v),
            Err(_) => errors.extend(crashed(&["apps"])),
        }
        match sys.join() {
            Ok(v) => items.extend(v),
            Err(_) => errors.extend(crashed(&["logs", "trash", "packages", "iphone", "downloads"])),
        }
    });
    // A big old download is listed once, under Old downloads, not also under Large files.
    let old_downloads: HashSet<String> = items.iter().filter(|i| i.area == "downloads").filter_map(|i| i.path.clone()).collect();
    items.retain(|i| i.area != "large_files" || !i.path.as_ref().is_some_and(|p| old_downloads.contains(p)));

    // Leftovers need to know every installed app, so they come last.
    let claimed = claimed_names(&items);
    #[cfg(target_os = "macos")]
    let candidate = leftovers::mac_candidate;
    #[cfg(not(target_os = "macos"))]
    let candidate = |_: &str| true;
    let left = leftovers::find(&leftovers::roots(home), &claimed, &candidate, home, now, &seen);
    done("leftovers", &left);
    items.extend(left);

    assign_ids(&mut items);
    ScanResult { home: home.display().to_string(), os: std::env::consts::OS, items, disk: disk(home), errors }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn after_a_clean_removed_items_go_and_parents_shrink() {
        use crate::model::Action;
        let leaf = |id: &str, group: &'static str, size| {
            let mut i = Item::new("duplicates", group, id, size, Risk::Review, Action::None);
            i.id = id.into();
            i
        };
        let group = |id: &str, kids: Vec<Item>| {
            let mut g = leaf(id, if id == "p" { "project" } else { "duplicates" }, 0);
            g.children = kids;
            g
        };
        let items = vec![
            group("d", vec![leaf("d1", "dup_copy", 10), leaf("d2", "dup_copy", 10), leaf("d3", "dup_copy", 10)]),
            group("e", vec![leaf("e1", "dup_copy", 5), leaf("e2", "dup_copy", 5)]),
            group("p", vec![leaf("p1", "idle_projects", 7), leaf("p2", "idle_projects", 3)]),
            leaf("x", "large_files", 9),
        ];
        let gone: HashSet<String> = ["d3", "e2", "p1", "x"].map(String::from).into();
        let left = without(items, &gone);
        let ids: Vec<&str> = left.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, vec!["d", "p"], "a group with one copy left is no longer a duplicate");
        assert_eq!((left[0].size, left[0].meta.as_deref()), (10, Some("2 copies")));
        assert_eq!(left[1].size, 3);
    }

    #[test]
    fn only_internal_drives_are_scanned() {
        let (fixed, removable, cdrom, network) = (3, 2, 5, 4);
        let (sata, nvme, usb, sd, vhd_or_iso) = (11, 17, 7, 12, 15);
        assert!(is_data_drive(fixed, sata, false));
        assert!(is_data_drive(fixed, nvme, false));
        assert!(!is_data_drive(fixed, usb, false), "USB disk");
        assert!(!is_data_drive(removable, usb, true), "pen drive");
        assert!(!is_data_drive(fixed, sd, false), "SD card");
        assert!(!is_data_drive(fixed, vhd_or_iso, false), "mounted VHD");
        assert!(!is_data_drive(cdrom, vhd_or_iso, true), "mounted ISO");
        assert!(!is_data_drive(network, 0, false), "network drive");
        assert!(!is_data_drive(fixed, sata, true), "disk that says it is removable");
    }

    #[test]
    fn ids_are_unique_across_items_and_children() {
        let mut parent = Item::new("projects", "project", "p", 0, crate::model::Risk::Safe, crate::model::Action::None);
        parent.children = vec![
            Item::new("projects", "turbo", "a", 1, crate::model::Risk::Safe, crate::model::Action::None),
            Item::new("projects", "turbo", "b", 1, crate::model::Risk::Safe, crate::model::Action::None),
        ];
        let mut items = vec![parent, Item::new("trash", "trash", "Trash", 1, crate::model::Risk::Safe, crate::model::Action::None)];
        assign_ids(&mut items);
        let mut ids: Vec<&str> = items
            .iter()
            .flat_map(|i| std::iter::once(i).chain(i.children.iter()))
            .map(|i| i.id.as_str())
            .collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 4);
    }

    #[test]
    fn disk_reads_home_filesystem() {
        let d = disk(&crate::util::home());
        assert!(d.total > 0 && d.used + d.free <= d.total);
    }

    #[test]
    fn area_progress_splits_bytes_by_risk() {
        use crate::model::{Action, Progress, Risk};
        let mut project = Item::new("projects", "project", "p", 30, Risk::Review, Action::None);
        project.children = vec![
            Item::new("projects", "turbo", ".turbo", 20, Risk::Safe, Action::None),
            Item::new("projects", "active_projects", "node_modules", 10, Risk::Review, Action::None),
        ];
        let vol = Item::new("docker", "docker_volumes", "db", 5, Risk::Careful, Action::None);
        let mut items = vec![project, vol];
        let p = area_done("projects", &items);
        // The area's items come along, with the ids the final result gives them.
        assign_ids(&mut items);
        let want = Progress::Area { area: "projects".into(), size: 35, count: 3, safe: 20, review: 10, careful: 5, items };
        assert_eq!(serde_json::to_value(&p).unwrap(), serde_json::to_value(&want).unwrap());
    }

    #[test]
    fn ids_are_stable_across_scans_and_never_reused() {
        use crate::model::{Action, Risk};
        use std::path::Path;
        let folder = |p: &str| Item::new("projects", "idle_projects", p, 1, Risk::Safe, Action::None).at(Path::new(p));
        let scan = |paths: &[&str]| {
            let mut project = Item::new("projects", "project", "p", 0, Risk::Safe, Action::None).at(Path::new("/h/p"));
            project.children = paths.iter().map(|p| folder(p)).collect();
            let vol = Item::new("docker", "docker_volumes", "db", 1, Risk::Careful, Action::None);
            let mut items = vec![project, vol];
            assign_ids(&mut items);
            items
        };
        let before = scan(&["/h/p/a", "/h/p/b", "/h/p/c"]);
        let after = scan(&["/h/p/b", "/h/p/c"]); // a was cleaned
        let id_of = |items: &[Item], name: &str| {
            items.iter().flat_map(|i| std::iter::once(i).chain(i.children.iter())).find(|i| i.name == name).map(|i| i.id.clone())
        };
        for name in ["/h/p/b", "/h/p/c", "db", "p"] {
            assert_eq!(id_of(&before, name), id_of(&after, name), "{name} changed id");
        }
        let gone = id_of(&before, "/h/p/a").unwrap();
        assert!(after.iter().flat_map(|i| std::iter::once(i).chain(i.children.iter())).all(|i| i.id != gone));
    }
}
