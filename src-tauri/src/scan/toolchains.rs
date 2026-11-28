use crate::model::{Action, Item, Reason, Risk};
use crate::util::{dir_size, on_path};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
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
#[cfg(not(target_os = "macos"))]
pub const CACHE_ROOT: &str = ".cache";

#[cfg(not(target_os = "macos"))]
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
                        Reason::ok("Apps make this again when they need it"),
                        Reason::bad("Some apps start slower or download things again"),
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
}
