use serde_json::{Value, json};
use tauri::{
    WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};

use super::with_commands;

fn request_app_info(remote_origin: bool) -> Result<Value, Value> {
    let app = with_commands(mock_builder())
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
            cmd: "get_app_info".into(),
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
        request_app_info(false),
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
    assert!(request_app_info(true).is_err());
}
