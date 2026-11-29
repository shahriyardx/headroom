//! "Uninstall apps": finds installed apps and what they leave behind.
//! Each platform finds apps its own way; the item they produce is built here,
//! so the rules for parts, ticks and reasons are the same everywhere.

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "linux")]
pub mod pkgs;
#[cfg(any(target_os = "macos", test))]
pub mod macos;
#[cfg(any(windows, test))]
pub mod windows;

use crate::model::{Action, Item, Reason, Risk};
use crate::util::dir_size;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Everything a platform knows about one app.
pub struct Spec {
    /// Path that identifies the app (its launcher entry or `.app` bundle).
    pub id_path: PathBuf,
    pub name: String,
    pub meta: String,
    pub kind: &'static str,
    /// Short note under "App" in the card.
    pub app_desc: &'static str,
    pub action: Action,
    pub size: u64,
    pub locked: Option<String>,
    pub running: bool,
    /// Removed through the package manager (adds "No other package needs it").
    pub package: bool,
    /// The app part needs a look and is never ticked with the app (by-hand installs).
    pub review_app: bool,
    pub icon: Option<String>,
}

/// One app item with its parts. Nothing is ticked after a scan.
pub fn build(s: Spec, leftovers: Vec<(PathBuf, bool)>, seen: &Mutex<HashSet<(u64, u64)>>) -> Item {
    let locked = s.locked.is_some();
    let mut parts = vec![];
    // Running: Careful (cannot be picked). By hand: Review (pick it yourself).
    let app_risk = if s.running { Risk::Careful } else if s.review_app { Risk::Review } else { Risk::Safe };
    let mut app_part = Item::new("apps", "app_part", "App", s.size, app_risk, s.action)
        .at(&s.id_path)
        .meta(s.app_desc);
    app_part.selected = false;
    parts.push(app_part);

    let mut leftover_bytes = 0;
    for (path, cache) in leftovers {
        let is_dir = fs::symlink_metadata(&path).map(|m| m.is_dir()).unwrap_or(false);
        let size = if is_dir { dir_size(&path, seen) } else { fs::metadata(&path).map(|m| m.len()).unwrap_or(0) };
        leftover_bytes += size;
        let (name, risk, desc) =
            if cache { ("Cache", Risk::Safe, "made again if needed") } else { ("Settings and data", Risk::Review, "your settings and files") };
        let action = if is_dir { Action::RemoveDir(path.clone()) } else { Action::RemoveFiles(vec![path.clone()]) };
        let mut p = Item::new("apps", if cache { "app_cache" } else { "app_data" }, name, size, risk, action).at(&path).meta(desc);
        p.selected = false;
        parts.push(p);
    }

    let mut reasons = vec![];
    match &s.locked {
        Some(why) => reasons.push(Reason::bad(format!("{why}. Headroom will not remove it."))),
        None if s.package => reasons.push(Reason::ok("No other package needs it")),
        None => {}
    }
    reasons.push(if s.running { Reason::bad("Running now. Close it first.") } else { Reason::ok("Not running right now") });
    if parts.iter().any(|p| p.group == "app_data") {
        reasons.push(Reason::bad("Settings and data are removed too. Untick them to keep them."));
    }

    let mut item = Item::new("apps", "app", s.name, s.size + leftover_bytes, if locked { Risk::Careful } else { Risk::Safe }, Action::None)
        .at(&s.id_path)
        .meta(s.meta)
        .why(reasons);
    item.selected = false;
    item.kind = Some(s.kind);
    item.locked = locked;
    item.icon = s.icon;
    item.children = parts;
    item
}

/// A small image file as a data URL (at most 256 KB).
pub fn data_url(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok().filter(|b| !b.is_empty() && b.len() <= 256 * 1024)?;
    let mime = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) { "image/svg+xml" } else { "image/png" };
    Some(format!("data:{mime};base64,{}", base64(&bytes)))
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
    }
}
