use std::path::Path;

use chrono::{Datelike, Days};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::repositories::{profiles, tasks::RepositoryError};

use super::{
    Error,
    model::{Key, Model, Moment},
    settings::{self, Settings},
};

const NAME_LIMIT: usize = 3;

pub(super) struct Message {
    pub(super) title: &'static str,
    pub(super) body: String,
    daily: bool,
}

pub(super) struct Batch {
    key: Key,
    settings: Settings,
    pub(super) messages: Vec<Message>,
}

impl Batch {
    pub(super) fn profile_revision(&self) -> i64 {
        self.key.profile_revision
    }

    pub(super) fn handoff(
        &self,
        path: &Path,
        time: Moment,
        message: &Message,
        send: impl FnOnce() -> Result<(), Error>,
    ) -> Result<(), Error> {
        // The SQLite read transaction guards the last scope check through handoff.
        // On Linux the system call is bounded; on other platforms this queues the request.
        profiles::with_active(
            path,
            TransactionBehavior::Deferred,
            self.key.profile_revision,
            |db, profile| {
                let current = Key::read(db, &profile, self.key.profile_revision, time)?;
                let settings = settings::read(db, &profile)?;
                if self.key != current
                    || self.settings != settings
                    || (message.daily
                        && settings.minute().is_none_or(|minute| time.minute < minute))
                {
                    return Ok(Err(Error::StaleModel));
                }
                Ok(send())
            },
        )?
    }
}

pub(super) fn configuration(path: &Path) -> Result<(i64, bool), RepositoryError> {
    profiles::transaction(path, TransactionBehavior::Deferred, |db| {
        let profile = profiles::read(db)?;
        Ok((
            profile.revision,
            settings::read(db, &profile.active_id)?.enabled,
        ))
    })
}

pub(super) fn reserve(path: &Path, time: Moment, model: Option<&Model>) -> Result<Batch, Error> {
    Ok(profiles::transaction(
        path,
        TransactionBehavior::Immediate,
        |db| {
            let profile = profiles::read(db)?;
            let id = &profile.active_id;
            let settings = settings::read(db, id)?;
            let key = Key::read(db, id, profile.revision, time)?;
            let messages = if settings.enabled {
                let floor = cleanup(db, id, time)?;
                if floor
                    .as_deref()
                    .is_some_and(|closed| key.day.as_str() <= closed)
                {
                    Vec::new()
                } else {
                    collect(
                        db,
                        id,
                        time,
                        &key,
                        &settings,
                        model.filter(|model| model.key == key),
                    )?
                }
            } else {
                Vec::new()
            };
            Ok(Batch {
                key,
                settings,
                messages,
            })
        },
    )?)
}

fn cleanup(db: &Connection, profile: &str, time: Moment) -> rusqlite::Result<Option<String>> {
    if let Some(date) = time
        .date
        .checked_sub_days(Days::new(32))
        .filter(|day| day.year() >= 1)
    {
        let floor = date.format("%Y-%m-%d").to_string();
        let changed = db.execute(
            "INSERT INTO notification_retention(profile_id,closed_through) VALUES (?1,?2)
             ON CONFLICT(profile_id) DO UPDATE SET closed_through=excluded.closed_through
             WHERE notification_retention.closed_through < excluded.closed_through",
            params![profile, floor],
        )?;
        if changed != 0 {
            db.execute(
                "DELETE FROM notification_history WHERE profile_id=?1 AND local_day<=?2",
                params![profile, floor],
            )?;
        }
    }
    db.query_row(
        "SELECT closed_through FROM notification_retention WHERE profile_id=?1",
        [profile],
        |row| row.get(0),
    )
    .optional()
}

fn claimed(db: &Connection, profile: &str, day: &str, kind: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM notification_history
            WHERE profile_id=?1 AND local_day=?2 AND kind=?3 AND task_id='')",
        params![profile, day, kind],
        |row| row.get(0),
    )
}

