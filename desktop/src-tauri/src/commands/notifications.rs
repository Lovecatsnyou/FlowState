use std::path::Path;

use tauri::{Manager, Runtime, WebviewWindow, async_runtime::spawn_blocking};

use crate::{
    commands::database_status::DatabaseState,
    notifications::{
        Error,
        settings::{self, Settings},
    },
};

async fn run<R: Runtime, T: Send + 'static>(
    window: WebviewWindow<R>,
    callback: impl FnOnce(&Path, &WebviewWindow<R>) -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    if window.label() != "main" {
        return Err(Error::Unavailable);
    }
    let path = window
        .try_state::<DatabaseState>()
        .ok_or(Error::Storage)?
        .ready_data_dir()
        .await
        .ok_or(Error::Storage)?;
    spawn_blocking(move || callback(&path, &window))
        .await
        .map_err(|_| Error::Storage)?
}

#[tauri::command]
pub(crate) async fn get_notification_settings<R: Runtime>(
    window: WebviewWindow<R>,
    profile_revision: i64,
) -> Result<Settings, Error> {
    run(window, move |path, _| {
        settings::load(path, profile_revision)
    })
    .await
}

#[tauri::command]
pub(crate) async fn save_notification_settings<R: Runtime>(
    window: WebviewWindow<R>,
    profile_revision: i64,
    input: Settings,
) -> Result<Settings, Error> {
    run(window, move |path, _| {
        settings::save(path, profile_revision, input)
    })
    .await
}
