use crate::database;
use std::{path::Path, sync::Barrier, thread};

use tempfile::{TempDir, tempdir};

use super::*;

const SECOND_PROFILE: &str = "46b2d42c-66dc-4e4b-ac5f-743481333732";

fn fixture() -> TempDir {
    let dir = tempdir().unwrap();
    database::initialize(dir.path()).unwrap();
    dir
}

fn input(title: &str, deadline: &str) -> CreateTaskInput {
    CreateTaskInput {
        title: title.into(),
        subject: "Математика".into(),
        deadline: deadline.into(),
        estimated_minutes: 60,
        priority: TaskPriority::Medium,
        status: TaskStatus::Pending,
    }
}

fn create(path: &Path, title: &str, deadline: &str) -> Task {
    with_active_repository(path, TransactionBehavior::Immediate, 0, |repo| {
        repo.create(input(title, deadline))
    })
    .unwrap()
}

fn list(path: &Path) -> Vec<Task> {
    with_active_repository(path, TransactionBehavior::Deferred, 0, |repo| repo.list()).unwrap()
}

#[test]
fn empty_list_and_persisted_tasks_with_unique_v4_ids() {
    let dir = fixture();
    let path = dir.path();
    assert!(list(path).is_empty());
    let first = create(path, "  Первое  ", "2028-02-29");
    let second = create(path, "Второе", "2028-02-29");
    assert_ne!(first.id, second.id);
    let id = Uuid::try_parse(&first.id).unwrap();
    assert_eq!(id.get_version_num(), 4);
    assert_eq!(Uuid::try_parse(&second.id).unwrap().get_version_num(), 4);
    assert_eq!(first.title, "Первое");
    assert_eq!(first.created_at, first.updated_at);

    assert_eq!(database::initialize(path).unwrap(), 3);
    let reopened =
        with_active_repository(path, TransactionBehavior::Deferred, 0, |repo| repo.get(id))
            .unwrap();
    assert_eq!(reopened.title, first.title);
    assert_eq!(reopened.profile_id, first.profile_id);
    assert_eq!(reopened.deadline, "2028-02-29");
    assert_eq!(list(path).len(), 2);
}

#[test]
fn lists_tasks_by_deadline_then_creation_then_uuid() {
    let dir = fixture();
    let path = dir.path();
    let later = create(path, "Позже", "2029-01-02");
    let first = create(path, "Первое", "2029-01-01");
    let second = create(path, "Второе", "2029-01-01");
    let third = create(path, "Третье", "2029-01-01");
    let connection = database::open_existing(path).unwrap();
    connection
        .execute(
            "UPDATE tasks SET created_at=100 WHERE id IN (?1,?2)",
            [&second.id, &third.id],
        )
        .unwrap();
    connection
        .execute("UPDATE tasks SET created_at=101 WHERE id=?1", [&first.id])
        .unwrap();
    let mut ids = [second.id, third.id];
    ids.sort();
    assert_eq!(
        list(path)
            .into_iter()
            .map(|task| task.id)
            .collect::<Vec<_>>(),
        [ids[0].clone(), ids[1].clone(), first.id, later.id],
    );
}

#[test]
fn updates_all_fields_then_preserves_omitted_and_immutable_values() {
    let dir = fixture();
    let path = dir.path();
    let original = create(path, "Старое", "2025-01-01");
    let id = Uuid::try_parse(&original.id).unwrap();
    let updated = with_active_repository(path, TransactionBehavior::Immediate, 0, |repo| {
        repo.update(
            id,
            UpdateTaskInput {
                title: Some(" Новое ".into()),
                subject: Some(" Физика ".into()),
                deadline: Some("2028-02-29".into()),
                estimated_minutes: Some(i32::MAX),
                priority: Some(TaskPriority::High),
                status: Some(TaskStatus::InProgress),
            },
        )
    })
    .unwrap();
    assert_eq!(updated.title, "Новое");
    assert_eq!(updated.subject, "Физика");
    assert_eq!(updated.deadline, "2028-02-29");
    assert_eq!(updated.estimated_minutes, i32::MAX);
    assert_eq!(updated.priority, TaskPriority::High);
    assert_eq!(updated.status, TaskStatus::InProgress);
    assert_eq!(updated.id, original.id);
    assert_eq!(updated.profile_id, original.profile_id);
    assert_eq!(updated.created_at, original.created_at);
    assert!(updated.updated_at > original.updated_at);

    let patched = with_active_repository(path, TransactionBehavior::Immediate, 0, |repo| {
        repo.update(
            id,
            UpdateTaskInput {
                status: Some(TaskStatus::Completed),
                ..Default::default()
            },
        )
    })
    .unwrap();
    assert_eq!(patched.status, TaskStatus::Completed);
    assert_eq!(patched.title, updated.title);
    assert_eq!(patched.subject, updated.subject);
    assert_eq!(patched.deadline, updated.deadline);
    assert_eq!(patched.estimated_minutes, updated.estimated_minutes);
    assert_eq!(patched.priority, updated.priority);
    assert_eq!(patched.created_at, updated.created_at);
    assert!(patched.updated_at > updated.updated_at);
}

