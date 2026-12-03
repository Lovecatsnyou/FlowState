use serde::Serialize;
use tauri::{AppHandle, Runtime};

#[derive(Serialize)]
pub(crate) struct AppInfo {
    name: String,
    version: String,
    os: &'static str,
    arch: &'static str,
}

#[tauri::command]
pub(crate) fn get_app_info<R: Runtime>(app: AppHandle<R>) -> AppInfo {
    let package = app.package_info();

    AppInfo {
        name: package.name.clone(),
        version: package.version.to_string(),
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
    }
}
