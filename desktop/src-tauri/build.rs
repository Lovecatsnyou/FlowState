fn main() {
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