#[test]
fn deletes_only_the_requested_task_and_reports_missing_rows() {
    let dir = fixture();
    let path = dir.path();
    let first = create(path, "Удаляемая", "2028-02-29");
    let kept = create(path, "Остаётся", "2028-03-01");
    let id = Uuid::try_parse(&first.id).unwrap();
    assert_eq!(
        with_active_repository(path, TransactionBehavior::Immediate, 0, |repo| repo
            .delete(id))
        .unwrap(),
        first.id
    );
    for failure in [
        with_active_repository(path, TransactionBehavior::Deferred, 0, |repo| repo.get(id))
            .unwrap_err(),
        with_active_repository(path, TransactionBehavior::Immediate, 0, |repo| {
            repo.delete(id)
        })
        .unwrap_err(),
        with_active_repository(path, TransactionBehavior::Immediate, 0, |repo| {
            repo.update(
                id,
                UpdateTaskInput {
                    title: Some("Нет".into()),
                    ..Default::default()
                },
            )
        })
        .unwrap_err(),
    ] {
        assert!(matches!(failure, RepositoryError::TaskNotFound));
    }
    assert_eq!(list(path)[0].id, kept.id);
}

#[test]
fn sql_metacharacters_round_trip_as_task_text() {
    let dir = fixture();
    let text = "Задание '); DROP TABLE tasks; --";
    let created = create(dir.path(), text, "2028-02-29");
    let listed = list(dir.path());
    assert_eq!(created.title, text);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].title, text);
}

#[test]
fn scopes_reads_updates_and_deletes_to_a_trusted_profile() {
    let dir = fixture();
    let first = create(dir.path(), "Задача гостя", "2028-02-29");
    let id = Uuid::try_parse(&first.id).unwrap();
    let mut connection = database::open_existing(dir.path()).unwrap();
    let tx = connection.transaction().unwrap();
    tx.execute("INSERT INTO profiles (id) VALUES (?1)", [SECOND_PROFILE])
        .unwrap();
    let original = TaskRepository {
        connection: &tx,
        profile_id: first.profile_id,
    };
    let other = TaskRepository {
        connection: &tx,
        profile_id: SECOND_PROFILE.into(),
    };
    let second = other.create(input("Вторая задача", "2028-03-01")).unwrap();
    assert_eq!(original.list().unwrap()[0].id, first.id);
    assert_eq!(other.list().unwrap()[0].id, second.id);
    assert!(matches!(other.get(id), Err(RepositoryError::TaskNotFound)));
    assert!(matches!(
        other.update(
            id,
            UpdateTaskInput {
                title: Some("Чужая".into()),
                ..Default::default()
            }
        ),
        Err(RepositoryError::TaskNotFound)
    ));
    assert!(matches!(
        other.delete(id),
        Err(RepositoryError::TaskNotFound)
    ));
    assert_eq!(original.get(id).unwrap().title, "Задача гостя");
    tx.commit().unwrap();
}

#[test]
fn resolves_explicit_profile_with_multiple_rows_and_rejects_missing_state() {
    let dir = fixture();
    let path = dir.path();
    let connection = database::open_existing(path).unwrap();
    connection
        .execute("INSERT INTO profiles (id) VALUES (?1)", [SECOND_PROFILE])
        .unwrap();
    assert!(list(path).is_empty());
    connection
        .execute("DELETE FROM local_profile_state", [])
        .unwrap();
    assert!(matches!(
        with_active_repository(path, TransactionBehavior::Deferred, 0, |repo| repo.list()),
        Err(RepositoryError::ProfileUnavailable)
    ));
}

