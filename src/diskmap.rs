//! Disk map: how much space each folder in the home folder takes.
//! `build` measures everything once and keeps folder sizes in memory, so
//! moving through the map afterwards is instant. Read-only, except `trash`.

use crate::util::{allocated, cloud_only, FILES};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::SystemTime;

/// Folders smaller than this are not kept; they are measured again when shown.
const KEEP: u64 = 1_000_000;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Node {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub files: u64,
    pub dir: bool,
    /// Days since the last change.
    pub days: u64,
}

#[derive(Default)]
pub struct Map {
    root: PathBuf,
    dirs: HashMap<PathBuf, (u64, u64)>,
}

#[cfg(unix)]
fn device(m: &fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::dev(m)
}
#[cfg(not(unix))]
fn device(_: &fs::Metadata) -> u64 {
    0
}

/// (bytes, files) under `dir`. Links are never followed, other disks never
/// entered, hard-linked files counted once.
fn measure(dir: &Path, dev: u64, seen: &Mutex<HashSet<(u64, u64)>>, keep: &Mutex<HashMap<PathBuf, (u64, u64)>>) -> (u64, u64) {
    let Ok(rd) = fs::read_dir(dir) else { return (0, 0) };
    let entries: Vec<_> = rd.flatten().collect();
    let (bytes, files) = entries
        .par_iter()
        .map(|e| {
            let Ok(m) = e.metadata() else { return (0, 0) };
            let ft = m.file_type();
            if ft.is_symlink() || cloud_only(&m) {
                (0, 0)
            } else if ft.is_dir() {
                if device(&m) != dev { (0, 0) } else { measure(&e.path(), dev, seen, keep) }
            } else if ft.is_file() {
                FILES.fetch_add(1, Ordering::Relaxed);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    if m.nlink() > 1 && !seen.lock().unwrap().insert((m.dev(), m.ino())) {
                        return (0, 1);
                    }
                }
                (allocated(&m), 1)
            } else {
                (0, 0)
            }
        })
        .reduce(|| (0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    if bytes >= KEEP {
        keep.lock().unwrap().insert(dir.to_path_buf(), (bytes, files));
    }
    (bytes, files)
}

impl Map {
    /// Measure `root` and everything in it.
    pub fn build(root: &Path) -> Map {
        let dev = fs::metadata(root).map(|m| device(&m)).unwrap_or(0);
        let keep = Mutex::new(HashMap::new());
        let (b, f) = measure(root, dev, &Mutex::new(HashSet::new()), &keep);
        let mut dirs = keep.into_inner().unwrap();
        dirs.insert(root.to_path_buf(), (b, f));
        Map { root: root.to_path_buf(), dirs }
    }

    pub fn root(&self) -> Option<Node> {
        let (size, files) = *self.dirs.get(&self.root)?;
        Some(Node { name: "~".into(), path: self.root.display().to_string(), size, files, dir: true, days: 0 })
    }

    /// What is directly inside `dir`, biggest first. `dir` must be inside the map.
    pub fn list(&self, dir: &Path, now: SystemTime) -> Result<Vec<Node>, String> {
        if !dir.starts_with(&self.root) || dir.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
            return Err("Outside the map".into());
        }
        let rd = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut out: Vec<Node> = rd
            .flatten()
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                let ft = m.file_type();
                if ft.is_symlink() || !(ft.is_dir() || ft.is_file()) {
                    return None;
                }
                let p = e.path();
                let (size, files) = if ft.is_dir() {
                    self.dirs.get(&p).copied().unwrap_or_else(|| {
                        // Small or skipped (another disk): measure it now.
                        let keep = Mutex::new(HashMap::new());
                        let dev = fs::metadata(&self.root).map(|r| device(&r)).unwrap_or(0);
                        if device(&m) != dev { (0, 0) } else { measure(&p, dev, &Mutex::new(HashSet::new()), &keep) }
                    })
                } else {
                    (allocated(&m), 1)
                };
                let days = m.modified().ok().map(|t| crate::util::days_since(t, now)).unwrap_or(0);
                Some(Node { name: e.file_name().to_string_lossy().into_owned(), path: p.display().to_string(), size, files, dir: ft.is_dir(), days })
            })
            .collect();
        out.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
        Ok(out)
    }

    /// Recheck the confirmed entry against the current directory before moving it.
    pub fn trash(&mut self, node: &Node, home: &Path) -> Result<(), String> {
        let path = Path::new(&node.path);
        let parent = path.parent().ok_or("No parent folder")?;
        crate::clean::guard(path, home)?;
        let current = self.list(parent, SystemTime::now())?.into_iter()
            .find(|n| n.path == node.path).ok_or("It is gone already")?;
        if current.dir != node.dir || current.size != node.size {
            return Err("This item changed. Measure the folder again.".into());
        }
        crate::clean::guard(path, home)?;
        trash::delete(path).map_err(|e| e.to_string())?;
        self.forget(path, current.size, current.files);
        Ok(())
    }

    /// After `path` (of `size` bytes and `files` files) was removed: forget it
    /// and shrink every folder above it.
    pub fn forget(&mut self, path: &Path, size: u64, files: u64) {
        self.dirs.retain(|p, _| !p.starts_with(path));
        for a in path.ancestors().skip(1) {
            if let Some(v) = self.dirs.get_mut(a) {
                v.0 = v.0.saturating_sub(size);
                v.1 = v.1.saturating_sub(files);
            }
            if a == self.root {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trash_rejects_a_changed_file_or_the_map_root() {
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join("file");
        fs::write(&path, b"hello").unwrap();
        let mut map = Map::build(t.path());
        let mut file = map.list(t.path(), SystemTime::now()).unwrap().remove(0);
        file.size += 1;
        assert!(map.trash(&file, t.path()).is_err());
        assert!(map.trash(&map.root().unwrap(), t.path()).is_err());
        assert_eq!(fs::read(path).unwrap(), b"hello");
    }

    #[test]
    fn measures_lists_and_forgets() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path();
        fs::create_dir_all(h.join("Videos/big")).unwrap();
        fs::write(h.join("Videos/big/a.mov"), vec![1u8; 3_000_000]).unwrap();
        fs::write(h.join("Videos/b.mov"), vec![1u8; 1_500_000]).unwrap();
        fs::create_dir_all(h.join("small")).unwrap();
        fs::write(h.join("small/x"), b"x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(h.join("Videos"), h.join("link")).unwrap();

        let mut m = Map::build(h);
        let root = m.root().unwrap();
        assert!(root.size >= 4_500_000 && root.files == 3);
        let top = m.list(h, SystemTime::now()).unwrap();
        assert_eq!(top.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(), vec!["Videos", "small"], "biggest first, links left out");
        assert!(top[0].dir && top[0].files == 2);
        assert!(top[1].files == 1, "small folders are measured when shown");
        assert!(m.list(Path::new("/"), SystemTime::now()).is_err());
        assert!(m.list(&h.join("Videos/../.."), SystemTime::now()).is_err(), "no way out with ..");

        let big = m.list(&h.join("Videos"), SystemTime::now()).unwrap()[0].clone();
        m.forget(&h.join("Videos/big"), big.size, big.files);
        assert_eq!(m.root().unwrap().files, 2);
    }
}
