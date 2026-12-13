use std::{fs, path::Path};

use serde_json::{Value, json};
use tauri::{
    App, Manager, WebviewWindow, WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};

use tempfile::tempdir;

use super::{commands::database_status::DatabaseState, with_commands};
use crate::database;

fn test_window(data_dir: Option<&Path>) -> (App<MockRuntime>, WebviewWindow<MockRuntime>) {
    let mut builder = with_commands(mock_builder())
        .manage(crate::commands::auth::AuthState::default())
        .manage(crate::sync::Worker::default());
    if let Some(path) = data_dir {
        builder = builder.manage(DatabaseState::start(Ok(path.to_path_buf())));
    }
    let app = builder
        // The mock context still loads app config and ACLs without embedding a second macOS plist.
        .build(tauri::generate_context!(test = true))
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
            "schemaVersion": 4,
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
    database.pragma_update(None, "user_version", 5).unwrap();
    drop(database);
    assert_eq!(
        request("get_database_status", Some(directory.path()), false),
        Ok(json!({
            "storage": "sqlite",
            "state": "error",
            "schemaVersion": 5,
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
fn seminar14_records_task_creation_before_during_and_after_sqlite_lock() {
    let directory = tempdir().unwrap();
    let log_file = directory.path().join("task-events.jsonl");
    let (app, window) = test_window(Some(directory.path()));
    assert!(app.manage(crate::task_monitor::TaskMonitor::new(log_file.clone())));
    assert_eq!(
        invoke(&window, "get_database_status", json!({}), false).unwrap()["state"],
        "ready"
    );
    let create = || invoke(&window, "create_task", json!({"input":task_input()}), false);

    for _ in 0..10 {
        create().unwrap();
    }
    let lock_connection =
        rusqlite::Connection::open(directory.path().join("storage/flowstate.sqlite3")).unwrap();
    lock_connection.execute_batch("BEGIN IMMEDIATE").unwrap();
    for _ in 0..3 {
        assert_eq!(create(), Err(json!({"code":"storage_error"})));
    }
    lock_connection.execute_batch("ROLLBACK").unwrap();
    for _ in 0..10 {
        create().unwrap();
    }
    assert_eq!(
        invoke(&window, "list_tasks", json!({}), false)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        20
    );

    let log = fs::read_to_string(log_file).unwrap();
    let records: Vec<Value> = log
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(records.len(), 23);
    for (index, record) in records.iter().enumerate() {
        assert_eq!(record["operation"], "create_task");
        assert!(record.get("title").is_none());
        assert!(record.get("subject").is_none());
        if (10..13).contains(&index) {
            assert_eq!(record["outcome"], "error");
            assert_eq!(record["storage_code"], "SQLITE_BUSY");
        } else {
            assert_eq!(record["outcome"], "success");
        }
    }
    if let Some(export) = std::env::var_os("FLOWSTATE_S14_EXPERIMENT_LOG") {
        fs::write(export, &log).unwrap();
    }
    print!("{log}");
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
            .execute("DELETE FROM local_profile_state", [])
            .unwrap();
    }
    let (_app, ambiguous) = test_window(Some(path));
    assert_eq!(
        invoke(&ambiguous, "list_tasks", json!({}), false),
        Err(json!({"code":"profile_unavailable"})),
    );
    let connection = database::open_existing(path).unwrap();
    connection.pragma_update(None, "user_version", 5).unwrap();
    assert_eq!(
        invoke(&ambiguous, "list_tasks", json!({}), false),
        Err(json!({"code":"database_unavailable"})),
    );
}

fn weekly_minutes() -> Value {
    json!({
        "monday": 180, "tuesday": 180, "wednesday": 180, "thursday": 180,
        "friday": 180, "saturday": 180, "sunday": 180
    })
}

#[test]
fn study_preferences_ipc_reads_defaults_and_persists_the_week_after_restart() {
    let directory = tempdir().unwrap();
    let path = directory.path();
    let mut week = weekly_minutes();
    week["monday"] = json!(0);
    week["sunday"] = json!(720);
    {
        let (_app, window) = test_window(Some(path));
        assert_eq!(
            invoke(&window, "get_study_preferences", json!({}), false),
            Ok(weekly_minutes())
        );
        assert_eq!(
            invoke(
                &window,
                "save_study_preferences",
                json!({"input": week}),
                false
            ),
            Ok(week.clone()),
        );
    }
    assert_eq!(
        request("get_study_preferences", Some(path), false),
        Ok(week)
    );
}

#[test]
fn study_preferences_ipc_rejects_bad_weeks_without_a_partial_write() {
    let directory = tempdir().unwrap();
    let (_app, window) = test_window(Some(directory.path()));
    for minutes in [json!(-1), json!(721), json!(15.5), json!(null), json!("60")] {
        let mut input = weekly_minutes();
        input["saturday"] = minutes;
        assert_eq!(
            invoke(
                &window,
                "save_study_preferences",
                json!({"input": input}),
                false
            ),
            Err(json!({"code": "validation_error", "field": "input"})),
        );
    }

    let mut missing = weekly_minutes();
    missing.as_object_mut().unwrap().remove("sunday");
    let mut foreign_profile = weekly_minutes();
    foreign_profile["profileId"] = json!("foreign");
    for input in [missing, foreign_profile] {
        assert_eq!(
            invoke(
                &window,
                "save_study_preferences",
                json!({"input": input}),
                false
            ),
            Err(json!({"code": "validation_error", "field": "input"})),
        );
    }

    assert_eq!(
        invoke(&window, "get_study_preferences", json!({}), false),
        Ok(weekly_minutes()),
    );
}

#[test]
fn study_preferences_ipc_denies_remote_origins_and_reports_unavailable_database() {
    let directory = tempdir().unwrap();
    assert!(request("get_study_preferences", Some(directory.path()), true).is_err());
    let (_app, window) = test_window(Some(directory.path()));
    assert!(
        invoke(
            &window,
            "save_study_preferences",
            json!({"input": weekly_minutes()}),
            true
        )
        .is_err()
    );
    assert_eq!(
        request("get_study_preferences", None, false),
        Err(json!({"code": "database_unavailable"})),
    );
}

#[test]
fn study_preferences_ipc_rejects_an_ambiguous_profile() {
    let directory = tempdir().unwrap();
    let path = directory.path();
    database::initialize(path).unwrap();
    let connection = database::open_existing(path).unwrap();
    connection
        .execute(
            "UPDATE profiles SET supabase_user_id = '11111111-1111-4111-8111-111111111111'",
            [],
        )
        .unwrap();
    drop(connection);
    let (_app, window) = test_window(Some(path));
    for (command, body) in [
        ("get_study_preferences", json!({})),
        ("save_study_preferences", json!({"input": weekly_minutes()})),
    ] {
        assert_eq!(
            invoke(&window, command, body, false),
            Err(json!({"code": "profile_unavailable"})),
        );
    }
}

#[test]
fn auth_commands_deny_remote_origins_and_reject_identity_injection() {
    let dir = tempdir().unwrap();
    let (_app, window) = test_window(Some(dir.path()));
    for command in [
        "get_auth_status",
        "sign_in",
        "sign_up",
        "request_password_recovery",
        "reset_password_with_code",
        "refresh_auth_session",
        "link_guest_profile",
        "use_account_profile",
        "sign_out",
    ] {
        let error = invoke(&window, command, json!({}), true).unwrap_err();
        assert!(
            error
                .as_str()
                .is_some_and(|text| text.contains("not allowed")),
            "{command}: {error}"
        );
    }
    assert_eq!(
        invoke(
            &window,
            "sign_in",
            json!({
                "input": {"email":"student@example.test", "password":"placeholder", "supabaseUserId":"arbitrary"}
            }),
            false
        ),
        Err(json!({"code":"invalid_input"}))
    );
    assert_eq!(
        invoke(
            &window,
            "reset_password_with_code",
            json!({
                "input": {"email":"student@example.test", "password":"placeholder", "code":"123456", "refreshToken":"unexpected"}
            }),
            false
        ),
        Err(json!({"code":"invalid_input"}))
    );
    let state = invoke(&window, "get_auth_status", json!({}), false).unwrap();
    assert_eq!(state["localProfile"], "guest");
    assert_eq!(state["profileRevision"], 0);
    for field in ["accessToken", "refreshToken", "password", "supabaseUserId"] {
        assert!(state.get(field).is_none());
    }
}

#[test]
fn sync_ipc_is_local_and_rejects_stale_profile_scopes() {
    let dir = tempdir().unwrap();
    let (_app, window) = test_window(Some(dir.path()));
    let status = invoke(
        &window,
        "get_sync_status",
        json!({"profileRevision":0}),
        false,
    )
    .unwrap();
    assert_eq!(status["phase"], "local");
    assert_eq!(status["enabled"], false);
    assert_eq!(
        invoke(&window, "enable_sync", json!({"profileRevision":0}), false),
        Err(json!("authentication"))
    );
    assert_eq!(
        invoke(
            &window,
            "list_sync_conflicts",
            json!({"profileRevision":42}),
            false
        ),
        Err(json!("profile_changed"))
    );
    for command in [
        "get_sync_status",
        "enable_sync",
        "disable_sync",
        "synchronize_now",
        "list_sync_conflicts",
        "resolve_sync_conflict",
    ] {
        assert!(invoke(&window, command, json!({"profileRevision":0}), true).is_err());
    }
}

#[test]
fn notification_ipc_keeps_the_profile_and_delivery_capability_local() {
    let dir = tempdir().unwrap();
    let (_app, window) = test_window(Some(dir.path()));
    let settings = invoke(
        &window,
        "get_notification_settings",
        json!({"profileRevision":0}),
        false,
    )
    .unwrap();
    assert_eq!(settings["enabled"], false);
    assert_eq!(settings["showTitles"], false);
    assert_eq!(
        invoke(
            &window,
            "get_notification_settings",
            json!({"profileRevision":10}),
            false
        ),
        Err(json!("profile_changed")),
    );
    let mut invalid = settings.clone();
    invalid["dailyTime"] = json!("99:00");
    assert_eq!(
        invoke(
            &window,
            "save_notification_settings",
            json!({"profileRevision":0, "input":invalid}),
            false
        ),
        Err(json!("invalid_settings"))
    );
    for (command, args) in [
        ("get_notification_settings", json!({"profileRevision":0})),
        (
            "save_notification_settings",
            json!({"profileRevision":0,"input":settings}),
        ),
        ("get_notification_status", json!({"profileRevision":0})),
        ("send_test_notification", json!({"profileRevision":0})),
        (
            "get_notification_inputs",
            json!({"profileRevision":0,"known":null}),
        ),
        (
            "update_notification_model",
            json!({"model":{
                "key":{"day":"2027-01-01","profileRevision":0,"inputsRevision":0},
                "plan":{"sessions":0,"minutes":0,"hasUnallocated":false},"workload":null
            }}),
        ),
    ] {
        assert!(invoke(&window, command, args, true).is_err(), "{command}");
    }
}
