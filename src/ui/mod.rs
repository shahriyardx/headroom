mod cleanup;
mod icons;
mod instruments;
mod orbit;
mod selection;
mod view;

use crate::update;
use async_channel::Sender;
use gpui::{Context, Entity, FocusHandle, Window, prelude::*};
use gpui_component::input::{InputEvent, InputState};
use headroom_lib::{
    clean, config, diskmap,
    model::{CleanResult, Disk, Item, Progress, ScanError, ScanResult, Step},
    scan, startup, util,
};
use selection::{Selection, in_scope, leaves};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::{Duration, SystemTime},
};

type Cx<'a> = Context<'a, Headroom>;

#[derive(Clone)]
enum Confirmation {
    Clean(Vec<String>),
    Trash(diskmap::Node),
}

#[derive(Default)]
struct Folder {
    map: diskmap::Map,
    path: PathBuf,
    nodes: Vec<diskmap::Node>,
}

enum Message {
    Progress(Progress),
    Scanned(ScanResult),
    Cleaning(String, Step),
    Cleaned(CleanResult, Vec<Item>, Disk),
    Docker(Result<Vec<Item>, String>),
    Startup(Vec<startup::Entry>),
    Folder(Folder),
    Trashed(Folder, ScanResult),
    Updated,
    Failed(String),
}

pub struct Headroom {
    focus: FocusHandle,
    search: Entity<InputState>,
    page: &'static str,
    filter: &'static str,
    limit: usize,
    expanded: Option<usize>,
    selected: Selection,
    items: Vec<Item>,
    disk: Disk,
    errors: Vec<ScanError>,
    finished: HashSet<String>,
    results_ready: bool,
    files: u64,
    path: String,
    cleanup: Option<cleanup::Cleanup>,
    measuring_path: Option<PathBuf>,
    activity: Option<&'static str>,
    notice: String,
    confirm: Option<Confirmation>,
    // Item ids confirmed while a cleanup runs. They start when it finishes.
    queue: Vec<String>,
    startup: Vec<startup::Entry>,
    folder: Option<Folder>,
    needs_access: bool,
    release: Option<update::Release>,
}

fn full_access() -> bool {
    #[cfg(target_os = "macos")]
    return !matches!(std::fs::read_dir(util::home().join("Library/Safari")),Err(e) if e.kind()==std::io::ErrorKind::PermissionDenied);
    #[cfg(not(target_os = "macos"))]
    true
}

