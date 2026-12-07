use std::{
    path::Path,
    process::{Command, Stdio},
};

use chrono::{FixedOffset, NaiveDate, TimeZone, Timelike, Utc};
use rusqlite::{TransactionBehavior, params};
use tempfile::{TempDir, tempdir};
use uuid::Uuid;

use crate::{database, repositories::profiles};

use super::{
    Error,
    model::{Key, Model, Moment, Plan, Workload},
    reminders,
    settings::{self, Settings},
};

const ACCOUNT: &str = "11111111-1111-4111-8111-111111111111";
const ORIGIN: &str = "https://notifications.example.test";

fn moment(date: &str, minute: u32) -> Moment {
    Moment {
        date: NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap(),
        minute,
    }
}

fn fixture() -> TempDir {
    let dir = tempdir().unwrap();
    database::initialize(dir.path()).unwrap();
    dir
}

fn enabled(path: &Path) -> Settings {
    settings::save(
        path,
        0,
        Settings {
            enabled: true,
            ..Settings::default()
        },
    )
    .unwrap()
}

fn task(path: &Path, title: &str, deadline: &str, status: &str) -> String {
    let id = Uuid::new_v4().to_string();
    profiles::with_active(path, TransactionBehavior::Immediate, 0, |db, profile| {
        db.execute(
            "INSERT INTO tasks(profile_id,id,title,subject,deadline,estimated_minutes,priority,status)
             VALUES (?1,?2,?3,'Математика',?4,45,'Высокий',?5)",
            params![profile, id, title, deadline, status],
        )?;
        Ok(())
    }).unwrap();
    id
}

fn model(path: &Path, time: Moment, plan: Plan, workload: Option<Workload>) -> Model {
    let key = profiles::with_active(path, TransactionBehavior::Deferred, 0, |db, profile| {
        Ok(Key::read(db, &profile, 0, time)?)
    })
    .unwrap();
    Model {
        key,
        plan,
        workload,
    }
}

#[test]
fn deadline_batches_are_private_by_default_and_bound_the_names_and_daily_count() {
    let dir = fixture();
    let path = dir.path();
    for _ in 0..8 {
        task(path, "Приватная задача", "2027-02-13", "pending");
    }
    task(path, "Выполнена", "2027-02-13", "completed");
    let time = moment("2027-02-12", 8 * 60);
    assert!(
        reminders::reserve(path, time, None)
            .unwrap()
            .messages
            .is_empty()
    );
    let initial = enabled(path);
    let batch = reminders::reserve(path, time, None).unwrap();
    assert_eq!(batch.messages.len(), 1);
    assert!(!batch.messages[0].body.contains("Приватная"));
    assert!(batch.messages[0].body.contains("8"));
    assert!(
        reminders::reserve(path, time, None)
            .unwrap()
            .messages
            .is_empty()
    );

    settings::save(
        path,
        0,
        Settings {
            show_titles: true,
            ..initial
        },
    )
    .unwrap();
    for _ in 0..6 {
        task(path, "Подробность", "2027-02-14", "pending");
    }
    let next = reminders::reserve(path, moment("2027-02-13", 8 * 60), None).unwrap();
    assert_eq!(next.messages.len(), 1);
    assert_eq!(next.messages[0].body.matches("Подробность").count(), 3);
    let conn = database::open_existing(path).unwrap();
    assert_eq!(conn.query_row(
        "SELECT count(*) FROM notification_history WHERE kind='deadline' AND task_id<>'' AND deadline='2027-02-14'",
        [], |row| row.get::<_, i64>(0),
    ).unwrap(), 6);
}

#[test]
fn deadline_change_is_read_before_claiming_and_year_boundary_never_wraps() {
    let dir = fixture();
    let path = dir.path();
    let config = enabled(path);
    let id = task(path, "Перенесена", "2027-02-13", "pending");
    let db = database::open_existing(path).unwrap();
    db.execute("UPDATE tasks SET deadline='2027-02-14' WHERE id=?1", [&id])
        .unwrap();
    assert!(
        reminders::reserve(path, moment("2027-02-12", 100), None)
            .unwrap()
            .messages
            .is_empty()
    );
    assert_eq!(
        reminders::reserve(path, moment("2027-02-13", 100), None)
            .unwrap()
            .messages
            .len(),
        1
    );
    task(path, "Граница", "9999-12-31", "pending");
    let edge = moment("9999-12-31", 100);
    assert!(
        reminders::reserve(path, edge, None)
            .unwrap()
            .messages
            .is_empty()
    );
    settings::save(
        path,
        0,
        Settings {
            lead_days: 0,
            ..config
        },
    )
    .unwrap();
    assert_eq!(
        reminders::reserve(path, edge, None).unwrap().messages.len(),
        1
    );
}

