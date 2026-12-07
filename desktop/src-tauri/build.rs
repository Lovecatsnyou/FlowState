#[path = "src/cloud_config.rs"]
mod cloud_config;

use std::env;

const MODE: &str = "FLOWSTATE_PACKAGED_CLOUD_MODE";
const URL: &str = "FLOWSTATE_TEST_SUPABASE_URL";
const KEY: &str = "FLOWSTATE_TEST_SUPABASE_PUBLIC_KEY";

fn configure_cloud() {
    for name in [MODE, URL, KEY] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let mode = match env::var(MODE) {
        Ok(mode) => mode,
        Err(env::VarError::NotPresent) => "developer".into(),
        Err(_) => panic!("invalid FLOWSTATE_PACKAGED_CLOUD_MODE"),
    };
    let (url, key) = match mode.as_str() {
        "developer" | "offline" => (String::new(), String::new()),
        "test" => {
            let url = env::var(URL).expect("test packaging requires FLOWSTATE_TEST_SUPABASE_URL");
            let key =
                env::var(KEY).expect("test packaging requires FLOWSTATE_TEST_SUPABASE_PUBLIC_KEY");
            let origin = cloud_config::public_project(&url, &key)
                .expect("test packaging requires an HTTPS origin and a publishable or anon key");
            (origin.to_string(), key.trim().to_owned())
        }
        _ => panic!("unsupported FLOWSTATE_PACKAGED_CLOUD_MODE"),
    };
    println!("cargo:rustc-env=FLOWSTATE_COMPILED_SUPABASE_URL={url}");
    println!("cargo:rustc-env=FLOWSTATE_COMPILED_SUPABASE_KEY={key}");
    println!("cargo:rustc-env=FLOWSTATE_COMPILED_CLOUD_MODE={mode}");
}

fn main() {
    configure_cloud();
    let manifest = tauri_build::AppManifest::new().commands(&[
        "get_app_info",
        "get_auth_status",
        "sign_in",
        "sign_up",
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
