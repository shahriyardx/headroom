pub mod clean;
pub mod apps;
pub mod config;
pub mod model;
pub mod rules;
pub mod scan;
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

#[tauri::command]
fn ignore_project(path: String) -> Result<(), String> {
    let home = util::home();
    config::add_ignored(&config::path(&home), Path::new(&path)).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![scan, rescan_docker, clean, ignore_project])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
