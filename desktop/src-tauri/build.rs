#[path = "src/cloud_config.rs"]
mod cloud_config;

use std::env;

const MODE: &str = "FLOWSTATE_PACKAGED_CLOUD_MODE";
const TEST_PROJECT: [&str; 2] = [
    "FLOWSTATE_TEST_SUPABASE_URL",
    "FLOWSTATE_TEST_SUPABASE_PUBLIC_KEY",
];
const PRODUCTION_PROJECT: [&str; 2] = [
    "FLOWSTATE_PRODUCTION_SUPABASE_URL",
    "FLOWSTATE_PRODUCTION_SUPABASE_PUBLIC_KEY",
];

fn configure_cloud() {
    for name in [MODE]
        .into_iter()
        .chain(TEST_PROJECT)
        .chain(PRODUCTION_PROJECT)
    {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let mode = match env::var(MODE) {
        Ok(mode) => mode,
        Err(env::VarError::NotPresent) => "developer".into(),
        Err(_) => panic!("invalid FLOWSTATE_PACKAGED_CLOUD_MODE"),
    };
    let (url, key) = match mode.as_str() {
        "developer" | "offline" => (String::new(), String::new()),
        "test" => packaged_project(TEST_PROJECT),
        "production" => packaged_project(PRODUCTION_PROJECT),
        _ => panic!("unsupported FLOWSTATE_PACKAGED_CLOUD_MODE"),
    };
    println!("cargo:rustc-env=FLOWSTATE_COMPILED_SUPABASE_URL={url}");
    println!("cargo:rustc-env=FLOWSTATE_COMPILED_SUPABASE_KEY={key}");
    println!("cargo:rustc-env=FLOWSTATE_COMPILED_CLOUD_MODE={mode}");
}

fn packaged_project([url_name, key_name]: [&str; 2]) -> (String, String) {
    let url = env::var(url_name).unwrap_or_else(|_| panic!("packaging requires {url_name}"));
    let key = env::var(key_name).unwrap_or_else(|_| panic!("packaging requires {key_name}"));
    let origin = cloud_config::public_project(&url, &key)
        .expect("cloud packaging requires an HTTPS origin and a publishable or legacy anon key");
    (origin.to_string(), key.trim().to_owned())
}

fn main() {
    configure_cloud();
    let manifest = tauri_build::AppManifest::new().commands(&[
        "get_app_info",
        "get_auth_status",
        "sign_in",
        "sign_up",
        "request_password_recovery",
        "reset_password_with_code",
        "refresh_auth_session",
        "link_guest_profile",
        "use_account_profile",
        "sign_out",
        "get_database_status",
        "create_task",
        "list_tasks",
        "get_task",
        "update_task",
        "delete_task",
        "get_study_preferences",
        "save_study_preferences",
        "get_sync_status",
        "enable_sync",
        "disable_sync",
        "synchronize_now",
        "list_sync_conflicts",
        "resolve_sync_conflict",
        "get_notification_settings",
        "save_notification_settings",
        "get_notification_status",
        "send_test_notification",
        "get_notification_inputs",
        "update_notification_model",
    ]);
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);

    tauri_build::try_build(attributes).expect("failed to configure FlowState");
}
