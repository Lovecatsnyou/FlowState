use std::path::PathBuf;

use serde::Serialize;
use tauri::{
    AppHandle, Manager, Runtime,
    async_runtime::{JoinHandle, Mutex, spawn_blocking},
};

use crate::database::{self, DatabaseError};

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DatabaseStatus {
    storage: &'static str,
    #[serde(flatten)]
    readiness: Readiness,
}

#[derive(Clone, Copy, Serialize)]
#[serde(
    tag = "state",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum Readiness {
    Ready {
        schema_version: u32,
    },
    Error {
        schema_version: Option<i64>,
        error: ErrorCode,
    },
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum ErrorCode {
    StorageUnavailable,
    UnknownDatabase,
    IncompatibleSchema,
    MigrationFailed,
}

impl DatabaseStatus {
    fn initialize(data_dir: tauri::Result<PathBuf>) -> Self {
        let readiness = match data_dir {
            Ok(path) => match database::initialize(&path) {
                Ok(schema_version) => Readiness::Ready { schema_version },
                Err(error) => {
                    eprintln!("SQLite initialization failed: {error}");
                    let (schema_version, error) = match error {
                        DatabaseError::UnsupportedVersion { found, .. } => {
                            (Some(found), ErrorCode::IncompatibleSchema)
                        }
                        DatabaseError::UnknownFile => (None, ErrorCode::UnknownDatabase),
                        DatabaseError::Migration(_) => (None, ErrorCode::MigrationFailed),
                        _ => (None, ErrorCode::StorageUnavailable),
                    };
                    Readiness::Error {
                        schema_version,
                        error,
                    }
                }
            },
            Err(error) => {
                eprintln!("SQLite data directory is unavailable: {error}");
                return Self::unavailable();
            }
        };
        Self {
            storage: "sqlite",
            readiness,
        }
    }

    fn unavailable() -> Self {
        Self {
            storage: "sqlite",
            readiness: Readiness::Error {
                schema_version: None,
                error: ErrorCode::StorageUnavailable,
            },
        }
    }
}

enum Initialization {
    Opening(JoinHandle<DatabaseStatus>),
    Complete(DatabaseStatus),
}

pub(crate) struct DatabaseState(Mutex<Initialization>);

impl DatabaseState {
    pub(crate) fn start(data_dir: tauri::Result<PathBuf>) -> Self {
        let task = spawn_blocking(move || DatabaseStatus::initialize(data_dir));
        Self(Mutex::new(Initialization::Opening(task)))
    }

    async fn status(&self) -> DatabaseStatus {
        let mut initialization = self.0.lock().await;
        match &mut *initialization {
            Initialization::Complete(status) => *status,
            Initialization::Opening(task) => {
                let status = task.await.unwrap_or_else(|error| {
                    eprintln!("SQLite initialization worker failed: {error}");
                    DatabaseStatus::unavailable()
                });
                *initialization = Initialization::Complete(status);
                status
            }
        }
    }
}

#[tauri::command]
pub(crate) async fn get_database_status<R: Runtime>(app: AppHandle<R>) -> DatabaseStatus {
    match app.try_state::<DatabaseState>() {
        Some(database) => database.status().await,
        None => DatabaseStatus::unavailable(),
    }
}
