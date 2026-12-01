//! Duplicates: files of 1 MB or more with exactly the same content.
//! Files are grouped by size, then by a hash of their first and last 64 KB,
//! then by a hash of their whole content, and finally compared byte by byte.
//! Hard links to one file are not copies.

use crate::model::{Action, Item, Reason, Risk};
use crate::util::{ago, days_since};
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hasher};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::SystemTime;

pub const MIN: u64 = 1_000_000;
const EDGE: u64 = 64 * 1024;

fn edges(p: &PathBuf, size: u64) -> Option<u64> {
    let mut f = File::open(p).ok()?;
    let mut h = DefaultHasher::new();
    let mut buf = vec![0u8; EDGE.min(size) as usize];
    f.read_exact(&mut buf).ok()?;
    h.write(&buf);
    if size > EDGE {
        f.seek(SeekFrom::End(-(EDGE.min(size) as i64))).ok()?;
        f.read_exact(&mut buf).ok()?;
        h.write(&buf);
    }
    Some(h.finish())
}

fn full(p: &PathBuf) -> Option<u64> {
    let mut f = File::open(p).ok()?;
    let mut h = DefaultHasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            return Some(h.finish());
        }
        h.write(&buf[..n]);
    }
}

/// Whether two files have exactly the same bytes. The hashes above only pick
/// which files to compare: they are fast, not proof (they can be made to collide).
fn same(a: &std::path::Path, b: &std::path::Path) -> bool {
    let (Ok(mut fa), Ok(mut fb)) = (File::open(a), File::open(b)) else { return false };
    let (mut ba, mut bb) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
    loop {
        let Ok(na) = fa.read(&mut ba) else { return false };
        if na == 0 {
            return fb.read(&mut bb).map(|n| n == 0).unwrap_or(false);
        }
        if fb.read_exact(&mut bb[..na]).is_err() || ba[..na] != bb[..na] {
            return false;
        }
    }
}

/// Split candidates into groups of 2+ files with identical bytes.
fn split_exact(paths: Vec<PathBuf>) -> Vec<Vec<PathBuf>> {
    let mut classes: Vec<Vec<PathBuf>> = vec![];
    for p in paths {
        match classes.iter_mut().find(|c| same(&c[0], &p)) {
            Some(c) => c.push(p),
            None => classes.push(vec![p]),
        }
    }
    classes.retain(|c| c.len() > 1);
    classes
}

/// Two readers: more only fight over the disk, and keep every core busy.
fn readers() -> &'static rayon::ThreadPool {
    static POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
    POOL.get_or_init(|| rayon::ThreadPoolBuilder::new().num_threads(2).build().expect("thread pool"))
}

/// Split `paths` into groups of 2+ that share `key`.
fn regroup(paths: Vec<PathBuf>, key: impl Fn(&PathBuf) -> Option<u64> + Sync + Send) -> Vec<Vec<PathBuf>> {
    let keyed: Vec<(u64, PathBuf)> = readers().install(|| paths.into_par_iter().filter_map(|p| key(&p).map(|k| (k, p))).collect());
    let mut m: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for (k, p) in keyed {
        m.entry(k).or_default().push(p);
    }
    m.into_values().filter(|g| g.len() > 1).collect()
}

/// Folders where tools keep their own copies of libraries (Go modules, vendored
/// code, Python packages). Copies there are the tools' business, not the user's.
const TOOL_DIRS: &[&[&str]] = &[&["go", "pkg", "mod"], &["vendor"], &["site-packages"], &["third_party"]];

fn in_library_copy(p: &std::path::Path) -> bool {
    let parts: Vec<String> = p.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
    TOOL_DIRS.iter().any(|seq| parts.windows(seq.len()).any(|w| w.iter().zip(seq.iter()).all(|(a, b)| a == b)))
}

/// Same file reached twice (hard links) is not a copy.
#[cfg(unix)]
fn one_per_inode(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let mut seen = std::collections::HashSet::new();
    paths.into_iter().filter(|p| fs::metadata(p).map(|m| seen.insert((m.dev(), m.ino()))).unwrap_or(false)).collect()
}
#[cfg(not(unix))]
fn one_per_inode(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths
}

