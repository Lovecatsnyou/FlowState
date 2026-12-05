fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "get_app_info",
        "get_database_status",
        "create_task",
        "list_tasks",
        "get_task",
        "update_task",
        "delete_task",
        "get_study_preferences",
        "save_study_preferences",
    ]);
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);

    tauri_build::try_build(attributes).expect("failed to configure FlowState");
}
