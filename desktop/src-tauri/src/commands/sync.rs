use std::path::Path;

use tauri::{Manager, Runtime, WebviewWindow, async_runtime::spawn_blocking};
use uuid::Uuid;

use crate::{
    commands::{auth::AuthState, database_status::DatabaseState},
    sync::{Conflict, Decision, Status, SyncError, Worker},
};

pub(crate) fn start<R: Runtime>(app: tauri::AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        let Some(path) = app.state::<DatabaseState>().ready_data_dir().await else {
            return;
        };
        let result = std::thread::Builder::new()
            .name("flowstate-sync".into())
            .spawn(move || {
                let auth = app.state::<AuthState>();
                app.state::<Worker>().run(&path, |profile, force| {
                    auth.authorize_sync(&path, profile, force)
                });
            });
        if result.is_err() {
            eprintln!("Failed to start synchronization worker");
        }
    });
}

async fn run<R: Runtime, T: Send + 'static>(
    window: WebviewWindow<R>,
    callback: impl FnOnce(&Worker, &Path) -> Result<T, SyncError> + Send + 'static,
) -> Result<T, SyncError> {
    if window.label() != "main" {
        return Err(SyncError::Configuration);
    }
    let path = window
        .try_state::<DatabaseState>()
        .ok_or(SyncError::LocalStorage)?
        .ready_data_dir()
        .await
        .ok_or(SyncError::LocalStorage)?;
    spawn_blocking(move || {
        let worker = window
            .try_state::<Worker>()
            .ok_or(SyncError::LocalStorage)?;
        callback(&worker, &path)
    })
    .await
    .map_err(|_| SyncError::LocalStorage)?
}

#[tauri::command]
pub(crate) async fn get_sync_status<R: Runtime>(
    window: WebviewWindow<R>,
    profile_revision: i64,
) -> Result<Status, SyncError> {
    run(window, move |worker, path| {
        worker.status(path, profile_revision)
    })
    .await
}

#[tauri::command]
pub(crate) async fn enable_sync<R: Runtime>(
    window: WebviewWindow<R>,
    profile_revision: i64,
) -> Result<Status, SyncError> {
    run(window, move |worker, path| {
        worker.set_enabled(path, profile_revision, true)
    })
    .await
}

#[tauri::command]
pub(crate) async fn disable_sync<R: Runtime>(
    window: WebviewWindow<R>,
    profile_revision: i64,
) -> Result<Status, SyncError> {
    run(window, move |worker, path| {
        worker.set_enabled(path, profile_revision, false)
    })
    .await
}

#[tauri::command]
pub(crate) async fn synchronize_now<R: Runtime>(
    window: WebviewWindow<R>,
    profile_revision: i64,
) -> Result<Status, SyncError> {
    run(window, move |worker, path| {
        worker.request(path, profile_revision)
    })
    .await
}

#[tauri::command]
pub(crate) async fn list_sync_conflicts<R: Runtime>(
    window: WebviewWindow<R>,
    profile_revision: i64,
) -> Result<Vec<Conflict>, SyncError> {
    run(window, move |worker, path| {
        worker.conflicts(path, profile_revision)
    })
    .await
}

#[tauri::command]
pub(crate) async fn resolve_sync_conflict<R: Runtime>(
    window: WebviewWindow<R>,
    profile_revision: i64,
    conflict_id: String,
    decision: Decision,
) -> Result<Status, SyncError> {
    let id = Uuid::try_parse(&conflict_id).map_err(|_| SyncError::InvalidDecision)?;
    run(window, move |worker, path| {
        worker.resolve(path, profile_revision, id, decision)
    })
    .await
}
