use std::path::Path;

use rusqlite::{Connection, TransactionBehavior, params};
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
        |connection, profile_id| Ok(read(connection, &profile_id)?),
    )
}

pub(crate) fn read(
    connection: &Connection,
    profile_id: &str,
) -> rusqlite::Result<StudyPreferences> {
    connection.query_row(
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
    )
}

impl StudyPreferences {
    pub(crate) fn defaults() -> Self {
        Self {
            monday: 180,
            tuesday: 180,
            wednesday: 180,
            thursday: 180,
            friday: 180,
            saturday: 180,
            sunday: 180,
        }
    }

    fn minutes(&self) -> [i64; 7] {
        [
            self.monday,
            self.tuesday,
            self.wednesday,
            self.thursday,
            self.friday,
            self.saturday,
            self.sunday,
        ]
    }

    pub(crate) fn valid(&self) -> bool {
        self.minutes().iter().all(|value| (0..=720).contains(value))
    }

    pub(crate) fn write(&self, connection: &Connection, profile_id: &str) -> rusqlite::Result<()> {
        let [
            monday,
            tuesday,
            wednesday,
            thursday,
            friday,
            saturday,
            sunday,
        ] = self.minutes();
        let changes = connection.execute(
            "UPDATE study_preferences SET monday_minutes = ?1, tuesday_minutes = ?2,
              wednesday_minutes = ?3, thursday_minutes = ?4, friday_minutes = ?5,
              saturday_minutes = ?6, sunday_minutes = ?7 WHERE profile_id = ?8",
            params![
                monday, tuesday, wednesday, thursday, friday, saturday, sunday, profile_id
            ],
        )?;
        if changes != 1 {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
        Ok(())
    }
}

pub(crate) fn save(
    data_dir: &Path,
    revision: i64,
    input: StudyPreferences,
) -> Result<StudyPreferences, RepositoryError> {
    if !input.valid() {
        return Err(ValidationError("input").into());
    }
    profiles::with_active(
        data_dir,
        TransactionBehavior::Immediate,
        revision,
        |connection, profile_id| {
            input.write(connection, &profile_id)?;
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
