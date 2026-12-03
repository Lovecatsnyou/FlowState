use std::{fs, path::Path};

use serde_json::{Value, json};
use tauri::{
    WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};

use tempfile::tempdir;

use super::{commands::database_status::DatabaseState, with_commands};
use crate::database;

fn request(command: &str, data_dir: Option<&Path>, remote_origin: bool) -> Result<Value, Value> {
    let mut builder = with_commands(mock_builder());
    if let Some(path) = data_dir {
        builder = builder.manage(DatabaseState::start(Ok(path.to_path_buf())));
    }
    let app = builder
        .build(tauri::generate_context!())
        .expect("FlowState test app should build");
    let main_window = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == "main")
        .expect("main window should be configured");
    let window = WebviewWindowBuilder::from_config(&app, main_window)
        .expect("main window configuration should be valid")
        .data_directory(std::env::temp_dir())
        .build()
        .expect("mock main window should build");
    let url = if remote_origin {
        "https://example.invalid".parse().unwrap()
    } else {
        window.url().expect("main window should have an app URL")
    };

    get_ipc_response(
        &window,
        InvokeRequest {
            cmd: command.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url,
            body: InvokeBody::default(),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        },
    )
    .map(|body| body.deserialize().expect("app information should be JSON"))
}

#[test]
fn app_info_returns_the_configured_identity_and_platform_over_ipc() {
    let version = serde_json::from_str::<Value>(include_str!("../../package.json"))
        .expect("desktop package.json should be valid JSON")["version"]
        .clone();

    assert_eq!(
        request("get_app_info", None, false),
        Ok(json!({
            "name": "FlowState",
            "version": version,
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
        }))
    );
}

#[test]
fn app_info_rejects_an_ipc_request_from_a_remote_origin() {
    assert!(request("get_app_info", None, true).is_err());
}

#[test]
fn database_status_returns_ready_after_real_initialization() {
    let directory = tempdir().unwrap();
    assert_eq!(
        request("get_database_status", Some(directory.path()), false),
        Ok(json!({
            "storage": "sqlite",
            "state": "ready",
            "schemaVersion": 1,
        }))
    );
    assert!(directory.path().join("storage/flowstate.sqlite3").is_file());
}

#[test]
fn database_status_reports_open_errors_without_paths() {
    let directory = tempdir().unwrap();
    fs::create_dir_all(directory.path().join("storage/flowstate.sqlite3")).unwrap();
    assert_eq!(
        request("get_database_status", Some(directory.path()), false),
        Ok(json!({
            "storage": "sqlite",
            "state": "error",
            "schemaVersion": null,
            "error": "storage_unavailable",
        }))
    );
}

#[test]
fn database_status_reports_an_incompatible_schema_version() {
    let directory = tempdir().unwrap();
    database::initialize(directory.path()).unwrap();
    let database =
        rusqlite::Connection::open(directory.path().join("storage/flowstate.sqlite3")).unwrap();
    database.pragma_update(None, "user_version", 2).unwrap();
    drop(database);
    assert_eq!(
        request("get_database_status", Some(directory.path()), false),
        Ok(json!({
            "storage": "sqlite",
            "state": "error",
            "schemaVersion": 2,
            "error": "incompatible_schema",
        }))
    );
}

#[test]
fn database_status_rejects_an_ipc_request_from_a_remote_origin() {
    assert!(request("get_database_status", None, true).is_err());
}
