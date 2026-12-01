use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Safe,
    Review,
    Careful,
}

/// One line in the "Why it is safe" card. `ok == false` is a failing check.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Reason {
    pub ok: bool,
    pub text: String,
}

impl Reason {
    pub fn ok(text: impl Into<String>) -> Self {
        Reason { ok: true, text: text.into() }
    }
    pub fn bad(text: impl Into<String>) -> Self {
        Reason { ok: false, text: text.into() }
    }
}

/// How to clean an item. Never sent to the frontend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Container (a project). Cleaning happens on its children.
    None,
    /// Delete this directory itself.
    RemoveDir(PathBuf),
    /// Delete everything inside these directories, keep the directories.
    EmptyDirs(Vec<PathBuf>),
    /// Delete entries inside these directories not changed for this many days.
    /// Entries in use are skipped quietly (temp folders always have some).
    EmptyOld(Vec<PathBuf>, u64),
    /// Run a program as the user. Arguments are passed directly, never through a shell.
    Run(String, Vec<String>),
    /// Fixed command run as root through pkexec. Only literals, never user input.
    Root(&'static str),
    /// Move one file to the freedesktop Trash.
    TrashFile(PathBuf),
    /// Delete these files (an AppImage, its launcher entry, its icon). Each is guarded.
    RemoveFiles(Vec<PathBuf>),
    /// Remove these system packages (pacman, dpkg or rpm). Joins the single root batch.
    Packages(Vec<String>),
    /// Move these files or folders (inside home) to the Trash, so they can be restored.
    TrashPaths(Vec<PathBuf>),
    /// macOS: move an `.app` bundle from an Applications folder to the Trash.
    TrashApp(PathBuf),
    /// Windows: empty the Recycle Bins of all drives.
    EmptyRecycleBin,
    /// Windows: run an app's own uninstaller (program, its command-line
    /// arguments as one string, needs the admin prompt) and wait for it.
    Uninstall(String, String, bool),
}

#[derive(Serialize, Clone, Debug)]
pub struct Item {
    pub id: String,
    pub area: &'static str,
    pub group: &'static str,
    pub name: String,
    pub path: Option<String>,
    pub size: u64,
    pub risk: Risk,
    pub selected: bool,
    pub reasons: Vec<Reason>,
    pub meta: Option<String>,
    pub children: Vec<Item>,
    /// Apps only: icon as a data URL.
    pub icon: Option<String>,
    /// Apps only: package, aur, flatpak, snap, appimage, web, steam, hand.
    pub kind: Option<&'static str>,
    /// Apps only: cannot be uninstalled (needed by another package, base system, Headroom).
    pub locked: bool,
    #[serde(skip)]
    pub action: Action,
}

impl Item {
    pub fn new(
        area: &'static str,
        group: &'static str,
        name: impl Into<String>,
        size: u64,
        risk: Risk,
        action: Action,
    ) -> Self {
        Item {
            id: String::new(),
            area,
            group,
            name: name.into(),
            path: None,
            size,
            risk,
            selected: risk == Risk::Safe,
            reasons: vec![],
            meta: None,
            children: vec![],
            icon: None,
            kind: None,
            locked: false,
            action,
        }
    }
    pub fn at(mut self, p: &Path) -> Self {
        self.path = Some(p.display().to_string());
        self
    }
    pub fn meta(mut self, m: impl Into<String>) -> Self {
        self.meta = Some(m.into());
        self
    }
    pub fn why(mut self, r: Vec<Reason>) -> Self {
        self.reasons = r;
        self
    }
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Disk {
    pub total: u64,
    pub used: u64,
    pub free: u64,
}

#[derive(Serialize, Clone, Debug)]
pub struct ScanError {
    pub area: String,
    pub message: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct ScanResult {
    pub home: String,
    /// "linux" or "macos": the UI words a few things per platform.
    pub os: &'static str,
    pub items: Vec<Item>,
    pub disk: Disk,
    pub errors: Vec<ScanError>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Failure {
    pub id: String,
    pub name: String,
    pub message: String,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct CleanResult {
    pub freed: u64,
    pub failed: Vec<Failure>,
    /// Ids whose action finished without an error.
    pub done: Vec<String>,
}

/// Live scan updates for the scanning screen.
#[derive(Serialize, Clone, Debug)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Progress {
    /// One area finished: its total size, how many items it found, how many
    /// bytes fall in each risk, and the items (so its page can open before
    /// the whole scan ends).
    Area { area: String, size: u64, count: u32, safe: u64, review: u64, careful: u64, items: Vec<Item> },
    /// Files checked so far and the folder being walked right now.
    Tick { files: u64, path: String },
}

/// Per-item cleaning progress.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Start,
    /// Done and its space is free.
    Ok,
    /// Done, but no space was freed (moved to the Trash, handed to Steam, already gone).
    Done,
    Fail,
}