#[test]
fn daily_rules_use_the_local_minute_and_ignore_stale_or_empty_planning_snapshots() {
    let dir = fixture();
    let path = dir.path();
    enabled(path);
    task(path, "Старый дедлайн", "2027-02-10", "in_progress");
    task(path, "Сданная", "2027-02-10", "completed");

    let early = moment("2027-02-12", 8 * 60 + 59);
    let empty_plan = model(
        path,
        early,
        Plan {
            sessions: 0,
            minutes: 0,
            has_unallocated: true,
        },
        None,
    );
    assert!(
        reminders::reserve(path, early, Some(&empty_plan))
            .unwrap()
            .messages
            .is_empty()
    );

    let due = moment("2027-02-12", 9 * 60);
    let empty = reminders::reserve(path, due, Some(&empty_plan)).unwrap();
    assert_eq!(empty.messages.len(), 1);
    assert!(empty.messages[0].body.contains("1"));
    let fresh = model(
        path,
        due,
        Plan {
            sessions: 2,
            minutes: 35,
            has_unallocated: true,
        },
        Some(Workload {
            task_count: 1,
            minutes: 45,
            available: 0,
        }),
    );
    let batch = reminders::reserve(path, due, Some(&fresh)).unwrap();
    assert_eq!(batch.messages.len(), 2);
    assert!(batch.messages[0].body.contains("нераспределённое"));
    assert!(batch.messages[1].body.contains("лимите 0"));
    assert!(
        reminders::reserve(path, due, Some(&fresh))
            .unwrap()
            .messages
            .is_empty()
    );

    task(path, "Создана после снимка", "2027-02-12", "pending");
    let next_day = moment("2027-02-15", 9 * 60);
    let resumed = reminders::reserve(path, next_day, Some(&fresh)).unwrap();
    assert_eq!(resumed.messages.len(), 1);
    assert_eq!(resumed.messages[0].title, "Просроченные задачи");
}

#[test]
fn clock_offset_changes_and_retention_keep_daily_keys_safe_after_reopen() {
    let dir = fixture();
    let path = dir.path();
    enabled(path);
    task(path, "Старый дедлайн", "2027-01-02", "pending");
    let instant = Utc.with_ymd_and_hms(2027, 2, 12, 20, 0, 0).unwrap();
    let on = |hours| {
        let local = instant.with_timezone(&FixedOffset::east_opt(hours * 3600).unwrap());
        Moment {
            date: local.date_naive(),
            minute: local.hour() * 60,
        }
    };
    assert_eq!(
        reminders::reserve(path, on(3), None)
            .unwrap()
            .messages
            .len(),
        1
    );
    assert!(
        reminders::reserve(path, on(2), None)
            .unwrap()
            .messages
            .is_empty()
    );
    assert!(
        reminders::reserve(path, on(5), None)
            .unwrap()
            .messages
            .is_empty()
    ); // next day before its reminder
    database::initialize(path).unwrap();
    assert!(
        reminders::reserve(path, on(3), None)
            .unwrap()
            .messages
            .is_empty()
    );
    assert_eq!(
        reminders::reserve(path, moment("2027-05-01", 600), None)
            .unwrap()
            .messages
            .len(),
        1
    );
    assert!(
        reminders::reserve(path, on(3), None)
            .unwrap()
            .messages
            .is_empty()
    );
    let db = database::open_existing(path).unwrap();
    assert_eq!(
        db.query_row(
            "SELECT min(local_day) FROM notification_history",
            [],
            |row| row.get::<_, String>(0)
        )
        .unwrap(),
        "2027-05-01"
    );
}

#[test]
fn a_profile_switch_cancels_the_reserved_handoff_and_rejects_old_models() {
    let dir = fixture();
    let path = dir.path();
    enabled(path);
    let time = Moment::now().unwrap();
    let current = model(
        path,
        time,
        Plan {
            sessions: 1,
            minutes: 20,
            has_unallocated: false,
        },
        None,
    );
    current.validate(path).unwrap();
    let later = Moment {
        minute: 1440,
        ..time
    };
    let batch = reminders::reserve(path, later, Some(&current)).unwrap();
    assert_eq!(batch.messages.len(), 1);
    profiles::activate_login(path, ORIGIN, ACCOUNT, None).unwrap();
    profiles::choose_account(path, ORIGIN, ACCOUNT, false).unwrap();
    assert_eq!(current.validate(path), Err(Error::ProfileChanged));
    assert_eq!(
        batch.handoff(path, later, &batch.messages[0], || panic!("stale handoff")),
        Err(Error::ProfileChanged)
    );
    assert!(
        reminders::reserve(path, later, Some(&current))
            .unwrap()
            .messages
            .is_empty()
    );
    profiles::sign_out(path).unwrap();
    assert!(
        reminders::reserve(path, later, Some(&current))
            .unwrap()
            .messages
            .is_empty()
    );
}

#[test]
fn reservation_is_atomic_across_two_application_processes() {
    let dir = fixture();
    let path = dir.path();
    enabled(path);
    task(path, "Общая очередь", "2027-02-13", "pending");
    let executable = std::env::current_exe().unwrap();
    let spawn = |label| {
        Command::new(&executable)
            .args([
                "--exact",
                "notifications::tests::reservation_worker",
                "--ignored",
            ])
            .env("FLOWSTATE_NOTIFICATIONS_TEST_DATABASE", path)
            .env("FLOWSTATE_NOTIFICATIONS_TEST_CHILD", label)
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    };
    let mut a = spawn("a");
    let mut b = spawn("b");
    std::fs::write(path.join("start"), "").unwrap();
    assert!(a.wait().unwrap().success());
    assert!(b.wait().unwrap().success());
    let won = |label| {
        std::fs::read_to_string(path.join(label))
            .unwrap()
            .parse::<usize>()
            .unwrap()
    };
    assert_eq!(won("a") + won("b"), 1);
}

#[test]
#[ignore = "subprocess fixture for the atomic reservation test"]
fn reservation_worker() {
    let path = std::path::PathBuf::from(
        std::env::var_os("FLOWSTATE_NOTIFICATIONS_TEST_DATABASE").unwrap(),
    );
    let label = std::env::var_os("FLOWSTATE_NOTIFICATIONS_TEST_CHILD").unwrap();
    let stop = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !path.join("start").exists() {
        assert!(std::time::Instant::now() < stop);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let result = reminders::reserve(&path, moment("2027-02-12", 60), None).unwrap();
    std::fs::write(path.join(label), result.messages.len().to_string()).unwrap();
}
