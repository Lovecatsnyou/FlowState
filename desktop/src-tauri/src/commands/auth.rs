use std::{
    path::Path,
    sync::{Mutex, TryLockError},
};

use serde::de::DeserializeOwned;
use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime, async_runtime::spawn_blocking};

use crate::{
    auth::{Auth, AuthError, AuthStatus, SyncAuthorization},
    commands::database_status::DatabaseState,
    sync::{Profile, SyncError},
};

#[derive(Default)]
pub(crate) struct AuthState(Mutex<Option<Auth>>);

impl AuthState {
    fn with_auth<T>(
        &self,
        path: &Path,
        operation: impl FnOnce(&mut Auth) -> T,
    ) -> Result<T, AuthError> {
        let mut auth = self.0.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => AuthError::Busy,
            TryLockError::Poisoned(_) => AuthError::LocalProfile,
        })?;
        Ok(operation(
            auth.get_or_insert_with(|| Auth::new(path.to_path_buf())),
        ))
    }

    pub(crate) fn authorize_sync(
        &self,
        path: &Path,
        profile: &Profile,
        force: bool,
    ) -> Result<SyncAuthorization, SyncError> {
        self.with_auth(path, |auth| auth.authorize_sync(profile, force))
            .map_err(|error| match error {
                AuthError::Busy => SyncError::Busy,
                _ => SyncError::LocalStorage,
            })?
    }
}

async fn run<R: Runtime, T: Send + 'static>(
    app: AppHandle<R>,
    operation: impl FnOnce(&mut Auth) -> Result<T, AuthError> + Send + 'static,
) -> Result<T, AuthError> {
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
        state.with_auth(&path, operation)?
    })
    .await
    .map_err(|_| AuthError::LocalProfile)?
}

fn decode<T: DeserializeOwned>(input: Option<Value>) -> Result<T, AuthError> {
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
pub(crate) async fn request_password_recovery<R: Runtime>(
    app: AppHandle<R>,
    input: Option<Value>,
) -> Result<(), AuthError> {
    let input = decode(input)?;
    run(app, |auth| auth.request_recovery(input)).await
}

#[tauri::command]
pub(crate) async fn reset_password_with_code<R: Runtime>(
    app: AppHandle<R>,
    input: Option<Value>,
) -> Result<(), AuthError> {
    let input = decode(input)?;
    run(app, |auth| auth.reset_password(input)).await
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
