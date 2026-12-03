fn main() {
    let manifest =
        tauri_build::AppManifest::new().commands(&["get_app_info", "get_database_status"]);
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);

    tauri_build::try_build(attributes).expect("failed to configure FlowState");
}
