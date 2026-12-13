use tauri::Manager;

mod auth;
mod cloud_config;
mod commands;
mod database;
mod domain;
mod notifications;
mod repositories;
mod sync;
mod task_monitor;

fn with_commands<R: tauri::Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder.invoke_handler(tauri::generate_handler![
        commands::app_info::get_app_info,
        commands::auth::get_auth_status,
        commands::auth::sign_in,
        commands::auth::sign_up,
        commands::auth::request_password_recovery,
        commands::auth::reset_password_with_code,
        commands::auth::refresh_auth_session,
        commands::auth::link_guest_profile,
        commands::auth::use_account_profile,
        commands::auth::sign_out,
        commands::database_status::get_database_status,
        commands::tasks::create_task,
        commands::tasks::list_tasks,
        commands::tasks::get_task,
        commands::tasks::update_task,
        commands::tasks::delete_task,
        commands::study_preferences::get_study_preferences,
        commands::study_preferences::save_study_preferences,
        commands::sync::get_sync_status,
        commands::sync::enable_sync,
        commands::sync::disable_sync,
        commands::sync::synchronize_now,
        commands::sync::list_sync_conflicts,
        commands::sync::resolve_sync_conflict,
        commands::notifications::get_notification_settings,
        commands::notifications::save_notification_settings,
        commands::notifications::get_notification_status,
        commands::notifications::send_test_notification,
        commands::notifications::get_notification_inputs,
        commands::notifications::update_notification_model,
    ])
}

pub fn run() {
    with_commands(tauri::Builder::default())
        .manage(commands::auth::AuthState::default())
        .manage(sync::Worker::default())
        .manage(notifications::delivery::Delivery::default())
        .manage(notifications::worker::Worker::default())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            app.manage(commands::database_status::DatabaseState::start(
                app.path().app_local_data_dir(),
            ));
            if let Some(path) = std::env::var_os("FLOWSTATE_TASK_MONITOR_LOG") {
                app.manage(task_monitor::TaskMonitor::new(path.into()));
            }
            commands::sync::start(app.handle().clone());
            notifications::worker::start(app.handle().clone());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to run FlowState");
}

#[cfg(test)]
mod tests;