/// Groups of identical files from `files` (path, size). One item per group:
/// its size is the space the extra copies take; its children are the copies,
/// oldest first. Nothing is ticked.
pub fn find(files: Vec<(PathBuf, u64)>, now: SystemTime) -> Vec<Item> {
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for (p, s) in files {
        if s >= MIN && !in_library_copy(&p) {
            by_size.entry(s).or_default().push(p);
        }
    }
    let mut groups: Vec<(u64, Vec<PathBuf>)> = vec![];
    for (size, paths) in by_size {
        let paths = one_per_inode(paths);
        if paths.len() < 2 {
            continue;
        }
        for g in regroup(paths, |p| edges(p, size)) {
            for g in regroup(g, full) {
                for g in split_exact(g) {
                    groups.push((size, g));
                }
            }
        }
    }
    let mut items: Vec<Item> = groups
        .into_iter()
        .map(|(size, paths)| {
            let mut copies: Vec<(PathBuf, SystemTime)> =
                paths.into_iter().map(|p| { let t = fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(now); (p, t) }).collect();
            copies.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
            let n = copies.len();
            let name = copies[0].0.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            let children = copies
                .iter()
                .map(|(p, t)| {
                    let mut c = Item::new("duplicates", "dup_copy", p.display().to_string(), size, Risk::Review, Action::TrashFile(p.clone()))
                        .at(p)
                        .meta(format!("changed {}", ago(days_since(*t, now))));
                    c.selected = false;
                    c
                })
                .collect();
            let mut it = Item::new("duplicates", "duplicates", name, size * (n as u64 - 1), Risk::Review, Action::None)
                .at(&copies[0].0)
                .meta(format!("{n} copies"))
                .why(vec![Reason::ok("The copies have exactly the same content"), Reason::bad("Keep at least one copy")]);
            it.selected = false;
            it.children = children;
            it
        })
        .collect();
    items.sort_by(|a, b| b.size.cmp(&a.size));
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_exact_copies_only() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let a = vec![7u8; 2_000_000];
        let mut b = a.clone();
        b[1_000_000] = 8; // same size, same start and end, different middle
        fs::write(d.join("one.mov"), &a).unwrap();
        fs::write(d.join("two.mov"), &a).unwrap();
        fs::write(d.join("near.mov"), &b).unwrap();
        fs::write(d.join("small1"), [1u8; 10]).unwrap();
        fs::write(d.join("small2"), [1u8; 10]).unwrap();
        #[cfg(unix)]
        fs::hard_link(d.join("one.mov"), d.join("link.mov")).unwrap();
        let files: Vec<(PathBuf, u64)> = fs::read_dir(d).unwrap().flatten().map(|e| (e.path(), e.metadata().unwrap().len())).collect();
        let items = find(files, SystemTime::now());
        assert_eq!(items.len(), 1);
        let g = &items[0];
        assert_eq!(g.size, 2_000_000, "space of the one extra copy");
        let mut copies: Vec<String> = g.children.iter().map(|c| c.name.rsplit('/').next().unwrap().to_string()).collect();
        copies.sort();
        assert_eq!(copies.len(), 2);
        assert!(copies.contains(&"two.mov".to_string()));
        assert!(!copies.contains(&"near.mov".to_string()));
        assert!(g.children.iter().all(|c| !c.selected && matches!(c.action, Action::TrashFile(_))));
    }

    #[test]
    fn same_compares_every_byte() {
        let t = tempfile::tempdir().unwrap();
        let (a, b, c) = (t.path().join("a"), t.path().join("b"), t.path().join("c"));
        let mut data = vec![5u8; 3_000_000];
        fs::write(&a, &data).unwrap();
        fs::write(&b, &data).unwrap();
        data[2_999_999] = 6;
        fs::write(&c, &data).unwrap();
        assert!(same(&a, &b));
        assert!(!same(&a, &c));
        assert!(!same(&a, &t.path().join("missing")));
        // Groups that only share a hash are split by real content.
        let groups = split_exact(vec![a.clone(), c.clone(), b.clone()]);
        assert_eq!(groups, vec![vec![a, b]]);
    }

    #[test]
    fn library_copies_inside_tool_folders_are_ignored() {
        assert!(in_library_copy(std::path::Path::new("/h/go/pkg/mod/golang.org/x/text@v0.3/unicode/tables.go")));
        assert!(in_library_copy(std::path::Path::new("/h/app/vendor/lib.so")));
        assert!(!in_library_copy(std::path::Path::new("/h/Videos/go/clip.mp4")));
    }
}
