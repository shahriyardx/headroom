//! iPhone and iPad backups made by Finder or iTunes (macOS, Windows).

use crate::model::{Action, Item, Reason, Risk};
use crate::util::{ago, days_since, dir_size};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

/// Folders that hold one subfolder per backup.
pub fn backup_roots(home: &Path) -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    return vec![home.join("Library/Application Support/MobileSync/Backup")];
    #[cfg(windows)]
    return vec![home.join(r"AppData\Roaming\Apple Computer\MobileSync\Backup"), home.join(r"Apple\MobileSync\Backup")];
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = home;
        vec![]
    }
}

/// The `<string>` value after `<key>key</key>` in an XML plist.
pub fn plist_string(xml: &str, key: &str) -> Option<String> {
    let at = xml.find(&format!("<key>{key}</key>"))?;
    let rest = &xml[at..];
    let start = rest.find("<string>")? + "<string>".len();
    let end = rest[start..].find("</string>")?;
    // The next value must belong to this key: no other key in between.
    if rest[..start].matches("<key>").count() > 1 {
        return None;
    }
    Some(rest[start..start + end].replace("&apos;", "'").replace("&amp;", "&").trim().to_string())
}

/// One item per backup. Nothing is ticked: a backup may be the only copy of
/// someone's photos and messages.
pub fn scan_backups(roots: &[PathBuf], now: SystemTime, seen: &Mutex<HashSet<(u64, u64)>>) -> Vec<Item> {
    struct B {
        path: PathBuf,
        device: String,
        model: String,
        days: u64,
    }
    let mut found = vec![];
    for root in roots {
        let Ok(rd) = fs::read_dir(root) else { continue };
        for e in rd.flatten() {
            if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let info = e.path().join("Info.plist");
            let xml = fs::read_to_string(&info).unwrap_or_default();
            let device = plist_string(&xml, "Device Name").unwrap_or_else(|| "iPhone or iPad".into());
            let model = plist_string(&xml, "Product Name").unwrap_or_default();
            let when = fs::metadata(&info).or_else(|_| e.metadata()).and_then(|m| m.modified()).unwrap_or(now);
            found.push(B { path: e.path(), device, model, days: days_since(when, now) });
        }
    }
    // The newest backup of each device.
    let mut newest: HashMap<&str, u64> = HashMap::new();
    for b in &found {
        let d = newest.entry(b.device.as_str()).or_insert(u64::MAX);
        *d = (*d).min(b.days);
    }
    let mut items: Vec<Item> = found
        .iter()
        .map(|b| {
            let latest = newest.get(b.device.as_str()) == Some(&b.days);
            let mut reasons = vec![Reason::ok(format!("Backed up {}", ago(b.days)))];
            reasons.push(if latest {
                Reason::bad("The newest backup of this device: keep it unless the device is backed up elsewhere")
            } else {
                Reason::ok("A newer backup of this device exists")
            });
            let meta = [b.model.as_str(), &format!("backed up {}", ago(b.days))].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
            let mut it = Item::new("iphone", "iphone_backups", b.device.clone(), dir_size(&b.path, seen), Risk::Review, Action::RemoveDir(b.path.clone()))
                .at(&b.path)
                .meta(meta)
                .why(reasons);
            it.selected = false;
            it
        })
        .collect();
    items.sort_by(|a, b| b.size.cmp(&a.size));
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = "<plist><dict><key>Build Version</key><string>22A</string><key>Device Name</key><string>Sam&apos;s iPhone</string><key>Product Name</key><string>iPhone 15</string></dict></plist>";

    #[test]
    fn reads_device_name_from_info_plist() {
        assert_eq!(plist_string(INFO, "Device Name").as_deref(), Some("Sam's iPhone"));
        assert_eq!(plist_string(INFO, "Product Name").as_deref(), Some("iPhone 15"));
        assert_eq!(plist_string(INFO, "Missing"), None);
        // A key with no string value never borrows the next key's value.
        assert_eq!(plist_string("<key>A</key><date>x</date><key>B</key><string>b</string>", "A"), None);
    }

    #[test]
    fn one_unticked_item_per_backup_newest_marked() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("Backup");
        for (id, kb) in [("aaa", 3000), ("bbb", 2000)] {
            let d = root.join(id);
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("Info.plist"), INFO).unwrap();
            fs::write(d.join("data"), vec![1u8; kb * 1024]).unwrap();
        }
        let seen = Mutex::new(HashSet::new());
        let items = scan_backups(&[root.clone(), t.path().join("missing")], SystemTime::now(), &seen);
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|i| !i.selected && i.risk == Risk::Review && i.name == "Sam's iPhone"));
        assert_eq!(items[0].action, Action::RemoveDir(root.join("aaa")));
    }
}
