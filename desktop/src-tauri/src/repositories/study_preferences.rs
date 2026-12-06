use std::path::Path;

use rusqlite::{TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::{
    domain::task::ValidationError,
    repositories::{profiles, tasks::RepositoryError},
    sync::outbox,
};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StudyPreferences {
    monday: i64,
    tuesday: i64,
    wednesday: i64,
    thursday: i64,
    friday: i64,
    saturday: i64,
    sunday: i64,
}

pub(crate) fn load(data_dir: &Path, revision: i64) -> Result<StudyPreferences, RepositoryError> {
    profiles::with_active(
        data_dir,
        TransactionBehavior::Deferred,
        revision,
        |connection, profile_id| {
            Ok(connection.query_row(
                "SELECT monday_minutes, tuesday_minutes, wednesday_minutes, thursday_minutes,
                    friday_minutes, saturday_minutes, sunday_minutes
             FROM study_preferences WHERE profile_id = ?1",
                [profile_id],
                |row| {
                    Ok(StudyPreferences {
                        monday: row.get(0)?,
                        tuesday: row.get(1)?,
                        wednesday: row.get(2)?,
                        thursday: row.get(3)?,
                        friday: row.get(4)?,
                        saturday: row.get(5)?,
                        sunday: row.get(6)?,
                    })
                },
            )?)
        },
    )
}

pub(crate) fn save(
    data_dir: &Path,
    revision: i64,
    input: StudyPreferences,
) -> Result<StudyPreferences, RepositoryError> {
    let minutes = [
        input.monday,
        input.tuesday,
        input.wednesday,
        input.thursday,
        input.friday,
        input.saturday,
        input.sunday,
    ];
    if minutes.iter().any(|value| !(0..=720).contains(value)) {
        return Err(ValidationError("input").into());
    }

    profiles::with_active(
        data_dir,
        TransactionBehavior::Immediate,
        revision,
        |connection, profile_id| {
            let changes = connection.execute(
                "UPDATE study_preferences SET monday_minutes = ?1, tuesday_minutes = ?2,
                    wednesday_minutes = ?3, thursday_minutes = ?4, friday_minutes = ?5,
                    saturday_minutes = ?6, sunday_minutes = ?7 WHERE profile_id = ?8",
                params![
                    minutes[0], minutes[1], minutes[2], minutes[3], minutes[4], minutes[5],
                    minutes[6], profile_id
                ],
            )?;
            if changes != 1 {
                return Err(rusqlite::Error::QueryReturnedNoRows.into());
            }
            outbox::capture(
                connection,
                &profile_id,
                "preferences",
                "weekly",
                &serde_json::json!(&input),
            )?;
            Ok(input)
        },
    )
}
