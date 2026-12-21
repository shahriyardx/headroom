//! Linux apps: launcher entries, where each app came from, and its leftovers.

use crate::util::parse_iec;
use std::fs;
use std::path::{Path, PathBuf};

/// The parts of a `.desktop` file Headroom needs.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub exec: String,
    pub icon: String,
    pub wm_class: String,
}

/// Parse the `[Desktop Entry]` group. `None` for anything that is not a visible app.
pub fn parse_desktop(text: &str) -> Option<Entry> {
    let mut main = false;
    let mut e = Entry::default();
    let (mut kind, mut hidden) = (String::new(), false);
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            main = l == "[Desktop Entry]";
            continue;
        }
        let Some((k, v)) = l.split_once('=').filter(|_| main) else { continue };
        let v = v.trim().to_string();
        match k.trim() {
            "Type" => kind = v,
            "Name" => e.name = v,
            "Exec" => e.exec = v,
            "Icon" => e.icon = v,
            "StartupWMClass" => e.wm_class = v,
            "NoDisplay" | "Hidden" if v.eq_ignore_ascii_case("true") => hidden = true,
            _ => {}
        }
    }
    (kind == "Application" && !hidden && !e.name.is_empty() && !e.exec.is_empty()).then_some(e)
}

/// Split an `Exec` line into words, honouring double quotes.
fn words(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted, mut any) = (vec![], String::new(), false, false);
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The program an `Exec` line starts, skipping `env VAR=value` prefixes.
pub fn exec_program(exec: &str) -> String {
    words(exec)
        .into_iter()
        .find(|w| w != "env" && !(w.contains('=') && !w.starts_with('/')))
        .unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Flatpak(String),
    Snap(String),
    Steam(String),
    Web,
    AppImage(PathBuf),
    /// A program inside the home folder (checked further by `hand_dir`).
    Hand(PathBuf),
    /// A system program: its package is looked up with pacman, dpkg or rpm.
    Program(String),
}

/// Where an app comes from, from its `Exec` line and the folder its entry lives in.
pub fn detect(exec: &str, entry_dir: &Path, home: &Path) -> Source {
    let w = words(exec);
    let dir = entry_dir.to_string_lossy();
    let prog = exec_program(exec);
    if dir.contains("flatpak/exports") || prog == "flatpak" || prog.ends_with("/flatpak") {
        let id = w.iter().skip_while(|x| *x != "run").skip(1).find(|x| !x.starts_with('-'));
        if let Some(id) = id {
            return Source::Flatpak(id.clone());
        }
    }
    if dir.contains("snapd") || prog.starts_with("/snap/bin/") {
        return Source::Snap(prog.rsplit('/').next().unwrap_or(&prog).to_string());
    }
    if let Some(rest) = exec.split("steam://rungameid/").nth(1) {
        return Source::Steam(rest.chars().take_while(|c| c.is_ascii_digit()).collect());
    }
    if exec.contains("omarchy-launch-webapp") || exec.contains("omarchy-webapp-handler") || exec.contains("--app=") {
        return Source::Web;
    }
    if prog.to_lowercase().ends_with(".appimage") {
        return Source::AppImage(PathBuf::from(prog));
    }
    let p = PathBuf::from(&prog);
    if p.is_absolute() && p.starts_with(home) {
        return Source::Hand(p);
    }
    Source::Program(prog)
}

/// The folder of an app installed by hand: the parent of its `bin/`, inside home,
/// and named after the app (`zed.app` for zed). Anything else is not ours to remove.
pub fn hand_dir(bin: &Path, home: &Path, names: &[String]) -> Option<PathBuf> {
    let parent = bin.parent()?;
    if parent.file_name()? != "bin" {
        return None;
    }
    let dir = parent.parent()?;
    // Never home itself or a folder directly in it (~/Documents, ~/dev): an
    // install folder lives deeper (~/.local/zed.app, ~/opt/tool).
    if !dir.starts_with(home) || dir == home || dir.parent() == Some(home) {
        return None;
    }
    // A folder with source-control or project files is somebody's work, not an install.
    if [".git", "Cargo.toml", "package.json", "go.mod", "pyproject.toml"].iter().any(|m| dir.join(m).exists()) {
        return None;
    }
    let base = dir.file_name()?.to_string_lossy().to_lowercase();
    let base = base.strip_suffix(".app").unwrap_or(&base);
    names.iter().any(|n| n == base).then(|| dir.to_path_buf())
}

/// `pacman -Qi` output -> (installed size, packages that need this one).
pub fn parse_qi(text: &str) -> (u64, Vec<String>) {
    let (mut size, mut required, mut key) = (0, vec![], String::new());
    for line in text.lines() {
        let value = if line.starts_with(char::is_whitespace) {
            line.trim()
        } else if let Some((k, v)) = line.split_once(':') {
            key = k.trim().to_string();
            v.trim()
        } else {
            continue;
        };
        match key.as_str() {
            "Installed Size" => size = parse_iec(value),
            "Required By" => required.extend(value.split_whitespace().filter(|w| *w != "None").map(String::from)),
            _ => {}
        }
    }
    (size, required)
}

/// Folder names an app may use: lower-case, spaces as dashes, at least 3 characters.
pub fn candidate_names(raw: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut add = |s: &str| {
        let n = s.trim().to_lowercase().replace(' ', "-");
        if n.len() >= 3 && !out.contains(&n) {
            out.push(n);
        }
    };
    for r in raw {
        let base = r.rsplit('/').next().unwrap_or(r);
        let base = base.strip_suffix(".desktop").unwrap_or(base);
        add(base);
    }
    out
}

