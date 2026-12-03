use tauri::Manager;

mod commands;
mod database;
mod domain;
mod repositories;

fn with_commands<R: tauri::Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder.invoke_handler(tauri::generate_handler![
        commands::app_info::get_app_info,
        commands::database_status::get_database_status,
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
