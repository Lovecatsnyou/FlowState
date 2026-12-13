use std::path::Path;

use chrono::{Datelike, Local, NaiveDate, Timelike};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::{
    domain::task::Task,
    repositories::{
        profiles,
        study_preferences::{self, StudyPreferences},
        tasks::TaskRepository,
    },
};

use super::{Error, settings};

#[derive(Clone, Copy, Debug)]
pub(super) struct Moment {
    pub(super) date: NaiveDate,
    pub(super) minute: u32,
}

impl Moment {
    pub(super) fn now() -> Option<Self> {
        let local = Local::now();
        (1..=9999).contains(&local.year()).then(|| Self {
            date: local.date_naive(),
            minute: local.hour() * 60 + local.minute(),
        })
    }

    pub(super) fn day(self) -> String {
        self.date.format("%Y-%m-%d").to_string()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Key {
    pub(super) day: String,
    pub(super) profile_revision: i64,
    pub(super) inputs_revision: i64,
}

pub(super) fn revision(db: &Connection, profile: &str) -> rusqlite::Result<i64> {
    Ok(db
        .query_row(
            "SELECT revision FROM notification_inputs WHERE profile_id = ?1",
            [profile],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(0))
}

impl Key {
    pub(super) fn read(
        db: &Connection,
        profile: &str,
        profile_revision: i64,
        time: Moment,
    ) -> rusqlite::Result<Self> {
        Ok(Self {
            day: time.day(),
            profile_revision,
            inputs_revision: revision(db, profile)?,
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Inputs {
    key: Key,
    tasks: Vec<Task>,
    preferences: StudyPreferences,
}

pub(crate) fn inputs(
    path: &Path,
    profile_revision: i64,
    known: Option<Key>,
) -> Result<Option<Inputs>, Error> {
    let time = Moment::now().ok_or(Error::StaleModel)?;
    Ok(profiles::with_active(
        path,
        TransactionBehavior::Deferred,
        profile_revision,
        |db, profile| {
            let config = settings::read(db, &profile)?;
            if !config.enabled || (!config.daily_plan && !config.workload) {
                return Ok(None);
            }
            let key = Key::read(db, &profile, profile_revision, time)?;
            if known.as_ref() == Some(&key) {
                return Ok(None);
            }
            let preferences = study_preferences::read(db, &profile)?;
            let tasks = TaskRepository::for_profile(db, profile).list()?;
            Ok(Some(Inputs {
                key,
                tasks,
                preferences,
            }))
        },
    )?)
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Model {
    pub(super) key: Key,
    pub(super) plan: Plan,
    pub(super) workload: Option<Workload>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Plan {
    pub(super) sessions: u16,
    pub(super) minutes: u16,
    pub(super) has_unallocated: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Workload {
    pub(super) task_count: u32,
    pub(super) minutes: u64,
    pub(super) available: u16,
}

impl Model {
    pub(super) fn validate(&self, path: &Path) -> Result<(), Error> {
        let plan = &self.plan;
        if plan.minutes > 720
            || plan.sessions > plan.minutes
            || (plan.sessions == 0) != (plan.minutes == 0)
            || self.workload.as_ref().is_some_and(|load| {
                load.task_count == 0
                    || load.available > 720
                    || load.minutes <= u64::from(load.available)
                    || load.minutes > 9_007_199_254_740_991
            })
        {
            return Err(Error::InvalidModel);
        }

        let time = Moment::now().ok_or(Error::StaleModel)?;
        let current = profiles::with_active(
            path,
            TransactionBehavior::Deferred,
            self.key.profile_revision,
            |db, profile| Ok(Key::read(db, &profile, self.key.profile_revision, time)?),
        )?;
        (self.key == current).then_some(()).ok_or(Error::StaleModel)
    }
}
