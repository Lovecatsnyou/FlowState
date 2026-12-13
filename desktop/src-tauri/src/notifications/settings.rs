use std::path::Path;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::repositories::profiles;

use super::Error;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Settings {
    pub(crate) enabled: bool,
    pub(crate) deadlines: bool,
    pub(crate) lead_days: u8,
    pub(crate) overdue: bool,
    pub(crate) daily_plan: bool,
    pub(crate) daily_time: String,
    pub(crate) workload: bool,
    pub(crate) show_titles: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            deadlines: true,
            lead_days: 1,
            overdue: true,
            daily_plan: true,
            daily_time: "09:00".into(),
            workload: true,
            show_titles: false,
        }
    }
}

impl Settings {
    pub(super) fn minute(&self) -> Option<u32> {
        match self.daily_time.as_bytes() {
            [
                h1 @ b'0'..=b'2',
                h2 @ b'0'..=b'9',
                b':',
                m1 @ b'0'..=b'5',
                m2 @ b'0'..=b'9',
            ] => {
                let hours = (h1 - b'0') * 10 + (h2 - b'0');
                let minutes = (m1 - b'0') * 10 + (m2 - b'0');
                (hours < 24).then_some(u32::from(hours) * 60 + u32::from(minutes))
            }
            _ => None,
        }
    }
}

pub(super) fn read(db: &Connection, profile: &str) -> rusqlite::Result<Settings> {
    Ok(db.query_row(
        "SELECT enabled, deadlines, lead_days, overdue, daily_plan, daily_time, workload, show_titles
         FROM notification_settings WHERE profile_id = ?1",
        [profile],
        |row| Ok(Settings {
            enabled: row.get(0)?, deadlines: row.get(1)?, lead_days: row.get(2)?, overdue: row.get(3)?,
            daily_plan: row.get(4)?, daily_time: row.get(5)?, workload: row.get(6)?, show_titles: row.get(7)?,
        }),
    ).optional()?.unwrap_or_default())
}

pub(crate) fn load(path: &Path, revision: i64) -> Result<Settings, Error> {
    Ok(profiles::with_active(
        path,
        TransactionBehavior::Deferred,
        revision,
        |db, profile| Ok(read(db, &profile)?),
    )?)
}

pub(crate) fn save(path: &Path, revision: i64, input: Settings) -> Result<Settings, Error> {
    if !matches!(input.lead_days, 0 | 1 | 3 | 7) || input.minute().is_none() {
        return Err(Error::InvalidSettings);
    }

    Ok(profiles::with_active(
        path,
        TransactionBehavior::Immediate,
        revision,
        |db, profile| {
            db.execute(
            "INSERT INTO notification_settings (profile_id, enabled, deadlines, lead_days, overdue,
                daily_plan, daily_time, workload, show_titles) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)
             ON CONFLICT (profile_id) DO UPDATE SET enabled=excluded.enabled, deadlines=excluded.deadlines,
                lead_days=excluded.lead_days, overdue=excluded.overdue, daily_plan=excluded.daily_plan,
                daily_time=excluded.daily_time, workload=excluded.workload, show_titles=excluded.show_titles",
            params![profile, input.enabled, input.deadlines, input.lead_days, input.overdue,
                input.daily_plan, input.daily_time, input.workload, input.show_titles],
        )?;
            Ok(input)
        },
    )?)
}
