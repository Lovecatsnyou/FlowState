use std::sync::{Mutex, TryLockError};

use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime, async_runtime::spawn_blocking};

use crate::{
    auth::{Auth, AuthError, AuthInput, AuthStatus},
    commands::database_status::DatabaseState,
};

#[derive(Default)]
pub(crate) struct AuthState(Mutex<Option<Auth>>);

async fn run<R: Runtime>(
    app: AppHandle<R>,
    operation: impl FnOnce(&mut Auth) -> Result<AuthStatus, AuthError> + Send + 'static,
) -> Result<AuthStatus, AuthError> {
    let path = app
        .try_state::<DatabaseState>()
        .ok_or(AuthError::LocalProfile)?
        .ready_data_dir()
        .await
        .ok_or(AuthError::LocalProfile)?;
    spawn_blocking(move || {
        let state = app
            .try_state::<AuthState>()
            .ok_or(AuthError::LocalProfile)?;
        let mut auth = state.0.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => AuthError::Busy,
            TryLockError::Poisoned(_) => AuthError::LocalProfile,
        })?;
        operation(auth.get_or_insert_with(|| Auth::new(path)))
    })
    .await
    .map_err(|_| AuthError::LocalProfile)?
}

fn decode(input: Option<Value>) -> Result<AuthInput, AuthError> {
    serde_json::from_value(input.ok_or(AuthError::InvalidInput)?)
        .map_err(|_| AuthError::InvalidInput)
}

#[tauri::command]
pub(crate) async fn get_auth_status<R: Runtime>(
    app: AppHandle<R>,
) -> Result<AuthStatus, AuthError> {
    run(app, |auth| auth.status()).await
}

#[tauri::command]
pub(crate) async fn sign_in<R: Runtime>(
    app: AppHandle<R>,
    input: Option<Value>,
) -> Result<AuthStatus, AuthError> {
    let input = decode(input)?;
    run(app, |auth| auth.authenticate(input, false)).await
}

#[tauri::command]
pub(crate) async fn sign_up<R: Runtime>(
    app: AppHandle<R>,
    input: Option<Value>,
) -> Result<AuthStatus, AuthError> {
    let input = decode(input)?;
    run(app, |auth| auth.authenticate(input, true)).await
}

#[tauri::command]
pub(crate) async fn refresh_auth_session<R: Runtime>(
    app: AppHandle<R>,
) -> Result<AuthStatus, AuthError> {
    run(app, Auth::refresh).await
}

#[tauri::command]
pub(crate) async fn link_guest_profile<R: Runtime>(
    app: AppHandle<R>,
) -> Result<AuthStatus, AuthError> {
    run(app, |auth| auth.choose_profile(true)).await
}

#[tauri::command]
pub(crate) async fn use_account_profile<R: Runtime>(
    app: AppHandle<R>,
) -> Result<AuthStatus, AuthError> {
    run(app, |auth| auth.choose_profile(false)).await
}

#[tauri::command]
pub(crate) async fn sign_out<R: Runtime>(app: AppHandle<R>) -> Result<AuthStatus, AuthError> {
    run(app, Auth::sign_out).await
}