/// Folders every app shares. Never offered as one app's leftovers.
pub const SHARED: &[&str] = &[
    "gtk-2.0", "gtk-3.0", "gtk-4.0", "dconf", "pulse", "fontconfig", "systemd", "applications", "icons", "fonts",
    "mime", "trash", "autostart", "menus", "environment.d", "user-dirs.dirs", "xdg-desktop-portal", "keyrings",
    "recently-used.xbel", "flatpak", "nautilus", "thumbnails", "pipewire", "wireplumber", "hypr", "omarchy", "steam",
];

/// Leftover folders named exactly like one of `names` (ignoring case), skipping
/// shared names and names another installed app also uses (`others`).
/// Returns (path, is_cache).
pub fn find_leftovers(home: &Path, names: &[String], others: &[String]) -> Vec<(PathBuf, bool)> {
    let ours = |n: &str| {
        let n = n.to_lowercase();
        names.contains(&n) && !others.contains(&n) && !SHARED.contains(&n.as_str())
    };
    let mut out = vec![];
    for (root, cache) in [(".cache", true), (".config", false), (".local/share", false), (".local/state", false)] {
        let Ok(rd) = fs::read_dir(home.join(root)) else { continue };
        for e in rd.flatten() {
            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if is_dir && ours(&e.file_name().to_string_lossy()) {
                out.push((e.path(), cache));
            }
        }
    }
    // Hidden folders directly in home (~/.name) are not matched: command-line
    // tools use them too (~/.claude, ~/.npm), so a name match proves nothing.
    out
}

/// Programs that start other programs: terminals, shells, interpreters,
/// browsers and launch helpers. A launcher that runs one of them is not that program.
const WRAPPERS: &[&str] = &[
    "xdg-terminal-exec", "alacritty", "kitty", "foot", "footclient", "ghostty", "wezterm", "gnome-terminal", "konsole",
    "xterm", "sh", "bash", "zsh", "fish", "env", "setsid", "nohup", "python", "python3", "node", "java", "wine",
    "retroarch", "uwsm", "uwsm-app", "app2unit", "sudo", "pkexec", "flatpak", "steam", "xdg-open", "gtk-launch",
    "chromium", "google-chrome", "google-chrome-stable", "firefox", "brave", "electron",
];

/// Whether a launcher found only in the user's folder may claim `pkg`, the
/// package that owns the program it runs. A user copy of a system entry
/// (`overrides_system`) always may; otherwise the program must be the app itself.
pub fn trusted_owner(pkg: &str, prog: &str, names: &[String], overrides_system: bool) -> bool {
    if overrides_system {
        return true;
    }
    let base = prog.rsplit('/').next().unwrap_or(prog);
    if WRAPPERS.contains(&base) || base.starts_with("omarchy-") || base.starts_with("electron") {
        return false;
    }
    pkg == base || names.iter().any(|n| n == pkg)
}

/// A launcher icon Headroom may delete: a file in the private launcher icon folders,
/// used by this launcher only (`refs` counts launchers pointing at it).
pub fn own_icon(icon: &str, home: &Path, refs: &dyn Fn(&Path) -> usize) -> Option<PathBuf> {
    let p = PathBuf::from(icon);
    let private = p.starts_with(home.join(".local/share/applications/icons")) || p.starts_with(home.join(".local/share/icons"));
    (p.is_absolute() && private && refs(&p) == 1).then_some(p)
}

/// Names that have their own hidden folder (`~/.claude`) or command in
/// `~/.local/bin`: some tool owns them, so a launcher's name match proves nothing.
pub fn home_tools(names: &[String], home: &Path) -> Vec<String> {
    names
        .iter()
        .filter(|n| home.join(format!(".{n}")).exists() || home.join(".local/bin").join(n).exists())
        .cloned()
        .collect()
}

/// Names that are also a command belonging to some other program. Such names
/// are shared: `claude` is Claude Code, not the Claude desktop app.
pub fn foreign_commands(names: &[String], which: impl Fn(&str) -> Option<PathBuf>, ours: impl Fn(&Path) -> bool) -> Vec<String> {
    names.iter().filter(|n| which(n).is_some_and(|p| !ours(&p))).cloned().collect()
}

// ---------------------------------------------------------------------------
// Scanning (reads the disk and asks the package tool; the rules above are pure)
// ---------------------------------------------------------------------------

use crate::model::{Action, Item};
use super::pkgs::Tool;
use crate::util::{dir_size, output, valid_pkg};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;

/// Launcher entry folders, first wins per file name.
pub fn entry_dirs(home: &Path) -> Vec<PathBuf> {
    vec![
        home.join(".local/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
        PathBuf::from("/usr/share/applications"),
        home.join(".local/share/flatpak/exports/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
        PathBuf::from("/var/lib/snapd/desktop/applications"),
    ]
}

/// Executables of running processes, for the "close it first" check.
fn running_exes() -> Vec<PathBuf> {
    fs::read_dir("/proc")
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
                .filter_map(|e| fs::read_link(e.path().join("exe")).ok())
                .collect()
        })
        .unwrap_or_default()
}

pub fn scan(home: &Path, seen: &Mutex<HashSet<(u64, u64)>>) -> Vec<Item> {
    scan_dirs_running(home, &entry_dirs(home), &running_exes(), &running_appimages(), seen)
}

pub fn scan_dirs(home: &Path, dirs: &[PathBuf], exes: &[PathBuf], seen: &Mutex<HashSet<(u64, u64)>>) -> Vec<Item> {
    scan_dirs_running(home, dirs, exes, &[], seen)
}

