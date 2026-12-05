use tauri::Manager;

mod commands;
mod database;
mod domain;
mod repositories;

fn with_commands<R: tauri::Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder.invoke_handler(tauri::generate_handler![
        commands::app_info::get_app_info,
        commands::database_status::get_database_status,
        commands::tasks::create_task,
        commands::tasks::list_tasks,
        commands::tasks::get_task,
        commands::tasks::update_task,
        commands::tasks::delete_task,
        commands::study_preferences::get_study_preferences,
        commands::study_preferences::save_study_preferences,
    ])
}

pub fn run() {
    with_commands(tauri::Builder::default())
        .setup(|app| {
            app.manage(commands::database_status::DatabaseState::start(
                app.path().app_local_data_dir(),
            ));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to run FlowState");
}

#[cfg(test)]
mod tests;