#[test]
fn refuses_missing_or_incompatible_database_files() {
    let dir = tempdir().unwrap();
    let path = dir.path();
    assert!(matches!(
        with_active_repository(path, TransactionBehavior::Deferred, 0, |repo| repo.list()),
        Err(RepositoryError::DatabaseUnavailable(_))
    ));
    assert!(!path.join("storage").exists());

    database::initialize(path).unwrap();
    let connection = database::open_existing(path).unwrap();
    connection.pragma_update(None, "application_id", 0).unwrap();
    assert!(matches!(
        with_active_repository(path, TransactionBehavior::Deferred, 0, |repo| repo.list()),
        Err(RepositoryError::DatabaseUnavailable(
            DatabaseError::UnknownFile
        ))
    ));
}

#[test]
fn rolls_back_failed_repository_operations() {
    let dir = fixture();
    assert!(matches!(
        with_active_repository(dir.path(), TransactionBehavior::Immediate, 0, |repo| {
            repo.create(input("Будет отменена", "2028-02-29"))?;
            repo.create(input(" ", "2028-02-29"))
        }),
        Err(RepositoryError::Validation(ValidationError("title")))
    ));
    assert!(list(dir.path()).is_empty());
}

#[test]
fn concurrent_disjoint_patches_preserve_both_fields() {
    let dir = fixture();
    let path = dir.path();
    let task = create(path, "Исходная", "2028-02-29");
    let id = Uuid::try_parse(&task.id).unwrap();
    let barrier = Barrier::new(2);
    thread::scope(|scope| {
        let other = scope.spawn(|| {
            barrier.wait();
            with_active_repository(path, TransactionBehavior::Immediate, 0, |repo| {
                repo.update(
                    id,
                    UpdateTaskInput {
                        subject: Some("Физика".into()),
                        ..Default::default()
                    },
                )
            })
            .unwrap()
        });
        barrier.wait();
        with_active_repository(path, TransactionBehavior::Immediate, 0, |repo| {
            repo.update(
                id,
                UpdateTaskInput {
                    title: Some("Новая".into()),
                    ..Default::default()
                },
            )
        })
        .unwrap();
        other.join().unwrap();
    });
    let updated =
        with_active_repository(path, TransactionBehavior::Deferred, 0, |repo| repo.get(id))
            .unwrap();
    assert_eq!(updated.title, "Новая");
    assert_eq!(updated.subject, "Физика");
}

#[test]
fn outbox_preserves_inflight_request_and_coalesces_later_edits_across_reopen() {
    let dir = fixture();
    let task = create(dir.path(), "Исходная", "2028-02-29");
    let id = Uuid::parse_str(&task.id).unwrap();
    let connection = database::open_existing(dir.path()).unwrap();
    let first: String = connection
        .query_row(
            "UPDATE sync_outbox SET state = 'sending' RETURNING operation_id",
            [],
            |row| row.get(0),
        )
        .unwrap();
    drop(connection);
    with_active_repository(dir.path(), TransactionBehavior::Immediate, 0, |repo| {
        repo.update(
            id,
            UpdateTaskInput {
                title: Some("Изменение".into()),
                ..Default::default()
            },
        )?;
        repo.delete(id)
    })
    .unwrap();

    let connection = database::open_existing(dir.path()).unwrap();
    let frozen: (String, String) = connection.query_row(
        "SELECT operation_id, json_extract(desired, '$.title') FROM sync_outbox WHERE state = 'sending'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    ).unwrap();
    assert_eq!(frozen, (first, "Исходная".into()));
    let tail: (String, String) = connection.query_row(
        "SELECT desired, json_extract(base_snapshot, '$.title') FROM sync_outbox WHERE state = 'pending'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    ).unwrap();
    assert_eq!(tail, ("null".into(), "Исходная".into()));
    assert!(list(dir.path()).is_empty());
}

#[test]
fn failure_to_record_outbox_rolls_back_the_task_write() {
    let dir = fixture();
    database::open_existing(dir.path())
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER fail_outbox BEFORE INSERT ON sync_outbox
         BEGIN SELECT raise(ABORT, 'outbox write failed'); END;",
        )
        .unwrap();
    let result = with_active_repository(dir.path(), TransactionBehavior::Immediate, 0, |repo| {
        repo.create(input("Локальная задача", "2029-01-02"))
    });
    assert!(result.is_err());
    assert!(list(dir.path()).is_empty());
}
