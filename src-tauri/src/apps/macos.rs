//! macOS apps: `.app` bundles in /Applications and ~/Applications, and the
//! files they leave in ~/Library. The rules below are pure and tested on any OS;
//! `scan` itself only exists on macOS.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub struct Bundle {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub version: String,
}

/// A bundle id Headroom will use in a path: reverse-DNS characters only, no `..`.
/// The id comes from the app's own Info.plist, so it is untrusted.
fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('.')
        && !id.contains("..")
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// An app name Headroom will use as a single folder name.
fn safe_name(name: &str) -> bool {
    name.len() >= 3 && !name.starts_with('.') && !name.contains('/') && !name.contains('\0')
}

/// `plutil -convert json -o - Info.plist` output -> the fields Headroom needs.
pub fn parse_bundle(json: &str) -> Option<Bundle> {
    let v: Value = serde_json::from_str(json).ok()?;
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let id = s("CFBundleIdentifier");
    if !safe_id(&id) {
        return None;
    }
    let name = [s("CFBundleDisplayName"), s("CFBundleName"), s("CFBundleExecutable")].into_iter().find(|n| !n.is_empty())?;
    Some(Bundle { id, name, icon: s("CFBundleIconFile"), version: s("CFBundleShortVersionString") })
}

/// Apps Headroom never removes.
pub fn locked_reason(id: &str) -> Option<String> {
    if id.starts_with("com.apple.") {
        Some("Part of macOS".into())
    } else if id == "dev.shahriyardx.headroom" {
        Some("This is Headroom".into())
    } else {
        None
    }
}

/// Leftovers in ~/Library: everything named by the bundle id, plus folders named
/// exactly like the app unless another app shares that name (`others`, lower-case).
/// Returns (path, is_cache).
pub fn mac_leftovers(home: &Path, id: &str, name: &str, others: &[String]) -> Vec<(PathBuf, bool)> {
    if !safe_id(id) {
        return vec![];
    }
    let lib = home.join("Library");
    let mut want: Vec<(PathBuf, bool)> = vec![
        (lib.join("Caches").join(id), true),
        (lib.join("HTTPStorages").join(id), true),
        (lib.join("WebKit").join(id), true),
        (lib.join("Containers").join(id), false),
        (lib.join("Application Support").join(id), false),
        (lib.join("Preferences").join(format!("{id}.plist")), false),
        (lib.join("Saved Application State").join(format!("{id}.savedState")), false),
    ];
    let lower = name.to_lowercase();
    if safe_name(name) && !others.contains(&lower) {
        want.push((lib.join("Application Support").join(name), false));
        want.push((lib.join("Logs").join(name), true));
        want.push((lib.join("Caches").join(name), true));
    }
    // Every leftover must sit directly inside its ~/Library folder.
    want.into_iter()
        .filter(|(p, _)| p.parent().and_then(Path::parent) == Some(lib.as_path()))
        .filter(|(p, _)| fs::symlink_metadata(p).map(|m| !m.file_type().is_symlink()).unwrap_or(false))
        .collect()
}

#[cfg(target_os = "macos")]
pub fn scan(home: &Path, seen: &std::sync::Mutex<std::collections::HashSet<(u64, u64)>>) -> Vec<crate::model::Item> {
    use crate::model::Action;
    use crate::util::{dir_size, output};
    use rayon::prelude::*;
    use std::collections::HashMap;

    let mut found: Vec<(PathBuf, Bundle)> = vec![];
    for dir in [PathBuf::from("/Applications"), home.join("Applications")] {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let is_app = p.extension().is_some_and(|x| x == "app") && e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if !is_app {
                continue;
            }
            let plist = p.join("Contents/Info.plist");
            if let Some(b) = output("plutil", &["-convert", "json", "-o", "-", &plist.to_string_lossy()]).and_then(|j| parse_bundle(&j)) {
                found.push((p, b));
            }
        }
    }
    let mut claims: HashMap<String, usize> = HashMap::new();
    for (_, b) in &found {
        *claims.entry(b.name.to_lowercase()).or_default() += 1;
    }
    let shared: Vec<String> = claims.into_iter().filter(|(_, c)| *c > 1).map(|(n, _)| n).collect();
    let running = output("ps", &["-axo", "comm="]).unwrap_or_default();

    let mut items: Vec<_> = found
        .par_iter()
        .map(|(p, b)| {
            let store = p.join("Contents/_MASReceipt").exists();
            let inside = format!("{}/Contents/", p.display());
            let version = if b.version.is_empty() { String::new() } else { format!(" · {}", b.version) };
            super::build(
                super::Spec {
                    id_path: p.clone(),
                    name: b.name.clone(),
                    meta: format!("{} · {}{version}", if store { "App Store" } else { "App" }, b.id),
                    kind: if store { "appstore" } else { "mac" },
                    app_desc: "moves the app to the Trash",
                    action: Action::TrashApp(p.clone()),
                    size: dir_size(p, seen),
                    locked: locked_reason(&b.id),
                    running: running.lines().any(|l| l.starts_with(&inside)),
                    package: false,
                    review_app: false,
                    icon: icon_png(p, &b.icon),
                },
                mac_leftovers(home, &b.id, &b.name, &shared),
                seen,
            )
        })
        .collect();
    items.sort_by(|a, b| b.size.cmp(&a.size));
    items
}