struct Found {
    id: String,
    path: PathBuf,
    /// The system entry this one overrides, if any: it decides the owner.
    owner_file: PathBuf,
    entry: Entry,
    source: Source,
}

/// One app: its group key, display data, removal action and size.
struct App {
    key: String,
    kind: &'static str,
    name: String,
    meta: String,
    desktop: PathBuf,
    icon: String,
    names: Vec<String>,
    action: Action,
    size: u64,
    launchers: usize,
    locked: Option<String>,
    running: bool,
    /// Package name, for checking who owns a command.
    pkg: Option<String>,
}

fn scan_dirs_running(home: &Path, dirs: &[PathBuf], exes: &[PathBuf], appimages: &[PathBuf], seen: &Mutex<HashSet<(u64, u64)>>) -> Vec<Item> {
    // 1. Visible launcher entries, first folder wins; remember overridden system files.
    let mut by_id: BTreeMap<String, Found> = BTreeMap::new();
    let mut hidden: HashSet<String> = HashSet::new();
    for dir in dirs {
        let Ok(rd) = fs::read_dir(dir) else { continue };
        for e in rd.flatten() {
            let id = e.file_name().to_string_lossy().into_owned();
            if !id.ends_with(".desktop") {
                continue;
            }
            if let Some(f) = by_id.get_mut(&id) {
                if f.owner_file == f.path {
                    f.owner_file = e.path();
                }
                continue;
            }
            if hidden.contains(&id) {
                continue;
            }
            let Some(entry) = fs::read_to_string(e.path()).ok().and_then(|t| parse_desktop(&t)) else {
                hidden.insert(id); // a hidden user entry hides the system one too
                continue;
            };
            let source = detect(&entry.exec, dir, home);
            by_id.insert(id.clone(), Found { id, path: e.path(), owner_file: e.path(), entry, source });
        }
    }

    // 2. Who owns each entry (pacman lookups run in parallel).
    // AUR packages (pacman only): installed from outside the repositories.
    let foreign: HashSet<String> = if Tool::current() == Some(Tool::Pacman) { output("pacman", &["-Qqm"]).unwrap_or_default().lines().map(String::from).collect() } else { HashSet::new() };
    let found: Vec<Found> = by_id.into_values().collect();
    let mut icon_refs: HashMap<PathBuf, usize> = HashMap::new();
    for f in &found {
        *icon_refs.entry(PathBuf::from(&f.entry.icon)).or_default() += 1;
    }
    let apps: Vec<App> = found.par_iter().filter_map(|f| resolve(f, home, &foreign, &icon_refs)).collect();

    // 3. Group launchers that belong to the same app.
    let mut groups: BTreeMap<String, App> = BTreeMap::new();
    for a in apps {
        groups
            .entry(a.key.clone())
            .and_modify(|g| {
                g.launchers += 1;
                // Every launcher file goes with the app, not only the first one.
                if let (Action::TrashPaths(have), Action::TrashPaths(more)) = (&mut g.action, &a.action) {
                    for f in more {
                        if !have.contains(f) {
                            have.push(f.clone());
                        }
                    }
                }
                g.names.extend(a.names.iter().cloned());
                // "LibreOffice" over "LibreOffice Writer": the shortest launcher name.
                if a.name.len() < g.name.len() {
                    g.name = a.name.clone();
                    g.desktop = a.desktop.clone();
                    g.icon = a.icon.clone();
                }
            })
            .or_insert(a);
    }
    let apps: Vec<App> = groups.into_values().collect();

    // 4. Names claimed by more than one app are shared: no app owns those folders.
    let mut claims: HashMap<String, usize> = HashMap::new();
    for a in &apps {
        for n in a.names.iter().collect::<HashSet<_>>() {
            *claims.entry(n.clone()).or_default() += 1;
        }
    }
    let shared: Vec<String> = claims.into_iter().filter(|(_, c)| *c > 1).map(|(n, _)| n).collect();
    let icons = IconIndex::new(home);

    let mut items: Vec<Item> = apps.into_par_iter().map(|mut a| {
        a.running = a.running || is_running(&a, exes, appimages);
        let mut others = shared.clone();
        others.extend(foreign_commands(&a.names, which, |p| owns(&a, p)));
        for n in home_tools(&a.names, home) {
            let bin = home.join(".local/bin").join(&n);
            if home.join(format!(".{n}")).exists() || !owns(&a, &bin) {
                others.push(n);
            }
        }
        build_item(a, home, &others, &icons, seen)
    }).collect();
    items.sort_by(|a, b| b.size.cmp(&a.size));
    items
}

