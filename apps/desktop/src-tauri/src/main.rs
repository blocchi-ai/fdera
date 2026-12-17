#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use fdera_core::{discovery, queue};
use std::path::Path;

#[tauri::command]
async fn snapshot(repo: Option<String>) -> Result<discovery::Snapshot,String> {
    tauri::async_runtime::spawn_blocking(move || discovery::snapshot(repo.as_deref().map(Path::new))).await.map_err(|e|e.to_string())
}
#[tauri::command]
async fn stop_process(pid: u32, started: u64, force: bool) -> Result<(),String> {
    tauri::async_runtime::spawn_blocking(move || discovery::stop_process(pid,started,force)).await.map_err(|e|e.to_string())?.map_err(|e|e.to_string())
}
#[tauri::command]
async fn stop_container(id: String) -> Result<(),String> {
    tauri::async_runtime::spawn_blocking(move || discovery::stop_container(&id)).await.map_err(|e|e.to_string())?.map_err(|e|e.to_string())
}
#[tauri::command]
async fn requests() -> Result<Vec<queue::Request>,String> {
    tauri::async_runtime::spawn_blocking(queue::list).await.map_err(|e|e.to_string())?.map_err(|e|e.to_string())
}
#[tauri::command]
async fn decide_request(id:i64, approve:bool) -> Result<(),String> {
    tauri::async_runtime::spawn_blocking(move || queue::decide(id,approve)).await.map_err(|e|e.to_string())?.map_err(|e|e.to_string())
}
#[tauri::command]
async fn projects(paths: Vec<String>) -> Result<fdera_core::projects::Inventory, String> {
    tauri::async_runtime::spawn_blocking(move || fdera_core::projects::inventory(&paths))
        .await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn workboard(paths: Vec<String>)->Result<fdera_core::workboard::Board,String>{
    tauri::async_runtime::spawn_blocking(move||fdera_core::workboard::scan(&fdera_core::projects::inventory(&paths))).await.map_err(|e|e.to_string())
}
#[tauri::command]
async fn recent_sessions()->Result<(Vec<fdera_core::recent::Row>,Vec<String>),String>{
    tauri::async_runtime::spawn_blocking(fdera_core::recent::scan).await.map_err(|e|e.to_string())
}
fn main() {
    tauri::Builder::default().invoke_handler(tauri::generate_handler![workboard,recent_sessions,projects,snapshot,stop_process,stop_container,requests,decide_request])
        .run(tauri::generate_context!()).expect("Fdera failed to launch");
}
