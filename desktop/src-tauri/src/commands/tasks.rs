use std::path::Path;

use rusqlite::TransactionBehavior;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime, async_runtime::spawn_blocking};
use uuid::Uuid;

use crate::{
    commands::database_status::DatabaseState,
    domain::task::{CreateTaskInput, Task, UpdateTaskInput, ValidationError, parse_task_id},
    repositories::tasks::{RepositoryError, TaskRepository, with_active_repository},
};

#[derive(Debug, Serialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub(crate) enum TaskError {
    ValidationError { field: &'static str },
    TaskNotFound,
    DatabaseUnavailable,
    ProfileUnavailable,
    ProfileChanged,
    StorageError,
}

impl From<ValidationError> for TaskError {
    fn from(error: ValidationError) -> Self {
        Self::ValidationError { field: error.0 }
    }
}

impl From<RepositoryError> for TaskError {
    fn from(error: RepositoryError) -> Self {
        match error {
            RepositoryError::Validation(error) => error.into(),
            RepositoryError::TaskNotFound => Self::TaskNotFound,
            RepositoryError::ProfileUnavailable
            | RepositoryError::ProfileConflict
            | RepositoryError::AuthOriginMismatch => Self::ProfileUnavailable,
            RepositoryError::ProfileChanged => Self::ProfileChanged,
            RepositoryError::DatabaseUnavailable(error) => {
                eprintln!("Local database unavailable: {error}");
                Self::DatabaseUnavailable
            }
            RepositoryError::Storage(error) => {
                eprintln!(
                    "Local storage operation failed: {:?}",
                    error.sqlite_error_code()
                );
                Self::StorageError
            }
        }
    }
}

// Decode at the boundary so invalid JSON fields use the same safe error contract as validation.
pub(crate) fn decode_input<T: DeserializeOwned>(input: Option<Value>) -> Result<T, TaskError> {
    let invalid = || TaskError::ValidationError { field: "input" };
    serde_json::from_value(input.ok_or_else(invalid)?).map_err(|_| invalid())
}

fn decode_id(id: Option<Value>) -> Result<Uuid, TaskError> {
    let value = id
        .as_ref()
        .and_then(Value::as_str)
        .ok_or(TaskError::ValidationError { field: "id" })?;
    Ok(parse_task_id(value)?)
}

async fn run_task_operation<R, T>(
    app: AppHandle<R>,
    behavior: TransactionBehavior,
    profile_revision: Option<i64>,
    operation: impl FnOnce(&TaskRepository<'_>) -> Result<T, RepositoryError> + Send + 'static,
) -> Result<T, TaskError>
where
    R: Runtime,
    T: Send + 'static,
{
    run_storage_operation(app, move |data_dir| {
        with_active_repository(
            data_dir,
            behavior,
            profile_revision.unwrap_or_default(),
            operation,
        )
    })
    .await
}

pub(crate) async fn run_storage_operation<R, T>(
    app: AppHandle<R>,
    operation: impl FnOnce(&Path) -> Result<T, RepositoryError> + Send + 'static,
) -> Result<T, TaskError>
where
    R: Runtime,
    T: Send + 'static,
{
    let database = app
        .try_state::<DatabaseState>()
        .ok_or(TaskError::DatabaseUnavailable)?;
    let data_dir = database
        .ready_data_dir()
        .await
        .ok_or(TaskError::DatabaseUnavailable)?;
    spawn_blocking(move || operation(&data_dir))
        .await
        .map_err(|error| {
            eprintln!("Local storage worker failed: {error}");
            TaskError::StorageError
        })?
        .map_err(Into::into)
}

#[tauri::command]
pub(crate) async fn create_task<R: Runtime>(
    app: AppHandle<R>,
    input: Option<Value>,
    profile_revision: Option<i64>,
) -> Result<Task, TaskError> {
    let input: CreateTaskInput = decode_input(input)?;
    run_task_operation(
        app,
        TransactionBehavior::Immediate,
        profile_revision,
        |repository| repository.create(input),
    )
    .await
}

#[tauri::command]
pub(crate) async fn list_tasks<R: Runtime>(
    app: AppHandle<R>,
    profile_revision: Option<i64>,
) -> Result<Vec<Task>, TaskError> {
    run_task_operation(
        app,
        TransactionBehavior::Deferred,
        profile_revision,
        |repository| repository.list(),
    )
    .await
}

#[tauri::command]
pub(crate) async fn get_task<R: Runtime>(
    app: AppHandle<R>,
    id: Option<Value>,
    profile_revision: Option<i64>,
) -> Result<Task, TaskError> {
    let id = decode_id(id)?;
    run_task_operation(
        app,
        TransactionBehavior::Deferred,
        profile_revision,
        move |repository| repository.get(id),
    )
    .await
}

#[tauri::command]
pub(crate) async fn update_task<R: Runtime>(
    app: AppHandle<R>,
    id: Option<Value>,
    input: Option<Value>,
    profile_revision: Option<i64>,
) -> Result<Task, TaskError> {
    let id = decode_id(id)?;
    let input: UpdateTaskInput = decode_input(input)?;
    run_task_operation(
        app,
        TransactionBehavior::Immediate,
        profile_revision,
        move |repository| repository.update(id, input),
    )
    .await
}

#[tauri::command]
pub(crate) async fn delete_task<R: Runtime>(
    app: AppHandle<R>,
    id: Option<Value>,
    profile_revision: Option<i64>,
) -> Result<String, TaskError> {
    let id = decode_id(id)?;
    run_task_operation(
        app,
        TransactionBehavior::Immediate,
        profile_revision,
        move |repository| repository.delete(id),
    )
    .await
}