fn resolve(f: &Found, home: &Path, foreign: &HashSet<String>, icon_refs: &HashMap<PathBuf, usize>) -> Option<App> {
    let e = &f.entry;
    let prog = exec_program(&e.exec);
    let base_names = |extra: &[&str]| {
        let mut raw = vec![f.id.as_str(), e.name.as_str(), e.wm_class.as_str(), prog.as_str()];
        raw.extend_from_slice(extra);
        candidate_names(&raw)
    };
    let in_home = |p: &Path| p.starts_with(home);
    let user_icon = || own_icon(&e.icon, home, &|p| icon_refs.get(p).copied().unwrap_or(0)).filter(|p| p.is_file());
    let app = |key: String, kind, meta: String, action, size, names| App {
        key, kind, name: e.name.clone(), meta, desktop: f.path.clone(), icon: e.icon.clone(), names, action, size,
        launchers: 1, locked: None, running: false, pkg: None,
    };
    match &f.source {
        Source::Flatpak(id) => {
            let user = f.path.starts_with(home);
            let mut args = vec!["uninstall".to_string(), "-y".into()];
            if user {
                args.push("--user".into());
            }
            args.push(id.clone());
            let root = if user { home.join(".local/share/flatpak/app") } else { PathBuf::from("/var/lib/flatpak/app") };
            let seen = Mutex::new(HashSet::new());
            Some(app(format!("flatpak:{id}"), "flatpak", format!("Flatpak · {id}"), Action::Run("flatpak".into(), args), dir_size(&root.join(id), &seen), base_names(&[id])))
        }
        Source::Snap(name) => {
            let seen = Mutex::new(HashSet::new());
            Some(app(format!("snap:{name}"), "snap", format!("Snap · {name}"), Action::Run("pkexec".into(), vec!["snap".into(), "remove".into(), name.clone()]), dir_size(&PathBuf::from("/snap").join(name), &seen), base_names(&[name])))
        }
        Source::Steam(game) => {
            let manifest = home.join(format!(".local/share/Steam/steamapps/appmanifest_{game}.acf"));
            let size = fs::read_to_string(manifest).ok().and_then(|t| {
                t.lines().find(|l| l.contains("\"SizeOnDisk\"")).and_then(|l| l.split('"').nth(3)).and_then(|v| v.parse().ok())
            }).unwrap_or(0);
            let mut a = app(format!("steam:{game}"), "steam", format!("Steam game · {game}"), Action::Run("steam".into(), vec![format!("steam://uninstall/{game}")]), size, vec![]);
            a.names = vec![]; // games keep their saves in Steam; no leftover guessing
            Some(a)
        }
        Source::Web => {
            if !in_home(&f.path) {
                return None;
            }
            let mut files = vec![f.path.clone()];
            files.extend(user_icon());
            let size = files.iter().filter_map(|p| fs::metadata(p).ok()).map(|m| m.len()).sum();
            let site = e.exec.split_whitespace().find(|w| w.starts_with("http")).map(|u| u.trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/').to_string()).unwrap_or_default();
            let mut a = app(format!("web:{}", f.path.display()), "web", format!("Web app · {site}"), Action::TrashPaths(files), size, vec![]);
            a.names = vec![]; // a web app's data lives in the browser profile
            Some(a)
        }
        Source::AppImage(img) => {
            if !in_home(img) || !img.is_file() {
                return None;
            }
            let mut files = vec![img.clone()];
            if in_home(&f.path) {
                files.push(f.path.clone());
            }
            files.extend(user_icon());
            let size = fs::metadata(img).map(|m| m.len()).unwrap_or(0);
            let shown = img.strip_prefix(home).map(|r| format!("~/{}", r.display())).unwrap_or_default();
            Some(app(format!("appimage:{}", img.display()), "appimage", format!("AppImage · {shown}"), Action::TrashPaths(files), size, base_names(&[])))
        }
        Source::Hand(bin) => {
            let names = base_names(&[]);
            let dir = hand_dir(bin, home, &names)?;
            let mut files = vec![dir.clone()];
            if in_home(&f.path) {
                files.push(f.path.clone());
            }
            let seen = Mutex::new(HashSet::new());
            let shown = dir.strip_prefix(home).map(|r| format!("~/{}", r.display())).unwrap_or_default();
            Some(app(format!("hand:{}", dir.display()), "hand", format!("Installed by hand · {shown}"), Action::TrashPaths(files), dir_size(&dir, &seen), names))
        }
        Source::Program(prog) => {
            let tool = Tool::current()?;
            let owner = |p: &Path| tool.owner(p);
            let pkg = if f.owner_file.starts_with("/usr") { owner(&f.owner_file) } else { None }
                .or_else(|| which(prog).and_then(|p| owner(&p)))?;
            // A launcher only in the user's folder that runs a terminal, shell or
            // helper must not claim that helper's package (Omarchy's "Docker"
            // launcher runs xdg-terminal-exec).
            let overrides_system = f.owner_file != f.path && f.owner_file.starts_with("/usr");
            if !f.path.starts_with("/usr") && !trusted_owner(&pkg, prog, &base_names(&[]), overrides_system) {
                return None;
            }
            if !valid_pkg(&pkg) {
                return None;
            }
            let (size, locked) = tool.info(&pkg);
            let aur = foreign.contains(&pkg);
            let (kind, label) = if aur { ("aur", "AUR") } else { (tool.kind(), tool.label()) };
            let mut a = app(format!("package:{pkg}"), kind, format!("{label} · {pkg}"), Action::Packages(vec![pkg.clone()]), size, base_names(&[&pkg]));
            a.pkg = Some(pkg.clone());
            a.locked = locked;
            Some(a)
        }
    }
}

fn which(prog: &str) -> Option<PathBuf> {
    let p = PathBuf::from(prog);
    if p.is_absolute() {
        return p.is_file().then_some(p);
    }
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(prog)).find(|p| p.is_file())
}

/// Whether a command on PATH is part of this app.
fn owns(a: &App, p: &Path) -> bool {
    match (&a.pkg, &a.action) {
        (Some(pkg), _) => Tool::current().and_then(|t| t.owner(p)).is_some_and(|o| &o == pkg),
        // Commands are often links (~/.local/bin/zed -> ~/.local/zed.app/bin/zed).
        (None, Action::TrashPaths(files)) => {
            let real = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
            files.iter().any(|f| real.starts_with(f))
        }
        _ => false,
    }
}

