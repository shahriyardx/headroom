pub mod clean;
pub mod apps;
pub mod config;
pub mod diskmap;
pub mod model;
pub mod rules;
pub mod scan;
pub mod startup;
pub mod util;
#[cfg(windows)]
pub mod win;

use model::{CleanResult, Item, ScanResult};
use std::path::Path;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, State};

/// The last scan. `clean` looks up actions here, so the frontend only sends ids.
#[derive(Default)]
struct AppState {
    items: Mutex<Vec<Item>>,
    /// The disk map, measured when the Disk map page opens.
    map: Mutex<Option<diskmap::Map>>,
}

#[tauri::command]
async fn scan(app: AppHandle, state: State<'_, AppState>) -> Result<ScanResult, String> {
    let home = util::home();
    let cfg = config::load(&config::path(&home));
    let result = tauri::async_runtime::spawn_blocking(move || {
        scan::scan_all(&home, &cfg, &|p| {
            let _ = app.emit("scan-progress", p);
        })
    })
    .await
    .map_err(|e| e.to_string())?;
    *state.items.lock().unwrap() = result.items.clone();
    Ok(result)
}

/// Rescan Docker alone and swap its items into the stored scan.
/// Whether the app can read protected folders without asking. Only macOS gates this
/// (Full Disk Access); the check itself never shows a prompt.
#[tauri::command]
fn full_disk_access() -> bool {
    #[cfg(target_os = "macos")]
    {
        // ~/Library/Safari always exists and is readable only with Full Disk Access.
        !matches!(std::fs::read_dir(util::home().join("Library/Safari")), Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied)
    }
    #[cfg(not(target_os = "macos"))]
    true
}

/// Opens the Full Disk Access page of System Settings.
#[tauri::command]
fn open_full_disk_access() {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles").spawn();
}

#[tauri::command]
async fn rescan_docker(state: State<'_, AppState>) -> Result<Vec<Item>, String> {
    let found = tauri::async_runtime::spawn_blocking(scan::rescan_docker).await.map_err(|e| e.to_string())??;
    let mut items = state.items.lock().unwrap();
    items.retain(|i| i.area != "docker");
    items.extend(found.clone());
    Ok(found)
}

#[tauri::command]
async fn clean(app: AppHandle, state: State<'_, AppState>, ids: Vec<String>) -> Result<CleanResult, String> {
    let items = state.items.lock().unwrap().clone();
    let home = util::home();
    tauri::async_runtime::spawn_blocking(move || {
        clean::clean(&items, &ids, &home, &|id, step| {
            let _ = app.emit("clean-progress", (id, step));
        })
    })
    .await
    .map_err(|e| e.to_string())
}

/// The home folder and the system, known before the first scan ends.
#[tauri::command]
fn home_and_os() -> (String, &'static str) {
    (util::home().display().to_string(), std::env::consts::OS)
}

/// Update the stored scan after a clean (see `scan::after_clean`): the items left, and the disk.
#[tauri::command]
async fn after_clean(state: State<'_, AppState>, done: Vec<String>) -> Result<(Vec<Item>, model::Disk), String> {
    let items = state.items.lock().unwrap().clone();
    let home = util::home();
    let (items, disk) = tauri::async_runtime::spawn_blocking(move || scan::after_clean(items, &done, &home)).await.map_err(|e| e.to_string())?;
    *state.items.lock().unwrap() = items.clone();
    Ok((items, disk))
}

/// Measure the home folder for the disk map. Sends `map-progress` (files seen).
#[tauri::command]
async fn map_build(app: AppHandle, state: State<'_, AppState>) -> Result<diskmap::Node, String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let home = util::home();
    util::FILES.store(0, Ordering::Relaxed);
    let stop = Arc::new(AtomicBool::new(false));
    let ticker = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let _ = app.emit("map-progress", util::FILES.load(Ordering::Relaxed));
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        })
    };
    let map = tauri::async_runtime::spawn_blocking(move || diskmap::Map::build(&home)).await.map_err(|e| e.to_string());
    stop.store(true, Ordering::Relaxed);
    let _ = ticker.join();
    let map = map?;
    let root = map.root().ok_or("Could not measure your home folder")?;
    *state.map.lock().unwrap() = Some(map);
    Ok(root)
}

#[tauri::command]
fn map_list(state: State<'_, AppState>, path: String) -> Result<Vec<diskmap::Node>, String> {
    let map = state.map.lock().unwrap();
    map.as_ref().ok_or("The disk map is not measured yet")?.list(Path::new(&path), std::time::SystemTime::now())
}

/// Move a file or folder from the disk map to the Trash (same checks as cleaning).
#[tauri::command]
fn map_trash(state: State<'_, AppState>, path: String) -> Result<(), String> {
    let home = util::home();
    let p = Path::new(&path);
    clean::guard(p, &home)?;
    let mut guard = state.map.lock().unwrap();
    let map = guard.as_mut().ok_or("The disk map is not measured yet")?;
    let parent = p.parent().ok_or("No parent folder")?;
    let node = map.list(parent, std::time::SystemTime::now())?.into_iter().find(|n| n.path == path).ok_or("It is gone already")?;
    trash::delete(p).map_err(|e| e.to_string())?;
    map.forget(p, node.size, node.files);
    Ok(())
}

#[tauri::command]
async fn startup_list() -> Result<Vec<startup::Entry>, String> {
    tauri::async_runtime::spawn_blocking(|| startup::list(&util::home())).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn startup_set(id: String, on: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || startup::set(&util::home(), &id, on)).await.map_err(|e| e.to_string())?
}

/// How this copy of Headroom updates: "app" (in-app updater) or "manual"
/// (a Linux build without a package: it shows a link to the download).
#[tauri::command]
fn update_mode() -> &'static str {
    if cfg!(target_os = "linux") && tauri::utils::platform::bundle_type().is_none() { "manual" } else { "app" }
}

#[tauri::command]
fn ignore_project(path: String) -> Result<(), String> {
    let home = util::home();
    config::add_ignored(&config::path(&home), Path::new(&path)).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![full_disk_access, open_full_disk_access, scan, rescan_docker, after_clean, home_and_os, clean, ignore_project, map_build, map_list, map_trash, startup_list, startup_set, update_mode])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