fn claim(db: &Connection, profile: &str, day: &str, kind: &str) -> rusqlite::Result<bool> {
    Ok(db.execute(
        "INSERT INTO notification_history(profile_id,local_day,kind) VALUES (?1,?2,?3)
         ON CONFLICT DO NOTHING",
        params![profile, day, kind],
    )? == 1)
}

fn collect(
    db: &Connection,
    profile: &str,
    time: Moment,
    key: &Key,
    settings: &Settings,
    model: Option<&Model>,
) -> rusqlite::Result<Vec<Message>> {
    let day = key.day.as_str();
    let mut messages = Vec::new();

    if settings.deadlines
        && !claimed(db, profile, day, "deadline")?
        && let Some(target) = time
            .date
            .checked_add_days(Days::new(u64::from(settings.lead_days)))
            .filter(|date| date.year() <= 9999)
    {
        let target = target.format("%Y-%m-%d").to_string();
        if let Some(body) = task_summary(db, profile, &target, false, settings.show_titles)?
            && claim(db, profile, day, "deadline")?
        {
            db.execute(
                "INSERT INTO notification_history(profile_id,local_day,kind,task_id,deadline)
                 SELECT profile_id,?2,'deadline',id,deadline FROM tasks
                 WHERE profile_id=?1 AND deadline=?3 AND status<>'completed' ON CONFLICT DO NOTHING",
                params![profile, day, target],
            )?;
            messages.push(Message {
                title: "Приближается дедлайн",
                body: format!("{body}\nДедлайн — {target}."),
                daily: false,
            });
        }
    }
    let daily = settings
        .minute()
        .is_some_and(|minute| time.minute >= minute);
    if settings.overdue
        && daily
        && !claimed(db, profile, day, "overdue")?
        && let Some(body) = task_summary(db, profile, day, true, settings.show_titles)?
        && claim(db, profile, day, "overdue")?
    {
        messages.push(Message {
            title: "Просроченные задачи",
            body,
            daily: true,
        });
    }
    if let Some(model) = model {
        let plan = &model.plan;
        if settings.daily_plan && daily && plan.sessions > 0 && claim(db, profile, day, "plan")? {
            let mut body = format!(
                "Учебных частей: {}. Всего минут: {}.",
                plan.sessions, plan.minutes
            );
            if plan.has_unallocated {
                body.push_str(" Осталось нераспределённое время.");
            }
            messages.push(Message {
                title: "Учебный план на сегодня",
                body,
                daily: true,
            });
        }
        if settings.workload
            && let Some(load) = &model.workload
            && claim(db, profile, day, "workload")?
        {
            messages.push(Message {
                title: "Высокая нагрузка на сегодня",
                body: format!(
                    "Задач с дедлайном сегодня: {}. Трудоёмкость — {} мин при лимите {} мин.",
                    load.task_count, load.minutes, load.available
                ),
                daily: false,
            });
        }
    }
    Ok(messages)
}

fn task_summary(
    db: &Connection,
    profile: &str,
    date: &str,
    overdue: bool,
    show_titles: bool,
) -> rusqlite::Result<Option<String>> {
    let predicate = if overdue {
        "deadline < ?2 AND deadline >= '0001-01-01'"
    } else {
        "deadline = ?2"
    };
    let filter =
        format!(" FROM tasks WHERE profile_id = ?1 AND status <> 'completed' AND {predicate}");
    let count: i64 = db.query_row(
        &format!("SELECT count(*){filter}"),
        params![profile, date],
        |row| row.get(0),
    )?;
    if count == 0 {
        return Ok(None);
    }
    let mut body = format!("Активных задач: {count}.");
    if show_titles {
        let mut query = db.prepare(&format!(
            "SELECT title{filter} ORDER BY deadline,id LIMIT {NAME_LIMIT}"
        ))?;
        let rows = query.query_map(params![profile, date], |row| row.get::<_, String>(0))?;
        for title in rows {
            let title: String = title?
                .chars()
                .filter(|ch| !ch.is_control())
                .take(60)
                .collect();
            if !title.trim().is_empty() {
                body.push('\n');
                body.push_str(&title);
            }
        }
    }
    Ok(Some(body))
}