/// Whether an app is running: a process executable is one of its package's
/// files (`pkg_files`, from `Tool::files`), lies inside one of its own paths,
/// or a running AppImage is one of them.
pub fn running_in(pkg_files: Option<&str>, own: &[PathBuf], exes: &[PathBuf], appimages: &[PathBuf]) -> bool {
    if let Some(files) = pkg_files {
        let files: HashSet<&str> = files.lines().collect();
        // Debian lists some files as /bin/x; the process runs as /usr/bin/x.
        let listed = |e: &Path| e.to_str().is_some_and(|s| files.contains(s) || s.strip_prefix("/usr").is_some_and(|r| files.contains(r)));
        if exes.iter().any(|e| listed(e)) {
            return true;
        }
    }
    own.iter().any(|o| exes.iter().any(|e| e.starts_with(o)) || appimages.contains(o))
}

fn is_running(a: &App, exes: &[PathBuf], appimages: &[PathBuf]) -> bool {
    let files = a.pkg.as_ref().and_then(|p| Tool::current()?.files(p));
    let own: Vec<PathBuf> = match &a.action {
        Action::TrashPaths(paths) if matches!(a.kind, "appimage" | "hand") => paths.first().cloned().into_iter().collect(),
        _ => vec![],
    };
    running_in(files.as_deref(), &own, exes, appimages)
}

/// Paths of running AppImages, from each process's `APPIMAGE` variable.
fn running_appimages() -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir("/proc") else { return vec![] };
    rd.flatten()
        .filter_map(|e| fs::read(e.path().join("environ")).ok())
        .filter_map(|env| {
            env.split(|b| *b == 0)
                .find_map(|kv| kv.strip_prefix(b"APPIMAGE="))
                .map(|v| PathBuf::from(String::from_utf8_lossy(v).into_owned()))
        })
        .collect()
}

fn build_item(a: App, home: &Path, shared: &[String], icons: &IconIndex, seen: &Mutex<HashSet<(u64, u64)>>) -> Item {
    let app_desc = match a.kind {
        "package" | "aur" => "removes the package",
        "flatpak" | "snap" => "removes the app",
        "steam" => "Steam asks to confirm",
        "web" => "launcher and icon",
        "appimage" => "the AppImage file",
        _ => "the install folder",
    };
    let mut meta = a.meta.clone();
    if a.launchers > 1 {
        meta.push_str(&format!(" · {} launchers", a.launchers));
    }
    let mut leftovers = find_leftovers(home, &a.names, shared);
    // A Flatpak keeps its settings and data in ~/.var/app/<id>.
    if let Some(id) = a.key.strip_prefix("flatpak:") {
        // Flatpak ids are reverse-DNS: they always contain a dot.
        let safe = id.contains('.') && !id.starts_with('.') && !id.contains("..") && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
        let data = home.join(".var/app").join(id);
        if safe && fs::symlink_metadata(&data).is_ok_and(|m| m.is_dir()) {
            leftovers.push((data, false));
        }
    }
    super::build(
        super::Spec {
            id_path: a.desktop.clone(),
            name: a.name.clone(),
            meta,
            kind: a.kind,
            app_desc,
            action: a.action.clone(),
            size: a.size,
            locked: a.locked.clone(),
            running: a.running,
            package: matches!(a.kind, "package" | "aur"),
            review_app: a.kind == "hand",
            icon: icons.data_url(&a.icon),
        },
        leftovers,
        seen,
    )
}

/// Finds icon files by name (ignoring case) in the usual theme folders.
struct IconIndex(HashMap<String, PathBuf>);