/// The bundle's `.icns` converted to a 64 px PNG data URL with `sips`.
#[cfg(target_os = "macos")]
fn icon_png(app: &Path, icon: &str) -> Option<String> {
    use crate::util::output;
    if icon.is_empty() {
        return None;
    }
    let file = if icon.ends_with(".icns") { icon.to_string() } else { format!("{icon}.icns") };
    let icns = app.join("Contents/Resources").join(file);
    // Icons are converted in parallel: give every conversion its own file.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let out = std::env::temp_dir().join(format!("headroom-icon-{}-{n}.png", std::process::id()));
    output("sips", &["-s", "format", "png", "-Z", "64", &icns.to_string_lossy(), "--out", &out.to_string_lossy()])?;
    let url = super::data_url(&out);
    let _ = fs::remove_file(&out);
    url
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn reads_a_bundle_from_plutil_json() {
        let json = r#"{"CFBundleIdentifier":"com.spotify.client","CFBundleName":"Spotify","CFBundleDisplayName":"Spotify Music","CFBundleIconFile":"Icon","CFBundleExecutable":"Spotify","CFBundleShortVersionString":"1.2.3"}"#;
        let b = parse_bundle(json).unwrap();
        assert_eq!(b.id, "com.spotify.client");
        assert_eq!(b.name, "Spotify Music");
        assert_eq!(b.icon, "Icon");
        assert_eq!(b.version, "1.2.3");
        assert!(parse_bundle(r#"{"CFBundleName":"No id"}"#).is_none());
        assert!(parse_bundle("not json").is_none());
    }

    #[test]
    fn finds_mac_leftovers_by_bundle_id_and_exact_name() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path();
        let lib = h.join("Library");
        for d in [
            "Application Support/Spotify",
            "Caches/com.spotify.client",
            "Containers/com.spotify.client",
            "Saved Application State/com.spotify.client.savedState",
            "HTTPStorages/com.spotify.client",
            "Logs/Spotify",
            "Application Support/Spotify Extra",
            "Caches/com.spotify.client.helper",
        ] {
            fs::create_dir_all(lib.join(d)).unwrap();
        }
        fs::create_dir_all(lib.join("Preferences")).unwrap();
        fs::write(lib.join("Preferences/com.spotify.client.plist"), "x").unwrap();
        let mut found = mac_leftovers(h, "com.spotify.client", "Spotify", &[]);
        found.sort();
        let mut want = vec![
            (lib.join("Application Support/Spotify"), false),
            (lib.join("Caches/com.spotify.client"), true),
            (lib.join("Containers/com.spotify.client"), false),
            (lib.join("HTTPStorages/com.spotify.client"), true),
            (lib.join("Logs/Spotify"), true),
            (lib.join("Preferences/com.spotify.client.plist"), false),
            (lib.join("Saved Application State/com.spotify.client.savedState"), false),
        ];
        want.sort();
        assert_eq!(found, want);
        // A name another app also uses is shared: the name-based folders are skipped.
        let shared = mac_leftovers(h, "com.spotify.client", "Spotify", &["spotify".to_string()]);
        assert!(!shared.iter().any(|(p, _)| p.ends_with("Application Support/Spotify") || p.ends_with("Logs/Spotify")));
    }

    #[test]
    fn apple_apps_and_headroom_are_locked() {
        assert!(locked_reason("com.apple.Safari").is_some());
        assert!(locked_reason("dev.shahriyardx.headroom").is_some());
        assert!(locked_reason("com.spotify.client").is_none());
    }

    #[test]
    fn hostile_bundle_ids_and_names_never_reach_outside_library_folders() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path();
        fs::create_dir_all(h.join("Documents")).unwrap();
        fs::create_dir_all(h.join("Library/Caches")).unwrap();
        fs::create_dir_all(h.join("Library/Application Support")).unwrap();
        for id in ["../../Documents", "../Documents", "/Users/x", ".hidden", "a/b", ""] {
            assert!(mac_leftovers(h, id, "Evil", &[]).is_empty(), "id {id:?}");
        }
        for name in ["..", ".", "../../Documents", "a/b"] {
            assert!(mac_leftovers(h, "com.evil.app", name, &[]).is_empty(), "name {name:?}");
        }
        assert!(parse_bundle(r#"{"CFBundleIdentifier":"../../Documents","CFBundleName":"X"}"#).is_none());
    }
}
