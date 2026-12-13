use std::{fs, path::Path, sync::Barrier, thread};

use rusqlite::{Connection, Error, ErrorCode, params};
use tempfile::tempdir;

use super::{DatabaseError, connection, initialize, migrations::apply_migrations};

const FIRST_TWO: [&str; 2] = [
    include_str!("../../migrations/0001_initial.sql"),
    include_str!("../../migrations/0002_local_profile_state.sql"),
];

const TASK_ID: &str = "c50a16ca-5f23-4f66-9c31-e9538dd40af0";
const SECOND_PROFILE: &str = "46b2d42c-66dc-4e4b-ac5f-743481333732";
const ACCOUNT_ID: &str = "9ba1c4ef-b85d-4c75-85c1-a146712ed5eb";
const INSERT_TASK: &str = "INSERT INTO tasks
    (profile_id, id, title, subject, deadline, estimated_minutes)
    VALUES (?1, ?2, ?3, 'Математика', '2028-02-29', 60)";

fn database_file(data_dir: &Path) -> std::path::PathBuf {
    data_dir.join("storage").join("flowstate.sqlite3")
}

fn guest_id(connection: &Connection) -> String {
    connection
        .query_row("SELECT id FROM profiles", [], |row| row.get(0))
        .unwrap()
}

fn add_task(connection: &Connection, profile_id: &str, title: &str) {
    connection
        .execute(INSERT_TASK, params![profile_id, TASK_ID, title])
        .unwrap();
}

fn assert_constraint(error: Error) {
    assert_eq!(
        error.sqlite_error_code(),
        Some(ErrorCode::ConstraintViolation),
        "{error}"
    );
}

#[test]
fn creates_a_file_and_applies_the_initial_schema() {
    let directory = tempdir().unwrap();
    let data_dir = directory.path().join("app-data");
    assert!(!data_dir.exists());

    assert_eq!(initialize(&data_dir).unwrap(), 4);
    assert!(database_file(&data_dir).is_file());

    let database = connection::open(&data_dir).unwrap();
    let version: u32 = database
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 4);

    let mode: String = database
        .pragma_query_value(None, "journal_mode", |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "delete");
    let busy_timeout: u32 = database
        .pragma_query_value(None, "busy_timeout", |row| row.get(0))
        .unwrap();
    assert_eq!(busy_timeout, 5000);

    let guest = guest_id(&database);
    assert_eq!(guest.len(), 36);
    assert_eq!(guest.as_bytes()[14], b'4');
    assert!(b"89ab".contains(&guest.as_bytes()[19]));
    let defaults: bool = database
        .query_row(
            "SELECT monday_minutes = 180 AND tuesday_minutes = 180
                AND wednesday_minutes = 180 AND thursday_minutes = 180
                AND friday_minutes = 180 AND saturday_minutes = 180
                AND sunday_minutes = 180 FROM study_preferences WHERE profile_id = ?1",
            [&guest],
            |row| row.get(0),
        )
        .unwrap();
    assert!(defaults);

    let task_count: u32 = database
        .query_row("SELECT count(*) FROM tasks", [], |row| row.get(0))
        .unwrap();
    assert_eq!(task_count, 0);
}

#[test]
fn repeated_initialization_does_not_create_another_guest() {
    let directory = tempdir().unwrap();
    let path = directory.path();
    initialize(path).unwrap();
    let original_guest = guest_id(&connection::open(path).unwrap());

    assert_eq!(initialize(path).unwrap(), 4);
    let database = connection::open(path).unwrap();
    let profile_count: u32 = database
        .query_row("SELECT count(*) FROM profiles", [], |row| row.get(0))
        .unwrap();
    assert_eq!(profile_count, 1);
    assert_eq!(guest_id(&database), original_guest);
}