impl IconIndex {
    fn new(home: &Path) -> Self {
        let mut dirs = vec![];
        for base in [home.join(".local/share/icons/hicolor"), PathBuf::from("/usr/share/icons/hicolor"), PathBuf::from("/var/lib/flatpak/exports/share/icons/hicolor"), home.join(".local/share/flatpak/exports/share/icons/hicolor")] {
            for size in ["64x64", "48x48", "128x128", "256x256", "scalable"] {
                dirs.push(base.join(size).join("apps"));
            }
        }
        dirs.push(home.join(".local/share/applications/icons"));
        dirs.push(PathBuf::from("/usr/share/pixmaps"));
        let mut map = HashMap::new();
        for d in dirs {
            let Ok(rd) = fs::read_dir(d) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                if ext == "png" || ext == "svg" {
                    let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
                    map.entry(stem).or_insert(p);
                }
            }
        }
        IconIndex(map)
    }

    /// The icon as a data URL, at most 256 KB.
    fn data_url(&self, icon: &str) -> Option<String> {
        let p = PathBuf::from(icon);
        let path = if p.is_absolute() { p } else { self.0.get(&icon.to_lowercase())?.clone() };
        super::data_url(&path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Action, Risk};
    use std::fs;

    #[test]
    fn parses_launcher_entries_and_skips_hidden_ones() {
        let e = parse_desktop("[Desktop Entry]\nType=Application\nName=Chromium\nName[de]=X\nExec=/usr/bin/chromium %U\nIcon=chromium\nStartupWMClass=chromium-browser\n\n[Desktop Action new]\nName=New window\nExec=evil\n").unwrap();
        assert_eq!(e.name, "Chromium");
        assert_eq!(e.exec, "/usr/bin/chromium %U");
        assert_eq!(e.icon, "chromium");
        assert_eq!(e.wm_class, "chromium-browser");
        assert!(parse_desktop("[Desktop Entry]\nType=Application\nName=X\nExec=x\nNoDisplay=true\n").is_none());
        assert!(parse_desktop("[Desktop Entry]\nType=Link\nName=X\nURL=x\n").is_none());
        assert!(parse_desktop("[Desktop Entry]\nType=Application\nName=X\nExec=x\nHidden=true\n").is_none());
    }

    #[test]
    fn finds_the_program_in_exec() {
        assert_eq!(exec_program("/usr/bin/chromium %U"), "/usr/bin/chromium");
        assert_eq!(exec_program(r#""/home/u/Applications/T3 Code.AppImage" --no-sandbox"#), "/home/u/Applications/T3 Code.AppImage");
        assert_eq!(exec_program("env GDK_BACKEND=x11 typora --enable-wayland-ime %U"), "typora");
    }

    #[test]
    fn detects_the_source_of_an_app() {
        let home = Path::new("/home/u");
        let d = |exec: &str| detect(exec, Path::new("/usr/share/applications"), home);
        assert_eq!(d("flatpak run --branch=stable org.gimp.GIMP @@u %U @@"), Source::Flatpak("org.gimp.GIMP".into()));
        assert_eq!(d("/snap/bin/spotify %U"), Source::Snap("spotify".into()));
        assert_eq!(d("steam steam://rungameid/227300"), Source::Steam("227300".into()));
        assert_eq!(d("omarchy-launch-webapp https://web.whatsapp.com/"), Source::Web);
        assert_eq!(d("omarchy-webapp-handler-hey %u"), Source::Web);
        assert_eq!(d("chromium --app=https://x.com"), Source::Web);
        assert_eq!(d(r#""/home/u/Applications/T3.AppImage""#), Source::AppImage(PathBuf::from("/home/u/Applications/T3.AppImage")));
        assert_eq!(d("/home/u/.local/zed.app/bin/zed %U"), Source::Hand(PathBuf::from("/home/u/.local/zed.app/bin/zed")));
        assert_eq!(d("chromium %U"), Source::Program("chromium".into()));
    }

    #[test]
    fn hand_installed_folder_must_be_named_after_the_app() {
        let home = Path::new("/home/u");
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(hand_dir(Path::new("/home/u/.local/zed.app/bin/zed"), home, &names(&["zed"])), Some(PathBuf::from("/home/u/.local/zed.app")));
        // ~/.local/bin/headroom must never become ~/.local
        assert_eq!(hand_dir(Path::new("/home/u/.local/bin/headroom"), home, &names(&["headroom"])), None);
        assert_eq!(hand_dir(Path::new("/home/u/bin/tool"), home, &names(&["tool"])), None);
        assert_eq!(hand_dir(Path::new("/home/u/apps/ac"), home, &names(&["ac"])), None);
        assert_eq!(hand_dir(Path::new("/opt/zed.app/bin/zed"), home, &names(&["zed"])), None);
        // A crafted launcher named "Documents" must not reach ~/Documents.
        assert_eq!(hand_dir(Path::new("/home/u/Documents/bin/x"), home, &names(&["documents"])), None);
    }

    #[test]
    fn reads_size_and_dependents_from_pacman() {
        let qi = "Name            : chromium\nInstalled Size  : 431.10 MiB\nRequired By     : None\n";
        assert_eq!(parse_qi(qi), ((431.10f64 * 1048576.0).round() as u64, vec![]));
        let qi = "Name            : hype\nRequired By     : omarchy  omarchy-extra\n                  third\nOptional For    : None\nInstalled Size  : 4.10 MiB\n";
        let (size, req) = parse_qi(qi);
        assert_eq!(req, vec!["omarchy", "omarchy-extra", "third"]);
        assert_eq!(size, (4.10f64 * 1048576.0).round() as u64);
    }

    #[test]
    fn candidate_names_cover_common_folder_names() {
        let mut n = candidate_names(&["google-chrome.desktop", "Google Chrome", "google-chrome-stable", "", "/usr/bin/google-chrome-stable"]);
        n.sort();
        assert_eq!(n, vec!["google-chrome", "google-chrome-stable"]);
        assert!(candidate_names(&["ab"]).is_empty(), "names under 3 characters are dropped");
    }

    #[test]
    fn leftovers_match_exact_names_only_and_skip_shared_folders() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path();
        for d in [".config/chromium", ".cache/chromium", ".config/chromium-extra", ".config/gtk-3.0", ".config/Code", ".local/share/Chromium"] {
            fs::create_dir_all(h.join(d)).unwrap();
        }
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut found = find_leftovers(h, &names(&["chromium", "gtk-3.0"]), &names(&[]));
        found.sort();
        assert_eq!(
            found,
            vec![
                (h.join(".cache/chromium"), true),
                (h.join(".config/chromium"), false),
                (h.join(".local/share/Chromium"), false),
            ]
        );
        // A folder another installed app also claims is shared: never offered.
        assert!(find_leftovers(h, &names(&["code"]), &names(&["code"])).is_empty());
    }

    #[test]
    fn package_names_are_checked() {
        assert!(crate::util::valid_pkg("libreoffice-fresh"));
        assert!(crate::util::valid_pkg("gtk+3"));
        assert!(crate::util::valid_pkg("NetworkManager"));
        assert!(!crate::util::valid_pkg("-Rdd"));
        assert!(!crate::util::valid_pkg("a b"));
    }

    #[test]
    fn scans_a_fake_home_with_an_appimage_and_a_web_app() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path();
        let apps = h.join(".local/share/applications");
        fs::create_dir_all(apps.join("icons")).unwrap();
        fs::create_dir_all(h.join("Applications")).unwrap();
        fs::write(h.join("Applications/T3.AppImage"), vec![0u8; 5000]).unwrap();
        fs::write(apps.join("icons/T3.png"), [137, 80, 78, 71]).unwrap();
        fs::write(apps.join("icons/WhatsApp.png"), [137, 80, 78, 71]).unwrap();
        fs::write(
            apps.join("t3code.desktop"),
            format!("[Desktop Entry]\nType=Application\nName=T3 Code\nExec=\"{}\" %U\nIcon={}\nStartupWMClass=t3code\n", h.join("Applications/T3.AppImage").display(), apps.join("icons/T3.png").display()),
        )
        .unwrap();
        fs::write(
            apps.join("WhatsApp.desktop"),
            format!("[Desktop Entry]\nType=Application\nName=WhatsApp\nExec=omarchy-launch-webapp https://web.whatsapp.com/\nIcon={}\n", apps.join("icons/WhatsApp.png").display()),
        )
        .unwrap();
        fs::write(apps.join("hidden.desktop"), "[Desktop Entry]\nType=Application\nName=Hidden\nExec=x\nNoDisplay=true\n").unwrap();
        for d in [".config/t3code", ".cache/t3code", ".config/gtk-3.0"] {
            fs::create_dir_all(h.join(d)).unwrap();
            fs::write(h.join(d).join("f"), "x").unwrap();
        }
        let seen = std::sync::Mutex::new(std::collections::HashSet::new());

        let mut items = scan_dirs(h, &[apps.clone()], &[], &seen);
        items.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["T3 Code", "WhatsApp"]);

        let t3 = &items[0];
        assert_eq!(t3.kind, Some("appimage"));
        assert!(t3.icon.as_deref().unwrap().starts_with("data:image/png;base64,"));
        assert!(t3.children.iter().all(|c| !c.selected), "nothing is ticked after a scan");
        let part = |n: &str| t3.children.iter().find(|c| c.name == n).unwrap();
        assert_eq!(
            part("App").action,
            Action::TrashPaths(vec![h.join("Applications/T3.AppImage"), apps.join("t3code.desktop"), apps.join("icons/T3.png")])
        );
        assert_eq!(part("Cache").risk, Risk::Safe);
        assert_eq!(part("Cache").action, Action::RemoveDir(h.join(".cache/t3code")));
        assert_eq!(part("Settings and data").risk, Risk::Review);
        assert!(t3.children.iter().all(|c| !c.path.as_deref().unwrap_or("").contains("gtk-3.0")));

        let wa = &items[1];
        assert_eq!(wa.kind, Some("web"));
        assert_eq!(wa.children.len(), 1);
        assert_eq!(wa.children[0].action, Action::TrashPaths(vec![apps.join("WhatsApp.desktop"), apps.join("icons/WhatsApp.png")]));
    }

    #[test]
    fn a_command_from_another_program_makes_its_name_shared() {
        // Claude Desktop runs `claude-desktop`; `claude` is Claude Code, another program.
        let names = vec!["claude".to_string(), "claude-desktop".to_string(), "chromium".to_string()];
        let which = |n: &str| match n {
            "claude" => Some(PathBuf::from("/home/u/.local/bin/claude")),
            "claude-desktop" => Some(PathBuf::from("/usr/bin/claude-desktop")),
            "chromium" => Some(PathBuf::from("/usr/bin/chromium")),
            _ => None,
        };
        let ours = |p: &Path| p == Path::new("/usr/bin/claude-desktop") || p == Path::new("/usr/bin/chromium");
        assert_eq!(foreign_commands(&names, which, ours), vec!["claude".to_string()]);
    }

    #[test]
    fn hidden_folders_in_home_are_never_leftovers() {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir_all(t.path().join(".claude")).unwrap();
        assert!(find_leftovers(t.path(), &["claude".to_string()], &[]).is_empty());
    }

    #[test]
    fn launchers_that_run_a_wrapper_never_own_its_package() {
        let n = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // Omarchy's Docker launcher runs a terminal: it does not own xdg-terminal-exec.
        assert!(!trusted_owner("xdg-terminal-exec", "xdg-terminal-exec", &n(&["docker"]), false));
        assert!(!trusted_owner("retroarch", "retroarch", &n(&["tetris"]), false));
        assert!(!trusted_owner("alacritty", "alacritty", &n(&["vim"]), false));
        assert!(!trusted_owner("omarchy", "omarchy-launch-tui", &n(&["btop"]), false));
        assert!(!trusted_owner("flatpak", "/usr/bin/flatpak", &n(&["gimp"]), false));
        // A launcher for the program itself does own it.
        assert!(trusted_owner("claude-desktop", "claude-desktop", &n(&["com.anthropic.claude"]), false));
        assert!(trusted_owner("vlc", "/usr/bin/vlc", &n(&["vlc"]), false));
        // A user copy of a system entry keeps the system entry's owner.
        assert!(trusted_owner("typora", "typora", &n(&["typora"]), true));
    }

    #[test]
    fn copied_flatpak_launchers_are_flatpak() {
        let d = detect("/usr/bin/flatpak run --branch=stable org.gimp.GIMP", Path::new("/home/u/.local/share/applications"), Path::new("/home/u"));
        assert_eq!(d, Source::Flatpak("org.gimp.GIMP".into()));
    }

    #[test]
    fn hand_installed_folder_is_never_a_project_checkout() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path();
        fs::create_dir_all(h.join("dev/mytool/bin")).unwrap();
        fs::create_dir_all(h.join("dev/mytool/.git")).unwrap();
        let names = vec!["mytool".to_string()];
        assert_eq!(hand_dir(&h.join("dev/mytool/bin/mytool"), h, &names), None);
        fs::create_dir_all(h.join(".local/zed.app/bin")).unwrap();
        assert_eq!(hand_dir(&h.join(".local/zed.app/bin/zed"), h, &["zed".into()]), Some(h.join(".local/zed.app")));
    }

    #[test]
    fn only_private_launcher_icons_are_removed() {
        let h = Path::new("/home/u");
        let one = |p: &str| own_icon(p, h, &|_| 1);
        assert_eq!(one("/home/u/.local/share/applications/icons/WhatsApp.png"), Some(PathBuf::from("/home/u/.local/share/applications/icons/WhatsApp.png")));
        assert_eq!(one("/home/u/Pictures/logo.png"), None, "a photo is not a launcher icon");
        assert_eq!(one("whatsapp"), None, "theme names are not files we own");
        assert_eq!(own_icon("/home/u/.local/share/applications/icons/X.png", h, &|_| 2), None, "shared by two launchers");
    }

    #[test]
    fn reverse_dns_ids_do_not_add_their_last_part() {
        assert_eq!(candidate_names(&["com.anthropic.Claude.desktop"]), vec!["com.anthropic.claude"]);
    }

    #[test]
    fn names_with_their_own_dot_folder_or_command_belong_to_another_tool() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path();
        fs::create_dir_all(h.join(".claude")).unwrap();
        fs::create_dir_all(h.join(".local/bin")).unwrap();
        fs::write(h.join(".local/bin/codex"), "").unwrap();
        let names = vec!["claude".to_string(), "codex".to_string(), "spotify".to_string()];
        assert_eq!(home_tools(&names, h), vec!["claude".to_string(), "codex".to_string()]);
    }

    #[test]
    fn running_check_uses_package_files_and_appimage_paths() {
        let files = "/opt/google/chrome/\n/opt/google/chrome/chrome\n/usr/bin/google-chrome-stable\n";
        let exes = vec![PathBuf::from("/opt/google/chrome/chrome"), PathBuf::from("/home/u/.local/bin/claude")];
        assert!(running_in(Some(files), &[], &exes, &[]));
        // Claude Code running must not mark Claude Desktop as running.
        assert!(!running_in(Some("/usr/bin/claude-desktop\n/usr/lib/claude-desktop/app\n"), &[], &exes, &[]));
        let img = PathBuf::from("/home/u/Applications/T3.AppImage");
        assert!(running_in(None, &[img.clone()], &[], &[img.clone()]));
        // Debian lists /bin/x; the running process is /usr/bin/x.
        assert!(running_in(Some("/.\n/bin\n/bin/gzip\n"), &[], &[PathBuf::from("/usr/bin/gzip")], &[]));
        assert!(running_in(None, &[PathBuf::from("/home/u/.local/zed.app")], &[PathBuf::from("/home/u/.local/zed.app/libexec/zed-editor")], &[]));
        assert!(!running_in(None, &[img], &[], &[]));
    }

    #[test]
    fn every_launcher_of_a_grouped_app_is_removed() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path();
        let apps = h.join(".local/share/applications");
        fs::create_dir_all(&apps).unwrap();
        fs::create_dir_all(h.join("Applications")).unwrap();
        let img = h.join("Applications/T3.AppImage");
        fs::write(&img, vec![0u8; 100]).unwrap();
        for (file, name) in [("t3code.desktop", "T3 Code"), ("t3code-new.desktop", "T3 Code New Window")] {
            fs::write(apps.join(file), format!("[Desktop Entry]\nType=Application\nName={name}\nExec=\"{}\" %U\n", img.display())).unwrap();
        }
        let seen = std::sync::Mutex::new(std::collections::HashSet::new());
        let items = scan_dirs(h, &[apps.clone()], &[], &seen);
        assert_eq!(items.len(), 1);
        let Action::TrashPaths(files) = &items[0].children[0].action else { panic!("not a trash action") };
        assert_eq!(files[0], img, "the AppImage stays first (running check uses it)");
        assert!(files.contains(&apps.join("t3code.desktop")) && files.contains(&apps.join("t3code-new.desktop")));
    }

    #[test]
    fn flatpak_data_folder_is_offered_as_settings_and_data() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path();
        let apps = h.join(".local/share/applications");
        fs::create_dir_all(&apps).unwrap();
        fs::write(apps.join("org.gimp.GIMP.desktop"), "[Desktop Entry]\nType=Application\nName=GIMP\nExec=/usr/bin/flatpak run --branch=stable org.gimp.GIMP %U\n").unwrap();
        let data = h.join(".var/app/org.gimp.GIMP");
        fs::create_dir_all(data.join("config")).unwrap();
        fs::write(data.join("config/f"), "x").unwrap();
        fs::create_dir_all(h.join(".var/app/org.other.App")).unwrap();
        let seen = std::sync::Mutex::new(std::collections::HashSet::new());
        let items = scan_dirs(h, &[apps], &[], &seen);
        let gimp = items.iter().find(|i| i.name == "GIMP").unwrap();
        let part = gimp.children.iter().find(|c| c.group == "app_data").expect("data part");
        assert_eq!(part.action, Action::RemoveDir(data));
        assert_eq!(part.risk, Risk::Review);
        assert!(!gimp.children.iter().any(|c| c.path.as_deref().unwrap_or("").contains("org.other.App")));

        // `--branch stable` (space, not `=`) makes "stable" look like the id: never offered.
        let t2 = tempfile::tempdir().unwrap();
        let h2 = t2.path();
        let apps2 = h2.join(".local/share/applications");
        fs::create_dir_all(&apps2).unwrap();
        fs::write(apps2.join("x.desktop"), "[Desktop Entry]\nType=Application\nName=Odd\nExec=flatpak run --branch stable org.odd.App\n").unwrap();
        fs::create_dir_all(h2.join(".var/app/stable/data")).unwrap();
        let items = scan_dirs(h2, &[apps2], &[], &seen);
        assert!(items.iter().flat_map(|i| &i.children).all(|c| !c.path.as_deref().unwrap_or("").contains(".var/app")));
    }
}
