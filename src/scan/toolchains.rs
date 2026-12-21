use crate::model::{Action, Item, Reason, Risk};
use crate::util::{dir_size, on_path};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
#[cfg(any(windows, test))]
use std::path::PathBuf;
use std::sync::Mutex;

const MIN: u64 = 1_000_000;

struct Tool {
    name: &'static str,
    dir: &'static str,
    cmd: Option<(&'static str, &'static [&'static str])>,
}

/// Where app caches live.
#[cfg(target_os = "macos")]
pub const CACHE_ROOT: &str = "Library/Caches";
#[cfg(not(any(target_os = "macos", windows)))]
pub const CACHE_ROOT: &str = ".cache";

#[cfg(windows)]
const TOOLS: &[Tool] = &[
    Tool { name: "go-build", dir: r"AppData\Local\go-build", cmd: Some(("go", &["clean", "-cache"])) },
    Tool { name: "uv", dir: r"AppData\Local\uv\cache", cmd: Some(("uv", &["cache", "clean"])) },
    Tool { name: "pnpm", dir: r"AppData\Local\pnpm-cache", cmd: None },
    Tool { name: "npm", dir: r"AppData\Local\npm-cache\_cacache", cmd: None },
    Tool { name: "bun", dir: r".bun\install\cache", cmd: None },
    Tool { name: "pip", dir: r"AppData\Local\pip\cache", cmd: None },
    Tool { name: "cargo", dir: r".cargo\registry\cache", cmd: None },
    Tool { name: "yarn", dir: r"AppData\Local\Yarn\Cache", cmd: None },
    Tool { name: "gradle", dir: r".gradle\caches", cmd: None },
    Tool { name: "NuGet", dir: r".nuget\packages", cmd: None },
];

#[cfg(not(any(target_os = "macos", windows)))]
const TOOLS: &[Tool] = &[
    Tool { name: "go-build", dir: ".cache/go-build", cmd: Some(("go", &["clean", "-cache"])) },
    Tool { name: "uv", dir: ".cache/uv", cmd: Some(("uv", &["cache", "clean"])) },
    Tool { name: "mise", dir: ".cache/mise", cmd: Some(("mise", &["cache", "clear"])) },
    Tool { name: "pnpm", dir: ".cache/pnpm", cmd: None },
    Tool { name: "npm", dir: ".npm/_cacache", cmd: Some(("npm", &["cache", "clean", "--force"])) },
    Tool { name: "bun", dir: ".bun/install/cache", cmd: Some(("bun", &["pm", "cache", "rm"])) },
    Tool { name: "pip", dir: ".cache/pip", cmd: None },
    Tool { name: "cargo", dir: ".cargo/registry/cache", cmd: None },
    Tool { name: "yarn", dir: ".cache/yarn", cmd: None },
    Tool { name: "gradle", dir: ".gradle/caches", cmd: None },
];

#[cfg(target_os = "macos")]
const TOOLS: &[Tool] = &[
    Tool { name: "go-build", dir: "Library/Caches/go-build", cmd: Some(("go", &["clean", "-cache"])) },
    Tool { name: "uv", dir: ".cache/uv", cmd: Some(("uv", &["cache", "clean"])) },
    Tool { name: "mise", dir: "Library/Caches/mise", cmd: Some(("mise", &["cache", "clear"])) },
    Tool { name: "pnpm", dir: "Library/Caches/pnpm", cmd: None },
    Tool { name: "npm", dir: ".npm/_cacache", cmd: Some(("npm", &["cache", "clean", "--force"])) },
    Tool { name: "bun", dir: ".bun/install/cache", cmd: Some(("bun", &["pm", "cache", "rm"])) },
    Tool { name: "pip", dir: "Library/Caches/pip", cmd: None },
    Tool { name: "cargo", dir: ".cargo/registry/cache", cmd: None },
    Tool { name: "yarn", dir: "Library/Caches/Yarn", cmd: None },
    Tool { name: "gradle", dir: ".gradle/caches", cmd: None },
    Tool { name: "Xcode DerivedData", dir: "Library/Developer/Xcode/DerivedData", cmd: None },
    Tool { name: "CocoaPods", dir: "Library/Caches/CocoaPods", cmd: None },
    Tool { name: "Simulator caches", dir: "Library/Developer/CoreSimulator/Caches", cmd: None },
    // Copied from a device the first time it is plugged in; copied again if needed.
    Tool { name: "iOS device support", dir: "Library/Developer/Xcode/iOS DeviceSupport", cmd: None },
    Tool { name: "watchOS device support", dir: "Library/Developer/Xcode/watchOS DeviceSupport", cmd: None },
];

pub fn scan_toolchains(home: &Path, seen: &Mutex<HashSet<(u64, u64)>>) -> Vec<Item> {
    let mut items: Vec<Item> = TOOLS
        .iter()
        .filter_map(|t| {
            let dir = home.join(t.dir);
            if !dir.is_dir() {
                return None;
            }
            let size = dir_size(&dir, seen);
            if size < MIN {
                return None;
            }
            let action = match t.cmd {
                Some((program, args)) if on_path(program) => {
                    Action::Run(program.into(), args.iter().map(|s| s.to_string()).collect())
                }
                _ => Action::EmptyDirs(vec![dir.clone()]),
            };
            Some(
                Item::new("toolchains", "toolchains", t.name, size, Risk::Safe, action)
                    .at(&dir)
                    .meta("Downloaded again when needed")
                    .why(vec![Reason::ok("The tool downloads these again when it needs them")]),
            )
        })
        .collect();
    items.sort_by(|a, b| b.size.cmp(&a.size));
    items
}

/// Windows: apps keep caches inside their own AppData folders.
#[cfg(windows)]
pub fn scan_app_caches(home: &Path, seen: &Mutex<HashSet<(u64, u64)>>) -> Vec<Item> {
    win_app_caches(&[home.join(r"AppData\Local"), home.join(r"AppData\LocalLow"), home.join(r"AppData\Roaming")], seen)
}

/// Folder names apps use for caches they rebuild: Chromium and Electron apps,
/// Firefox and Zen (`cache2`), and graphics drivers' shader caches.
#[cfg(any(windows, test))]
const WIN_CACHE_NAMES: &[&str] = &[
    "Cache", "Code Cache", "GPUCache", "CachedData", "DawnCache", "DawnGraphiteCache", "GrShaderCache", "ShaderCache", "cache2", "D3DSCache",
    "DXCache", "DxcCache", "GLCache",
];

/// AppData folders that are not one app's: Store apps, installs, temp files,
/// and developer caches shown under Toolchains.
#[cfg(any(windows, test))]
const WIN_SKIP: &[&str] = &["Packages", "Programs", "Temp", "CrashDumps", "npm-cache", "pnpm-cache", "pip", "uv", "go-build", "Yarn"];

/// One item per app (`Google Chrome`, `discord`) with every cache folder found
/// up to 5 levels inside it. Links and junctions are never entered.
#[cfg(any(windows, test))]
pub fn win_app_caches(roots: &[PathBuf], seen: &Mutex<HashSet<(u64, u64)>>) -> Vec<Item> {
    fn find(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            if WIN_CACHE_NAMES.iter().any(|c| c.eq_ignore_ascii_case(&name)) {
                out.push(e.path());
            } else if depth < 5 {
                find(&e.path(), depth + 1, out);
            }
        }
    }
    let mut groups: std::collections::BTreeMap<PathBuf, Vec<PathBuf>> = Default::default();
    for root in roots {
        let Ok(rd) = fs::read_dir(root) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) || WIN_SKIP.iter().any(|s| s.eq_ignore_ascii_case(&name)) {
                continue;
            }
            let mut found = vec![];
            if WIN_CACHE_NAMES.iter().any(|c| c.eq_ignore_ascii_case(&name)) {
                found.push(e.path()); // a cache folder at the top (D3DSCache)
            } else {
                find(&e.path(), 2, &mut found);
            }
            for c in found {
                // "Google\Chrome\...\Cache" belongs to "Google Chrome"; "discord\Cache" to "discord".
                let rel = c.strip_prefix(root).unwrap_or(&c);
                let parts: Vec<_> = rel.components().collect();
                // "zen\Profiles\..." is Zen's: "Profiles" names no app.
                let generic = parts.get(1).is_some_and(|p| ["Profiles", "User Data"].iter().any(|g| p.as_os_str().eq_ignore_ascii_case(g)));
                let key = if parts.len() > 2 && !generic { root.join(parts[0]).join(parts[1]) } else { root.join(parts[0]) };
                groups.entry(key).or_default().push(c);
            }
        }
    }
    let mut items: Vec<Item> = groups
        .into_iter()
        .filter_map(|(app, dirs)| {
            let size: u64 = dirs.iter().map(|d| dir_size(d, seen)).sum();
            let rel = roots.iter().find_map(|r| app.strip_prefix(r).ok()).unwrap_or(&app);
            let name = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join(" ");
            let n = dirs.len();
            (size >= MIN).then(|| {
                Item::new("app_caches", "app_caches", name, size, Risk::Review, Action::EmptyDirs(dirs))
                    .at(&app)
                    .meta(format!("{n} cache folder{}", if n == 1 { "" } else { "s" }))
                    .why(vec![
                        Reason::ok("Apps rebuild this cache when needed."),
                        Reason::bad("The next launch may take longer or require a download."),
                    ])
            })
        })
        .collect();
    items.sort_by(|a, b| b.size.cmp(&a.size));
    items
}