#[test]
fn reopens_tasks_and_preferences_after_linking_the_guest_account() {
    let directory = tempdir().unwrap();
    let path = directory.path();
    initialize(path).unwrap();
    let profile = {
        let database = connection::open(path).unwrap();
        let profile = guest_id(&database);
        add_task(&database, &profile, "Локальная задача");
        database
            .execute(
                "UPDATE study_preferences SET monday_minutes = 45 WHERE profile_id = ?1",
                [&profile],
            )
            .unwrap();
        database
            .execute(
                "UPDATE profiles SET supabase_user_id = ?1 WHERE id = ?2",
                params![ACCOUNT_ID, profile],
            )
            .unwrap();
        profile
    };

    assert_eq!(initialize(path).unwrap(), 4);
    let database = connection::open(path).unwrap();
    let saved: (String, String, String, u32) = database
        .query_row(
            "SELECT p.id, p.supabase_user_id, t.title, s.monday_minutes
             FROM tasks t JOIN profiles p ON p.id = t.profile_id
             JOIN study_preferences s ON s.profile_id = p.id WHERE t.id = ?1",
            [TASK_ID],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        saved,
        (profile, ACCOUNT_ID.into(), "Локальная задача".into(), 45)
    );
}

#[test]
fn rejects_invalid_task_fields_and_preferences() {
    let directory = tempdir().unwrap();
    initialize(directory.path()).unwrap();
    let database = connection::open(directory.path()).unwrap();
    let profile = guest_id(&database);
    add_task(&database, &profile, "Допустимый високосный дедлайн");

    for (column, value) in [
        ("title", "   "),
        ("subject", ""),
        ("id", "c50a16ca-5f23-4f66-9c31-e9538dd40afX"),
        ("deadline", "2027-02-29"),
        ("deadline", "2028-04-31"),
        ("deadline", "2028-02-29T00:00:00Z"),
        ("estimated_minutes", "0"),
        ("estimated_minutes", "2147483648"),
        ("estimated_minutes", "1.5"),
        ("priority", "urgent"),
        ("status", "finished"),
    ] {
        let update = format!("UPDATE tasks SET {column} = ?1 WHERE id = ?2");
        assert_constraint(database.execute(&update, [value, TASK_ID]).unwrap_err());
    }
    assert_constraint(
        database
            .execute("UPDATE tasks SET title = NULL", [])
            .unwrap_err(),
    );
    for minutes in [-1, 721] {
        assert_constraint(
            database
                .execute(
                    "UPDATE study_preferences SET sunday_minutes = ?1",
                    [minutes],
                )
                .unwrap_err(),
        );
    }
    assert_constraint(
        database
            .execute(INSERT_TASK, params![profile, TASK_ID, "Дубликат"])
            .unwrap_err(),
    );
}

#[test]
fn enforces_foreign_keys_for_each_connection() {
    let directory = tempdir().unwrap();
    initialize(directory.path()).unwrap();
    for _ in 0..2 {
        let database = connection::open(directory.path()).unwrap();
        assert_constraint(
            database
                .execute(
                    INSERT_TASK,
                    params![SECOND_PROFILE, TASK_ID, "Без владельца"],
                )
                .unwrap_err(),
        );
        assert_constraint(
            database
                .execute(
                    "INSERT INTO study_preferences (profile_id) VALUES (?1)",
                    [SECOND_PROFILE],
                )
                .unwrap_err(),
        );
        assert_constraint(database.execute("DELETE FROM profiles", []).unwrap_err());
    }
}

