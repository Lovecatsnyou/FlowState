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
    run(window, move |path, window| {
        let saved = settings::save(path, profile_revision, input)?;
        if let Some(worker) = window.try_state::<Worker>() {
            worker.wake();
        }
        Ok(saved)
    })
    .await
}

use crate::notifications::delivery::{Delivery, Status};

#[tauri::command]
pub(crate) async fn get_notification_status<R: Runtime>(
    window: WebviewWindow<R>,
    profile_revision: i64,
) -> Result<Status, Error> {
    run(window, move |path, window| {
        settings::load(path, profile_revision)?;
        let delivery = window.try_state::<Delivery>().ok_or(Error::Unavailable)?;
        Ok(delivery.status(window.app_handle()))
    })
    .await
}

#[tauri::command]
pub(crate) async fn send_test_notification<R: Runtime>(
    window: WebviewWindow<R>,
    profile_revision: i64,
) -> Result<(), Error> {
    run(window, move |path, window| {
        let delivery = window.try_state::<Delivery>().ok_or(Error::Unavailable)?;
        crate::repositories::profiles::with_active(
            path,
            rusqlite::TransactionBehavior::Deferred,
            profile_revision,
            |_, _| Ok(delivery.test(window.app_handle())),
        )?
    })
    .await
}

use crate::notifications::{
    model::{self, Inputs, Key, Model},
    worker::Worker,
};

#[tauri::command]
pub(crate) async fn get_notification_inputs<R: Runtime>(
    window: WebviewWindow<R>,
    profile_revision: i64,
    known: Option<Key>,
) -> Result<Option<Inputs>, Error> {
    run(window, move |path, _| {
        model::inputs(path, profile_revision, known)
    })
    .await
}

#[tauri::command]
pub(crate) async fn update_notification_model<R: Runtime>(
    window: WebviewWindow<R>,
    model: Model,
) -> Result<(), Error> {
    run(window, move |path, window| {
        window
            .try_state::<Worker>()
            .ok_or(Error::Unavailable)?
            .update(path, model)
    })
    .await
}