#[cfg(not(windows))]
pub fn scan_app_caches(home: &Path, seen: &Mutex<HashSet<(u64, u64)>>) -> Vec<Item> {
    let prefix = format!("{CACHE_ROOT}/");
    let claimed: Vec<&str> = TOOLS.iter().filter_map(|t| t.dir.strip_prefix(prefix.as_str())).collect();
    let Ok(rd) = fs::read_dir(home.join(CACHE_ROOT)) else { return vec![] };
    let mut items: Vec<Item> = rd
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if claimed.contains(&name.as_str()) {
                return None;
            }
            let p = e.path();
            let size = dir_size(&p, seen);
            (size >= MIN).then(|| {
                Item::new("app_caches", "app_caches", name, size, Risk::Review, Action::EmptyDirs(vec![p.clone()]))
                    .at(&p)
                    .why(vec![
                        Reason::ok("Apps rebuild this cache when needed."),
                        Reason::bad("The next launch may take longer or require a download."),
                    ])
            })
        })
        .collect();
    items.sort_by(|a, b| b.size.cmp(&a.size));
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("blob"), vec![1u8; 2_000_000]).unwrap();
    }

    #[test]
    fn splits_tool_caches_from_app_caches() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path();
        fill(&home.join(".cache/go-build"));
        fill(&home.join(".cache/mise"));
        fill(&home.join(".cache/google-chrome"));
        fs::create_dir_all(home.join(".cache/tiny")).unwrap(); // under 1 MB: hidden
        let seen = Mutex::new(HashSet::new());

        let mut tools: Vec<String> = scan_toolchains(home, &seen).into_iter().map(|i| i.name).collect();
        tools.sort();
        assert_eq!(tools, vec!["go-build", "mise"]);

        let apps = scan_app_caches(home, &seen);
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].name, "google-chrome");
        assert_eq!(apps[0].risk, Risk::Review);
        assert_eq!(apps[0].action, Action::EmptyDirs(vec![home.join(".cache/google-chrome")]));
    }

    #[test]
    fn windows_app_caches_are_cache_folders_inside_app_folders() {
        let t = tempfile::tempdir().unwrap();
        let local = t.path().join("Local");
        let roaming = t.path().join("Roaming");
        fill(&local.join("Google/Chrome/User Data/Default/Cache"));
        fill(&local.join("Google/Chrome/User Data/Default/Code Cache"));
        fill(&roaming.join("discord/Cache"));
        fill(&roaming.join("discord/Local Storage")); // data, not cache
        fill(&local.join("Packages/Some.App/LocalCache")); // Store apps: skipped
        fill(&local.join("npm-cache/_cacache")); // a developer cache, shown elsewhere
        fill(&local.join("Deep/a/b/c/d/e/Cache")); // too deep
        let seen = Mutex::new(HashSet::new());
        let mut items = win_app_caches(&[local.clone(), roaming.clone()], &seen);
        items.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["Google Chrome", "discord"]);
        let chrome = &items[0];
        assert_eq!(chrome.risk, Risk::Review);
        let Action::EmptyDirs(dirs) = &chrome.action else { panic!() };
        let mut dirs = dirs.clone();
        dirs.sort();
        assert_eq!(dirs, vec![local.join("Google/Chrome/User Data/Default/Cache"), local.join("Google/Chrome/User Data/Default/Code Cache")]);
        assert_eq!(items[1].action, Action::EmptyDirs(vec![roaming.join("discord/Cache")]));
    }

    #[test]
    fn windows_browser_and_graphics_caches() {
        let t = tempfile::tempdir().unwrap();
        let local = t.path().join("Local");
        fill(&local.join("Mozilla/Firefox/Profiles/abc.default-release/cache2"));
        fill(&local.join("zen/Profiles/x.Default/cache2"));
        fill(&local.join("NVIDIA/DXCache"));
        fill(&local.join("D3DSCache/0a1b")); // a cache folder at the top
        let seen = Mutex::new(HashSet::new());
        let mut names: Vec<String> = win_app_caches(&[local.clone()], &seen).into_iter().map(|i| i.name).collect();
        names.sort();
        assert_eq!(names, vec!["D3DSCache", "Mozilla Firefox", "NVIDIA", "zen"]);
    }
}