#[test]
fn scopes_the_same_task_uuid_to_each_profile() {
    let directory = tempdir().unwrap();
    initialize(directory.path()).unwrap();
    let database = connection::open(directory.path()).unwrap();
    let guest = guest_id(&database);
    database
        .execute("INSERT INTO profiles (id) VALUES (?1)", [SECOND_PROFILE])
        .unwrap();
    for (profile, title) in [(&*guest, "Гостевая"), (SECOND_PROFILE, "Второй профиль")]
    {
        add_task(&database, profile, title);
        let saved: String = database
            .query_row(
                "SELECT title FROM tasks WHERE profile_id = ?1 AND id = ?2",
                [profile, TASK_ID],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(saved, title);
    }
}

#[test]
fn a_failed_write_transaction_can_be_rolled_back() {
    let directory = tempdir().unwrap();
    initialize(directory.path()).unwrap();
    let mut database = connection::open(directory.path()).unwrap();
    let profile = guest_id(&database);
    {
        let transaction = database.transaction().unwrap();
        add_task(&transaction, &profile, "Будет откачена");
        assert_constraint(
            transaction
                .execute("UPDATE study_preferences SET sunday_minutes = -1", [])
                .unwrap_err(),
        );
        transaction.rollback().unwrap();
    }
    let task_count: u32 = database
        .query_row("SELECT count(*) FROM tasks", [], |row| row.get(0))
        .unwrap();
    assert_eq!(task_count, 0);
}

#[test]
fn a_failed_migration_rolls_back_all_pending_steps() {
    let directory = tempdir().unwrap();
    let mut database = connection::open(directory.path()).unwrap();
    apply_migrations(&mut database, &FIRST_TWO).unwrap();
    let profile = guest_id(&database);
    add_task(&database, &profile, "Исходная задача");

    let outcome = apply_migrations(
        &mut database,
        &[
            "",
            "",
            "CREATE TABLE staged (value TEXT);
             UPDATE tasks SET title = 'Изменение из миграции';",
            "CREATE TABLE another (value TEXT NOT NULL);
             INSERT INTO another VALUES (NULL);",
        ],
    );
    assert!(matches!(outcome, Err(DatabaseError::Migration(_))));

    let actual: (String, u32) = database
        .query_row(
            "SELECT title, (SELECT count(*) FROM sqlite_schema WHERE name IN ('staged', 'another'))
             FROM tasks",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(actual, ("Исходная задача".into(), 0));
    let version: u32 = database
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 2);
}

#[test]
fn successful_forward_migrations_keep_existing_rows() {
    let directory = tempdir().unwrap();
    let mut database = connection::open(directory.path()).unwrap();
    apply_migrations(&mut database, &FIRST_TWO).unwrap();
    let profile = guest_id(&database);
    add_task(&database, &profile, "Исходная задача");

    let migrations = [
        "",
        "",
        "ALTER TABLE tasks ADD COLUMN extra TEXT DEFAULT 'v2';",
    ];
    assert_eq!(apply_migrations(&mut database, &migrations).unwrap(), 3);
    assert_eq!(apply_migrations(&mut database, &migrations).unwrap(), 3);
    let stored: (String, String) = database
        .query_row("SELECT title, extra FROM tasks", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap();
    assert_eq!(stored, ("Исходная задача".into(), "v2".into()));
}

#[test]
fn refuses_a_newer_schema_without_modifying_the_file() {
    let directory = tempdir().unwrap();
    let path = directory.path();
    initialize(path).unwrap();
    {
        let database = connection::open(path).unwrap();
        add_task(&database, &guest_id(&database), "Существующая задача");
        database.pragma_update(None, "user_version", 5).unwrap();
    }
    let file = database_file(path);
    let original = fs::read(&file).unwrap();

    assert!(matches!(
        initialize(path),
        Err(DatabaseError::UnsupportedVersion {
            found: 5,
            supported: 4,
        })
    ));
    assert_eq!(fs::read(file).unwrap(), original);
}

#[test]
fn returns_an_error_when_sqlite_cannot_open_the_database() {
    let directory = tempdir().unwrap();
    let path = directory.path();
    let file = database_file(path);
    fs::create_dir_all(&file).unwrap();
    assert!(matches!(initialize(path), Err(DatabaseError::Open(_))));
    assert!(file.is_dir());
}

#[test]
fn refuses_an_unversioned_file_with_existing_tables() {
    let directory = tempdir().unwrap();
    let path = directory.path();
    {
        let database = connection::open(path).unwrap();
        database
            .execute_batch("CREATE TABLE unrelated (id INTEGER)")
            .unwrap();
    }
    let file = database_file(path);
    let original = fs::read(&file).unwrap();
    assert!(matches!(initialize(path), Err(DatabaseError::UnknownFile)));
    assert_eq!(fs::read(file).unwrap(), original);
}

#[test]
fn preserves_a_corrupted_file() {
    let directory = tempdir().unwrap();
    let path = directory.path();
    let file = database_file(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let corrupted = b"corrupted SQLite file";
    fs::write(&file, corrupted).unwrap();

    assert!(initialize(path).is_err());
    assert_eq!(fs::read(file).unwrap(), corrupted);
}

#[test]
fn concurrent_initialization_creates_only_one_guest() {
    let directory = tempdir().unwrap();
    let path = directory.path();
    let barrier = Barrier::new(2);
    thread::scope(|scope| {
        let other = scope.spawn(|| {
            barrier.wait();
            initialize(path).unwrap()
        });
        barrier.wait();
        assert_eq!(initialize(path).unwrap(), 4);
        assert_eq!(other.join().unwrap(), 4);
    });
    let count: u32 = connection::open(path)
        .unwrap()
        .query_row("SELECT count(*) FROM profiles", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn migrates_version_one_without_changing_guest_task_or_preferences() {
    let dir = tempdir().unwrap();
    let mut connection = connection::open(dir.path()).unwrap();
    apply_migrations(
        &mut connection,
        &[include_str!("../../migrations/0001_initial.sql")],
    )
    .unwrap();
    let guest = guest_id(&connection);
    add_task(&connection, &guest, "Существующая задача");
    connection
        .execute("UPDATE study_preferences SET monday_minutes = 75", [])
        .unwrap();
    let snapshot =
        |database: &Connection| {
            database.query_row(
            "SELECT tasks.profile_id, tasks.id, tasks.title, study_preferences.monday_minutes
             FROM tasks JOIN study_preferences USING (profile_id)",
            [],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?,
                      row.get::<_, String>(2)?, row.get::<_, i64>(3)?)),
        ).unwrap()
        };
    let before = snapshot(&connection);
    drop(connection);
    assert_eq!(initialize(dir.path()).unwrap(), 4);
    let connection = connection::open(dir.path()).unwrap();
    assert_eq!(snapshot(&connection), before);
    let state = crate::repositories::profiles::read(&connection).unwrap();
    assert_eq!(state.guest_id, guest);
    assert_eq!(state.active_id, state.guest_id);
    assert_eq!(state.revision, 0);
}

#[test]
fn migrates_version_two_with_profile_markers_and_outbox_seed() {
    let dir = tempdir().unwrap();
    let mut database = connection::open(dir.path()).unwrap();
    assert_eq!(apply_migrations(&mut database, &FIRST_TWO).unwrap(), 2);
    let guest = guest_id(&database);
    add_task(&database, &guest, "Existing guest task");
    database
        .execute("UPDATE study_preferences SET monday_minutes = 75", [])
        .unwrap();
    database
        .execute(
            "INSERT INTO profiles(id, supabase_user_id) VALUES (?1, ?2)",
            [SECOND_PROFILE, ACCOUNT_ID],
        )
        .unwrap();
    database
        .execute(
            "INSERT INTO study_preferences (profile_id) VALUES (?1)",
            [SECOND_PROFILE],
        )
        .unwrap();
    add_task(&database, SECOND_PROFILE, "Existing account task");
    database
        .execute(
            "UPDATE local_profile_state SET active_profile_id = ?1, revision = 8,
          auth_origin = 'https://test.example', restoration_user = ?2, restoration_ticket = ?3",
            [SECOND_PROFILE, ACCOUNT_ID, TASK_ID],
        )
        .unwrap();
    drop(database);

    assert_eq!(initialize(dir.path()).unwrap(), 4);
    let context = crate::repositories::profiles::context(dir.path()).unwrap();
    assert_eq!(context.profile.guest_id, guest);
    assert_eq!(context.profile.active_id, SECOND_PROFILE);
    assert_eq!(context.profile.revision, 8);
    assert_eq!(context.saved, Some((TASK_ID.into(), ACCOUNT_ID.into())));
    let database = connection::open(dir.path()).unwrap();
    let queued: (i64, i64, i64) = database
        .query_row(
            "SELECT count(*), count(DISTINCT operation_id),
         sum(entity_kind = 'preferences' AND json_extract(desired, '$.monday') = 75)
         FROM sync_outbox",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(queued, (3, 3, 1));
    let device: String = database
        .query_row("SELECT id FROM sync_device", [], |row| row.get(0))
        .unwrap();
    assert_eq!(uuid::Uuid::parse_str(&device).unwrap().get_version_num(), 4);
    assert_eq!(initialize(dir.path()).unwrap(), 4);
    let reopened: String = database
        .query_row("SELECT id FROM sync_device", [], |row| row.get(0))
        .unwrap();
    assert_eq!(device, reopened);
    assert_eq!(
        database
            .query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    assert_eq!(
        database
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap(),
        0
    );
}

#[test]
fn notification_migration_preserves_version_three_and_validates_profile_settings() {
    use crate::notifications::settings::{self, Settings};

    let dir = tempdir().unwrap();
    let mut database = connection::open(dir.path()).unwrap();
    let third = include_str!("../../migrations/0003_sync_state.sql");
    apply_migrations(&mut database, &[FIRST_TWO[0], FIRST_TWO[1], third]).unwrap();
    let guest = guest_id(&database);
    add_task(&database, &guest, "Existing data");
    database
        .execute(
            "INSERT INTO sync_outbox(operation_id,profile_id,entity_kind,entity_id,desired)
         VALUES ('pending-operation', ?1, 'task', ?2, '{}')",
            [&guest, TASK_ID],
        )
        .unwrap();
    database
        .execute(
            "INSERT INTO sync_profiles(profile_id,cursor,enabled) VALUES (?1,47,1)",
            [&guest],
        )
        .unwrap();
    database.execute(
        "INSERT INTO sync_conflicts(profile_id,entity_kind,entity_id,conflict_id,kind,base_snapshot,local_snapshot)
         VALUES (?1,'task',?2,'conflict','changed','null','{}')", [&guest,TASK_ID],
    ).unwrap();
    drop(database);

    assert_eq!(initialize(dir.path()).unwrap(), 4);
    let database = connection::open(dir.path()).unwrap();
    for (table, count) in [("tasks", 1), ("sync_outbox", 1), ("sync_conflicts", 1)] {
        assert_eq!(
            database
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            count
        );
    }
    assert_eq!(
        database
            .query_row("SELECT cursor FROM sync_profiles", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        47
    );
    assert_eq!(settings::load(dir.path(), 0).unwrap(), Settings::default());
    let pref = Settings {
        enabled: true,
        lead_days: 7,
        daily_time: "23:59".into(),
        ..Settings::default()
    };
    settings::save(dir.path(), 0, pref.clone()).unwrap();
    assert_eq!(settings::load(dir.path(), 0).unwrap(), pref);
    let invalid = Settings {
        daily_time: "24:00".into(),
        ..pref
    };
    assert!(settings::save(dir.path(), 0, invalid).is_err());
    crate::repositories::profiles::activate_login(
        dir.path(),
        "https://example.test",
        ACCOUNT_ID,
        None,
    )
    .unwrap();
    crate::repositories::profiles::choose_account(
        dir.path(),
        "https://example.test",
        ACCOUNT_ID,
        false,
    )
    .unwrap();
    let active = crate::repositories::profiles::context(dir.path())
        .unwrap()
        .profile;
    assert!(!settings::load(dir.path(), active.revision).unwrap().enabled);
    assert!(settings::load(dir.path(), 0).is_err());
    assert_eq!(
        database
            .query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    assert_eq!(
        database
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
                .get::<_, i64>(
                0
            ))
            .unwrap(),
        0
    );
}

const FULL_TASK_TITLE: &str = "Uncommitted task";

#[test]
fn full_database_rolls_back_task_outbox_and_notification_revision() {
    use crate::{
        domain::task::{CreateTaskInput, TaskPriority, TaskStatus},
        repositories::tasks::{RepositoryError, TaskRepository},
    };

    let directory = tempdir().unwrap();
    initialize(directory.path()).unwrap();
    let mut database = connection::open(directory.path()).unwrap();
    let profile = guest_id(&database);
    add_task(&database, &profile, "Existing task");
    database
        .execute_batch(
            "CREATE TABLE pressure (value BLOB);
             CREATE TRIGGER outbox_pressure AFTER INSERT ON sync_outbox BEGIN
                 INSERT INTO pressure VALUES (zeroblob(1048576));
             END;",
        )
        .unwrap();
    let pages = database
        .pragma_query_value(None, "page_count", |row| row.get::<_, u32>(0))
        .unwrap();
    database
        .pragma_update(None, "max_page_count", pages)
        .unwrap();

    let transaction = database.transaction().unwrap();
    let failed = TaskRepository::for_profile(&transaction, profile).create(CreateTaskInput {
        title: FULL_TASK_TITLE.into(),
        subject: "QA".into(),
        deadline: "2028-02-29".into(),
        estimated_minutes: 60,
        priority: TaskPriority::Medium,
        status: TaskStatus::Pending,
    });
    let Err(RepositoryError::Storage(error)) = failed else {
        panic!("outbox write should fail with a storage error");
    };
    assert_eq!(error.sqlite_error_code(), Some(ErrorCode::DiskFull));
    drop(transaction);
    drop(database);

    assert_eq!(initialize(directory.path()).unwrap(), 4);
    let database = connection::open(directory.path()).unwrap();
    let preserved: (String, i64, i64) = database
        .query_row(
            "SELECT (SELECT group_concat(title) FROM tasks),
                    (SELECT count(*) FROM sync_outbox),
                    (SELECT revision FROM notification_inputs)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(preserved, ("Existing task".into(), 0, 1));
    assert_integrity(&database);
}

#[test]
fn database_recovers_after_a_process_exits_during_a_write() {
    let directory = tempdir().unwrap();
    initialize(directory.path()).unwrap();
    let database = connection::open(directory.path()).unwrap();
    let profile = guest_id(&database);
    add_task(&database, &profile, "Existing task");
    database
        .execute_batch("CREATE TABLE pressure (value BLOB)")
        .unwrap();
    drop(database);

    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "database::tests::abrupt_database_writer",
            "--ignored",
        ])
        .env("FLOWSTATE_ABRUPT_TEST_DATABASE", directory.path())
        .output()
        .unwrap();
    assert_eq!(child.status.code(), Some(42), "{child:?}");
    assert!(
        database_file(directory.path())
            .with_extension("sqlite3-journal")
            .is_file()
    );

    assert_eq!(initialize(directory.path()).unwrap(), 4);
    let database = connection::open(directory.path()).unwrap();
    let preserved: (String, i64, i64) = database
        .query_row(
            "SELECT (SELECT title FROM tasks WHERE id = ?1),
                    (SELECT count(*) FROM pressure),
                    (SELECT revision FROM notification_inputs)",
            [TASK_ID],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(preserved, ("Existing task".into(), 0, 1));
    assert_integrity(&database);
}

#[test]
#[ignore = "subprocess fixture for the crash recovery test"]
fn abrupt_database_writer() {
    let Some(path) = std::env::var_os("FLOWSTATE_ABRUPT_TEST_DATABASE") else {
        return;
    };
    let mut database = connection::open_existing(Path::new(&path)).unwrap();
    database.pragma_update(None, "cache_size", 4).unwrap();
    let transaction = database.transaction().unwrap();
    transaction
        .execute(
            "UPDATE tasks SET title = ?1 WHERE id = ?2",
            [FULL_TASK_TITLE, TASK_ID],
        )
        .unwrap();
    // Force dirty pages to spill before abruptly exiting, bypassing Rust destructors.
    transaction
        .execute("INSERT INTO pressure VALUES (zeroblob(1048576))", [])
        .unwrap();
    std::process::exit(42);
}

fn assert_integrity(database: &Connection) {
    assert_eq!(
        database
            .pragma_query_value(None, "integrity_check", |row| row.get::<_, String>(0))
            .unwrap(),
        "ok",
    );
    assert_eq!(
        database
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap(),
        0,
    );
}
