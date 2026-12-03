use std::{fs, path::Path};

use serde_json::{Value, json};
use tauri::{
    App, WebviewWindow, WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};

use tempfile::tempdir;

use super::{commands::database_status::DatabaseState, with_commands};
use crate::database;

fn test_window(data_dir: Option<&Path>) -> (App<MockRuntime>, WebviewWindow<MockRuntime>) {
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
    (app, window)
}

fn request(command: &str, data_dir: Option<&Path>, remote_origin: bool) -> Result<Value, Value> {
    let (_app, window) = test_window(data_dir);
    invoke(&window, command, json!({}), remote_origin)
}

fn invoke(
    window: &WebviewWindow<MockRuntime>,
    command: &str,
    body: Value,
    remote_origin: bool,
) -> Result<Value, Value> {
    let url = if remote_origin {
        "https://example.invalid".parse().unwrap()
    } else {
        window.url().expect("main window should have an app URL")
    };

    get_ipc_response(
        window,
        InvokeRequest {
            cmd: command.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url,
            body: InvokeBody::Json(body),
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

fn task_input() -> Value {
    json!({"title":" Задача ","subject":"Математика","deadline":"2028-02-29","estimatedMinutes":60})
}

#[test]
fn task_ipc_round_trip_covers_all_five_commands_and_restart() {
    let directory = tempdir().unwrap();
    let path = directory.path();
    let task = {
        let (_app, window) = test_window(Some(path));
        assert_eq!(
            invoke(&window, "list_tasks", json!({}), false),
            Ok(json!([]))
        );
        let created = invoke(&window, "create_task", json!({"input":task_input()}), false).unwrap();
        assert_eq!(created["title"], "Задача");
        assert_eq!(created["status"], "pending");
        assert_eq!(created["priority"], "Средний");
        assert!(created.get("profileId").is_none());
        assert_eq!(
            invoke(&window, "get_task", json!({"id":created["id"]}), false).unwrap(),
            created,
        );
        let updated = invoke(
            &window,
            "update_task",
            json!({"id":created["id"],"input":{"status":"completed"}}),
            false,
        )
        .unwrap();
        assert_eq!(updated["title"], created["title"]);
        assert_eq!(updated["createdAt"], created["createdAt"]);
        assert_eq!(updated["status"], "completed");
        updated
    };
    let (_app, restarted) = test_window(Some(path));
    assert_eq!(
        invoke(&restarted, "list_tasks", json!({}), false),
        Ok(json!([task]))
    );
    assert_eq!(
        invoke(&restarted, "delete_task", json!({"id":task["id"]}), false),
        Ok(task["id"].clone()),
    );
    assert_eq!(
        invoke(&restarted, "get_task", json!({"id":task["id"]}), false),
        Err(json!({"code":"task_not_found"})),
    );
}

#[test]
fn task_ipc_rejects_invalid_values_and_owner_injection() {
    let directory = tempdir().unwrap();
    let (_app, window) = test_window(Some(directory.path()));
    for (field, value, reported) in [
        ("title", json!("  "), "title"),
        ("subject", json!(""), "subject"),
        ("deadline", json!("2027-02-29"), "deadline"),
        ("estimatedMinutes", json!(0), "estimatedMinutes"),
        ("estimatedMinutes", json!(1.5), "input"),
        ("estimatedMinutes", json!(2147483648_i64), "input"),
        ("status", json!("new"), "input"),
        ("priority", json!("critical"), "input"),
        (
            "profileId",
            json!("46b2d42c-66dc-4e4b-ac5f-743481333732"),
            "input",
        ),
    ] {
        let mut input = task_input();
        input[field] = value;
        assert_eq!(
            invoke(&window, "create_task", json!({"input":input}), false),
            Err(json!({"code":"validation_error","field":reported})),
            "{field}",
        );
    }
    for args in [json!({"id":"invalid"}), json!({"id":5}), json!({})] {
        assert_eq!(
            invoke(&window, "get_task", args, false),
            Err(json!({"code":"validation_error","field":"id"})),
        );
    }
    let id = "46b2d42c-66dc-4e4b-ac5f-743481333732";
    for input in [json!({}), json!({"title":null}), json!({"profileId":id})] {
        assert_eq!(
            invoke(
                &window,
                "update_task",
                json!({"id":id,"input":input}),
                false
            ),
            Err(json!({"code":"validation_error","field":"input"})),
        );
    }
}

#[test]
fn task_ipc_denies_all_crud_commands_from_a_remote_origin() {
    let (_app, window) = test_window(None);
    for command in [
        "create_task",
        "list_tasks",
        "get_task",
        "update_task",
        "delete_task",
    ] {
        let error = invoke(&window, command, json!({}), true).unwrap_err();
        assert!(
            error
                .as_str()
                .is_some_and(|text| text.contains("not allowed")),
            "{command}: {error}"
        );
    }
}

#[test]
fn task_ipc_reports_database_and_profile_errors_without_details() {
    let (_app, unavailable) = test_window(None);
    assert_eq!(
        invoke(&unavailable, "list_tasks", json!({}), false),
        Err(json!({"code":"database_unavailable"})),
    );
    let directory = tempdir().unwrap();
    let path = directory.path();
    database::initialize(path).unwrap();
    {
        let connection = database::open_existing(path).unwrap();
        connection
            .execute(
                "INSERT INTO profiles (id) VALUES ('46b2d42c-66dc-4e4b-ac5f-743481333732')",
                [],
            )
            .unwrap();
    }
    let (_app, ambiguous) = test_window(Some(path));
    assert_eq!(
        invoke(&ambiguous, "list_tasks", json!({}), false),
        Err(json!({"code":"profile_unavailable"})),
    );
    let connection = database::open_existing(path).unwrap();
    connection.pragma_update(None, "user_version", 2).unwrap();
    assert_eq!(
        invoke(&ambiguous, "list_tasks", json!({}), false),
        Err(json!({"code":"database_unavailable"})),
    );
}