impl Headroom {
    pub fn new(window: &mut Window, cx: &mut Cx) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Filter by name or path"));
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.limit = 80;
                cx.notify();
            }
        })
        .detach();
        let mut this = Self {
            focus,
            search,
            page: "overview",
            filter: "All",
            limit: 80,
            expanded: None,
            selected: Selection::default(),
            items: vec![],
            disk: Disk::default(),
            errors: vec![],
            finished: HashSet::new(),
            results_ready: false,
            files: 0,
            path: String::new(),
            cleanup: None,
            measuring_path: None,
            activity: None,
            notice: String::new(),
            confirm: None,
            queue: vec![],
            startup: vec![],
            folder: None,
            needs_access: !full_access(),
            release: None,
        };
        if !this.needs_access {
            this.scan(cx);
        } else {
            cx.spawn(async |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(1500))
                        .await;
                    if !this
                        .update(cx, |s, cx| {
                            if s.needs_access && full_access() {
                                s.scan(cx);
                            }
                            s.needs_access
                        })
                        .unwrap_or(false)
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        if !cfg!(debug_assertions) {
            cx.spawn(async |this, cx| {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                loop {
                    let result = cx
                        .background_executor()
                        .spawn(async { update::check() })
                        .await;
                    if this
                        .update(cx, |s, cx| {
                            if let Ok(release) = result {
                                s.release = release;
                                cx.notify();
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                    cx.background_executor()
                        .timer(Duration::from_secs(6 * 3600))
                        .await;
                }
            })
            .detach();
        }
        this
    }

    // A single worker owns each operation. GPUI alone mutates view state.
    fn work(
        &mut self,
        label: &'static str,
        cx: &mut Cx,
        run: impl FnOnce(&Sender<Message>) -> Result<Message, String> + Send + 'static,
    ) {
        if self.activity.is_some() || self.confirm.is_some() {
            return;
        }
        self.activity = Some(label);
        self.notice.clear();
        let (tx, rx) = async_channel::unbounded();
        std::thread::spawn(move || {
            let msg = run(&tx).unwrap_or_else(Message::Failed);
            let _ = tx.send_blocking(msg);
        });
        cx.spawn(async move |this, cx| {
            while let Ok(msg) = rx.recv().await {
                let cleaning = matches!(&msg, Message::Cleaning(..));
                if !this
                    .update(cx, |s, cx| {
                        let mut finished = s.receive(msg, cx);
                        if cleaning {
                            // Apply queued item events together, including the final result.
                            while let Ok(next) = rx.try_recv() {
                                finished |= s.receive(next, cx);
                            }
                        }
                        cx.notify();
                        // The final message may already have started the next queued job.
                        !finished && s.activity.is_some()
                    })
                    .unwrap_or(false)
                {
                    return;
                }
                if cleaning {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                }
            }
            let _ = this.update(cx, |s, cx| {
                if s.activity.is_some() {
                    s.activity = None;
                    s.cleanup = None;
                    s.measuring_path = None;
                    s.queue.clear();
                    s.notice = "Operation interrupted. Rescan before continuing.".into();
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Applies one worker message. Returns true for the final message of an operation.
    fn receive(&mut self, msg: Message, cx: &mut Cx) -> bool {
        let mut next = false;
        match msg {
            Message::Progress(p) => {
                match p {
                    Progress::Tick { files, path } => {
                        self.files = files;
                        self.path = path;
                    }
                    Progress::Area { area, .. } => {
                        self.finished.insert(area);
                    }
                }
                return false;
            }
            Message::Scanned(r) => {
                self.results_ready = true;
                self.selected.defaults(&r.items);
                self.items = r.items;
                self.disk = r.disk;
                self.errors = r.errors;
                self.files = util::FILES.load(Ordering::Relaxed);
                self.expanded = None;
            }
            Message::Cleaning(id, step) => {
                if let Some(job) = self.cleanup.as_mut() {
                    job.record(&self.items, id, step);
                }
                return false;
            }
            Message::Cleaned(r, items, disk) => {
                self.items = items;
                self.disk = disk;
                self.folder = None;
                self.selected.retain(&self.items);
                self.expanded = None;
                self.notice = format!(
                    "Estimated space freed {}  ·  {} completed",
                    view::bytes(r.freed),
                    r.done.len()
                );
                for f in r.failed {
                    self.notice
                        .push_str(&format!("\n{} — {}", f.name, f.message));
                }
                next = true;
            }
            Message::Docker(r) => {
                self.errors.retain(|e| e.area != "docker");
                self.items.retain(|i| {
                    if i.area != "docker" {
                        return true;
                    }
                    self.selected.clear(leaves(i));
                    false
                });
                self.expanded = None;
                match r {
                    Ok(items) => {
                        self.selected.defaults(&items);
                        self.items.extend(items);
                    }
                    Err(message) => self.errors.push(ScanError {
                        area: "docker".into(),
                        message,
                    }),
                }
            }
            Message::Startup(entries) => {
                self.expanded = None;
                self.startup = entries;
            }
            Message::Folder(folder) => self.folder = Some(folder),
            Message::Trashed(folder, r) => {
                self.folder = Some(folder);
                self.disk = r.disk;
                self.items = r.items;
                self.errors = r.errors;
                self.selected = Selection::default();
                self.notice = "Moved to the trash. Scan results refreshed.".into();
            }
            Message::Updated => cx.quit(),
            Message::Failed(e) => self.notice = e,
        }
        self.cleanup = None;
        self.measuring_path = None;
        self.activity = None;
        // An open dialog blocks new work. Accepting it starts the queue instead.
        if next && self.confirm.is_none() && !self.queue.is_empty() {
            let ids = std::mem::take(&mut self.queue);
            self.start_clean(ids, cx);
        }
        true
    }

    fn start_clean(&mut self, mut ids: Vec<String>, cx: &mut Cx) {
        // A queued item can be gone after the cleanup before it.
        let live = self
            .items
            .iter()
            .flat_map(leaves)
            .map(|l| l.id.clone())
            .collect::<HashSet<_>>();
        ids.retain(|id| live.contains(id));
        if ids.is_empty() {
            return;
        }
        self.cleanup = Some(cleanup::Cleanup::new(&self.items, &ids));
        self.refresh_while_busy("Cleaning", Duration::from_secs(1), cx);
        let items = self.items.clone();
        self.work("Cleaning", cx, move |tx| {
            cleanup::background_priority();
            let home = util::home();
            let result = clean::clean(&items, &ids, &home, &|id, step| {
                let _ = tx.send_blocking(Message::Cleaning(id.into(), step));
            });
            let (items, disk) = scan::after_clean(items, &result.done, &home);
            Ok(Message::Cleaned(result, items, disk))
        });
    }

    fn scan(&mut self, cx: &mut Cx) {
        if self.activity.is_some() || self.confirm.is_some() {
            return;
        }
        self.needs_access = false;
        self.items.clear();
        self.selected = Selection::default();
        self.finished.clear();
        self.results_ready = false;
        self.errors.clear();
        self.expanded = None;
        self.files = 0;
        self.path.clear();
        self.folder = None;
        self.work("Scanning", cx, |tx| {
            let home = util::home();
            let cfg = config::load(&config::path(&home));
            Ok(Message::Scanned(scan::scan_all(&home, &cfg, &|p| {
                let _ = tx.send_blocking(Message::Progress(p));
            })))
        });
    }

    fn navigate(&mut self, page: &'static str, window: &mut Window, cx: &mut Cx) {
        if self.confirm.is_some() || self.needs_access {
            return;
        }
        // Item pages stay open during a cleanup so more items can be queued.
        let cleaning = self.activity == Some("Cleaning") && !matches!(page, "startup" | "diskmap");
        if self.activity.is_some() && !cleaning || self.results_ready {
            return;
        }
        self.page = page;
        self.filter = "All";
        self.expanded = None;
        self.limit = 80;
        self.focus.focus(window, cx);
        self.search
            .update(cx, |input, cx| input.set_value("", window, cx));
        match page {
            "startup" => self.load_startup(None, cx),
            "diskmap" if self.folder.is_none() => self.open_folder(util::home(), None, cx),
            _ => {}
        }
    }

    fn load_startup(&mut self, change: Option<(String, bool)>, cx: &mut Cx) {
        self.work("Reading startup apps", cx, move |_| {
            let home = util::home();
            if let Some((id, on)) = change {
                startup::set(&home, &id, on)?;
            }
            startup::list(&home).map(Message::Startup)
        });
    }

    fn refresh_while_busy(&self, job: &'static str, interval: Duration, cx: &mut Cx) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(interval).await;
                if !this
                    .update(cx, |s, cx| {
                        if s.activity != Some(job) {
                            return false;
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn open_folder(&mut self, path: PathBuf, trash: Option<diskmap::Node>, cx: &mut Cx) {
        if self.activity.is_some() {
            return;
        }
        self.limit = 80;
        let current = self.folder.take();
        if current.is_none() {
            util::FILES.store(0, Ordering::Relaxed);
        }
        self.measuring_path = Some(path.clone());
        self.refresh_while_busy("Measuring disk", Duration::from_millis(220), cx);
        self.work(
            if trash.is_some() {
                "Moving to trash and rescanning"
            } else {
                "Measuring disk"
            },
            cx,
            move |_| {
                let home = util::home();
                let mut map = match current {
                    Some(folder) => folder.map,
                    None => {
                        // Leave CPU and storage bandwidth for interactive applications.
                        let cpus = std::thread::available_parallelism().map_or(1, usize::from);
                        let pool = rayon::ThreadPoolBuilder::new()
                            .num_threads((cpus / 2).clamp(1, 4))
                            .start_handler(|_| cleanup::background_priority())
                            .build()
                            .map_err(|e| e.to_string())?;
                        pool.install(|| diskmap::Map::build(&home))
                    }
                };
                if let Some(node) = &trash {
                    map.trash(node, &home)?;
                }
                let nodes = map.list(&path, SystemTime::now())?;
                let folder = Folder { map, path, nodes };
                if trash.is_some() {
                    let cfg = config::load(&config::path(&home));
                    let r = scan::scan_all(&home, &cfg, &|_| {});
                    Ok(Message::Trashed(folder, r))
                } else {
                    Ok(Message::Folder(folder))
                }
            },
        );
    }

    fn ignore(&mut self, idx: usize) {
        if self.activity.is_some() {
            return;
        }
        let item = &self.items[idx];
        let Some(path) = &item.path else { return };
        if let Err(e) = config::add_ignored(&config::path(&util::home()), Path::new(path)) {
            self.notice = e.to_string();
        } else {
            self.selected.clear(leaves(item));
            self.items.remove(idx);
            self.expanded = None;
        }
    }

    fn accept(&mut self, cx: &mut Cx) {
        let cleaning = self.activity == Some("Cleaning");
        if self.activity.is_some() && !cleaning {
            return;
        }
        match self.confirm.take() {
            Some(Confirmation::Clean(ids)) if cleaning => {
                for id in ids {
                    if !self.queue.contains(&id) {
                        self.queue.push(id);
                    }
                }
            }
            Some(Confirmation::Clean(ids)) => {
                let mut all = std::mem::take(&mut self.queue);
                all.extend(ids.into_iter().filter(|id| !all.contains(id)).collect::<Vec<_>>());
                self.start_clean(all, cx);
            }
            Some(Confirmation::Trash(_)) if cleaning => {}
            Some(Confirmation::Trash(node)) => {
                let path = self.folder.as_ref().unwrap().path.clone();
                self.items.clear();
                self.selected = Selection::default();
                self.open_folder(path, Some(node), cx);
            }
            None => {}
        }
    }
}
