use serde_json::Value;
use tauri::{AppHandle, Runtime};

use crate::{
    commands::tasks::{TaskError, decode_input, run_storage_operation},
    repositories::study_preferences::{self, StudyPreferences},
};

#[tauri::command]
pub(crate) async fn get_study_preferences<R: Runtime>(
    app: AppHandle<R>,
) -> Result<StudyPreferences, TaskError> {
    run_storage_operation(app, study_preferences::load).await
}

#[tauri::command]
pub(crate) async fn save_study_preferences<R: Runtime>(
    app: AppHandle<R>,
    input: Option<Value>,
) -> Result<StudyPreferences, TaskError> {
    let input = decode_input(input)?;
    run_storage_operation(app, |data_dir| study_preferences::save(data_dir, input)).await
}
