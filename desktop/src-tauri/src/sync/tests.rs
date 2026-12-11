use std::path::Path;

use rusqlite::TransactionBehavior;
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};
use uuid::Uuid;

use crate::{
    database,
    domain::task::{CreateTaskInput, Task, TaskPriority, TaskStatus, UpdateTaskInput},
    repositories::{
        profiles,
        study_preferences::{self, StudyPreferences},
        tasks::with_active_repository,
    },
};

use super::{
    SyncError, Worker,
    protocol::{Change, Kind, Page, PushResult},
    store::{self, Decision, Scope},
};

const ACCOUNT_A: &str = "11111111-1111-4111-8111-111111111111";
const ACCOUNT_B: &str = "22222222-2222-4222-8222-222222222222";
const ORIGIN: &str = "https://sync.example.test";

fn fixture() -> (TempDir, Scope) {
    let dir = tempdir().unwrap();
    database::initialize(dir.path()).unwrap();
    profiles::activate_login(dir.path(), ORIGIN, ACCOUNT_A, None).unwrap();
    profiles::choose_account(dir.path(), ORIGIN, ACCOUNT_A, false).unwrap();
    let revision = store::active(dir.path(), None).unwrap().profile.revision;
    store::set_enabled(dir.path(), revision, true).unwrap();
    let scope = store::active(dir.path(), None).unwrap().scope().unwrap();
    (dir, scope)
}

fn create(path: &Path, revision: i64, title: &str) -> Task {
    with_active_repository(
        path,
        TransactionBehavior::Immediate,
        revision,
        |repository| {
            repository.create(CreateTaskInput {
                title: title.into(),
                subject: "Математика".into(),
                deadline: "9999-12-31".into(),
                estimated_minutes: i32::MAX,
                priority: TaskPriority::High,
                status: TaskStatus::Pending,
            })
        },
    )
    .unwrap()
}

fn tasks(path: &Path, revision: i64) -> Vec<Task> {
    with_active_repository(
        path,
        TransactionBehavior::Deferred,
        revision,
        |repository| repository.list(),
    )
    .unwrap()
}

fn edit(path: &Path, revision: i64, id: &str, title: &str) {
    with_active_repository(
        path,
        TransactionBehavior::Immediate,
        revision,
        |repository| {
            repository.update(
                Uuid::parse_str(id).unwrap(),
                UpdateTaskInput {
                    title: Some(title.into()),
                    ..Default::default()
                },
            )
        },
    )
    .unwrap();
}

fn task_data(title: &str) -> Value {
    json!({"title":title,"subject":"Математика","deadline":"9999-12-31",
           "estimatedMinutes":2147483647,"priority":"Высокий","status":"pending"})
}

fn change(id: &str, version: i64, data: Value) -> Change {
    Change {
        version,
        kind: Kind::Task,
        entity_id: id.into(),
        data,
        incompatible: false,
        created_at: Some(1_000),
        changed_at: 2_000 + version,
    }
}

fn page(highwater: i64, cursor: i64, changes: &[Change]) -> Page {
    serde_json::from_value(json!({"protocol":1,"outcome":"ok","highwater":highwater,"cursor":cursor,"changes":changes})).unwrap()
}

fn applied(change: &Change) -> PushResult {
    serde_json::from_value(json!({"protocol":1,"outcome":"applied","change":change})).unwrap()
}

#[test]
fn paged_pull_updates_actual_tasks_and_keeps_unrelated_local_intents() {
    let (dir, scope) = fixture();
    let path = dir.path();
    let revision = scope.profile.revision;
    let local = create(path, revision, "Офлайн");
    let inbound = Uuid::new_v4().to_string();
    assert_eq!(
        store::save_page(
            path,
            &scope,
            0,
            page(2, 1, &[change(&inbound, 1, task_data("Облачная"))])
        ),
        Ok((1, false)),
    );
    let snapshot = store::active(path, None).unwrap();
    assert_eq!(snapshot.cursor, 1);
    assert!(snapshot.status.pull_pending);
    assert_eq!(snapshot.status.pending, 1);
    assert_eq!(tasks(path, revision).len(), 2);
    let version = || {
        database::open_existing(path)
            .unwrap()
            .query_row(
                "SELECT revision FROM notification_inputs WHERE profile_id = ?1",
                [&scope.profile.id],
                |row| row.get::<_, i64>(0),
            )
            .unwrap()
    };
    let after_pull = version();
    assert!(after_pull > 1);

    let deletion = change(&inbound, 2, Value::Null);
    assert_eq!(
        store::save_page(path, &scope, 1, page(2, 2, &[deletion])),
        Ok((2, true))
    );
    assert_eq!(tasks(path, revision)[0].id, local.id);
    assert!(version() > after_pull);
    assert_eq!(
        store::freeze_next(path, &scope).unwrap().unwrap().entity_id,
        local.id
    );
}

#[test]
fn retries_the_frozen_envelope_after_lost_ack_and_rebases_a_newer_edit() {
    let (dir, scope) = fixture();
    let path = dir.path();
    let revision = scope.profile.revision;
    let local = create(path, revision, "Первое");
    let frozen = store::freeze_next(path, &scope).unwrap().unwrap();
    edit(path, revision, &local.id, "Правка после отправки");
    let acknowledged = change(&local.id, 1, frozen.data.clone());
    store::save_page(
        path,
        &scope,
        0,
        page(1, 1, std::slice::from_ref(&acknowledged)),
    )
    .unwrap();
    assert_eq!(tasks(path, revision)[0].title, "Правка после отправки");

    let retry = store::freeze_next(path, &scope).unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(&retry).unwrap(),
        serde_json::to_value(&frozen).unwrap()
    );
    store::finish_push(path, &scope, &retry, applied(&acknowledged)).unwrap();
    let follow_up = store::freeze_next(path, &scope).unwrap().unwrap();
    assert_ne!(follow_up.operation_id, frozen.operation_id);
    assert_eq!(follow_up.base_version, 1);
    assert_eq!(follow_up.data["title"], "Правка после отправки");
    assert_eq!(store::active(path, None).unwrap().status.pending, 1);
}

#[test]
fn independent_task_fields_merge_and_same_field_edits_keep_both_versions() {
    let (dir, scope) = fixture();
    let path = dir.path();
    let revision = scope.profile.revision;
    let id = Uuid::new_v4().to_string();
    let mut remote = task_data("Исходная");
    store::save_page(
        path,
        &scope,
        0,
        page(1, 1, &[change(&id, 1, remote.clone())]),
    )
    .unwrap();
    edit(path, revision, &id, "Локальный заголовок");
    remote["subject"] = json!("История");
    store::save_page(
        path,
        &scope,
        1,
        page(2, 2, &[change(&id, 2, remote.clone())]),
    )
    .unwrap();
    let list = tasks(path, revision);
    assert_eq!(list[0].title, "Локальный заголовок");
    assert_eq!(list[0].subject, "История");

    remote["title"] = json!("Облачный заголовок");
    store::save_page(path, &scope, 2, page(3, 3, &[change(&id, 3, remote)])).unwrap();
    assert!(store::freeze_next(path, &scope).unwrap().is_none());
    let saved = serde_json::to_value(store::conflicts(path, revision).unwrap()).unwrap();
    assert_eq!(saved[0]["local"]["title"], "Локальный заголовок");
    assert_eq!(saved[0]["cloud"]["title"], "Облачный заголовок");
    let conflict_id = Uuid::parse_str(saved[0]["id"].as_str().unwrap()).unwrap();
    store::resolve(path, revision, conflict_id, Decision::Cloud).unwrap();
    assert_eq!(tasks(path, revision)[0].title, "Облачный заголовок");
    assert_eq!(
        store::resolve(path, revision, conflict_id, Decision::Cloud),
        Err(SyncError::ConflictChanged)
    );
}

#[test]
fn editing_a_deleted_task_creates_a_conflict_and_copy_has_a_new_uuid() {
    let (dir, scope) = fixture();
    let path = dir.path();
    let revision = scope.profile.revision;
    let id = Uuid::new_v4().to_string();
    store::save_page(
        path,
        &scope,
        0,
        page(1, 1, &[change(&id, 1, task_data("Исходная"))]),
    )
    .unwrap();
    edit(path, revision, &id, "Внесённая офлайн правка");
    store::save_page(path, &scope, 1, page(2, 2, &[change(&id, 2, Value::Null)])).unwrap();
    let saved = serde_json::to_value(store::conflicts(path, revision).unwrap()).unwrap();
    assert_eq!(saved[0]["reason"], "deleted");
    assert_eq!(saved[0]["cloudAvailable"], true);
    assert_eq!(saved[0]["cloud"], Value::Null);
    let conflict = Uuid::parse_str(saved[0]["id"].as_str().unwrap()).unwrap();
    store::resolve(path, revision, conflict, Decision::Local).unwrap();
    let list = tasks(path, revision);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].title, "Внесённая офлайн правка");
    assert_ne!(list[0].id, id);
    let operation = store::freeze_next(path, &scope).unwrap().unwrap();
    assert_eq!(operation.entity_id, list[0].id);
    assert_eq!(operation.base_version, 0);
}

#[test]
fn changing_same_preference_day_creates_an_explicit_conflict() {
    let (dir, scope) = fixture();
    let path = dir.path();
    let revision = scope.profile.revision;
    let mut week = json!(StudyPreferences::defaults());
    let preference = |version, data| Change {
        version,
        kind: Kind::Preferences,
        entity_id: "weekly".into(),
        data,
        incompatible: false,
        created_at: None,
        changed_at: 3000,
    };
    store::save_page(path, &scope, 0, page(1, 1, &[preference(1, week.clone())])).unwrap();
    week["monday"] = json!(25);
    study_preferences::save(
        path,
        revision,
        serde_json::from_value(week.clone()).unwrap(),
    )
    .unwrap();
    week["monday"] = json!(100);
    store::save_page(path, &scope, 1, page(2, 2, &[preference(2, week)])).unwrap();
    let saved = serde_json::to_value(store::conflicts(path, revision).unwrap()).unwrap();
    assert_eq!(saved[0]["local"]["monday"], 25);
    assert_eq!(saved[0]["cloud"]["monday"], 100);
    assert_eq!(
        json!(study_preferences::load(path, revision).unwrap())["monday"],
        25
    );
}

#[test]
fn invalid_or_rolled_back_pages_do_not_advance_the_cursor() {
    let (dir, scope) = fixture();
    let path = dir.path();
    let id = Uuid::new_v4().to_string();
    let two = Uuid::new_v4().to_string();
    assert_eq!(
        store::save_page(
            path,
            &scope,
            0,
            page(2, 2, &[change(&id, 2, task_data("Пропуск"))])
        ),
        Err(SyncError::Protocol)
    );
    let invalid = serde_json::from_value(json!({"protocol":1,"outcome":"ok"})).unwrap();
    assert_eq!(
        store::save_page(path, &scope, 0, invalid),
        Err(SyncError::Protocol)
    );
    let incompatible = serde_json::from_value(json!({"protocol":2,"outcome":"ok"})).unwrap();
    assert_eq!(
        store::save_page(path, &scope, 0, incompatible),
        Err(SyncError::Incompatible)
    );

    database::open_existing(path)
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER block_one BEFORE INSERT ON tasks WHEN NEW.title = 'Отказ'
         BEGIN SELECT raise(ABORT, 'fixture write denied'); END;",
        )
        .unwrap();
    let batch = page(
        2,
        2,
        &[
            change(&id, 1, task_data("Сохранить")),
            change(&two, 2, task_data("Отказ")),
        ],
    );
    assert_eq!(
        store::save_page(path, &scope, 0, batch),
        Err(SyncError::LocalStorage)
    );
    assert_eq!(store::active(path, None).unwrap().cursor, 0);
    assert!(tasks(path, scope.profile.revision).is_empty());
}

#[test]
fn disable_reenable_and_profile_switch_reject_old_responses_without_losing_queue() {
    let (dir, scope) = fixture();
    let path = dir.path();
    let revision = scope.profile.revision;
    let local = create(path, revision, "Очередь A");
    let operation = store::freeze_next(path, &scope).unwrap().unwrap();
    store::set_enabled(path, revision, false).unwrap();
    store::set_enabled(path, revision, true).unwrap();
    let receipt = change(&local.id, 1, operation.data.clone());
    assert_eq!(
        store::finish_push(path, &scope, &operation, applied(&receipt)),
        Err(SyncError::ProfileChanged)
    );
    let next = store::active(path, None).unwrap().scope().unwrap();

    profiles::sign_out(path).unwrap();
    profiles::activate_login(path, ORIGIN, ACCOUNT_B, None).unwrap();
    profiles::choose_account(path, ORIGIN, ACCOUNT_B, false).unwrap();
    assert_eq!(
        store::finish_push(path, &next, &operation, applied(&receipt)),
        Err(SyncError::ProfileChanged)
    );
    let active = store::active(path, None).unwrap();
    assert_eq!(active.status.pending, 0);
    assert!(tasks(path, active.profile.revision).is_empty());
    assert_eq!(
        Worker::default().status(path, revision).err(),
        Some(SyncError::ProfileChanged)
    );

    profiles::activate_login(path, ORIGIN, ACCOUNT_A, None).unwrap();
    let signed_back_in = store::active(path, None).unwrap();
    assert_eq!(signed_back_in.status.pending, 1);
    let retry = store::freeze_next(path, &signed_back_in.scope().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(retry.operation_id, operation.operation_id);
}

#[path = "live_test.rs"]
mod live;

#[test]
fn legacy_history_follows_a_later_tombstone_unless_a_local_edit_needs_review() {
    let (dir, scope) = fixture();
    let path = dir.path();
    let revision = scope.profile.revision;
    let clean = Uuid::new_v4().to_string();
    let edited = Uuid::new_v4().to_string();
    store::save_page(
        path,
        &scope,
        0,
        page(
            2,
            2,
            &[
                change(&clean, 1, task_data("Архив")),
                change(&edited, 2, task_data("Рабочая")),
            ],
        ),
    )
    .unwrap();
    let legacy = |id, version| Change {
        incompatible: true,
        ..change(id, version, Value::Null)
    };
    store::save_page(
        path,
        &scope,
        2,
        page(4, 4, &[legacy(&clean, 3), legacy(&edited, 4)]),
    )
    .unwrap();
    assert_eq!(store::conflicts(path, revision).unwrap().len(), 2);
    edit(path, revision, &edited, "Моя сохранённая правка");
    store::save_page(
        path,
        &scope,
        4,
        page(
            6,
            6,
            &[
                change(&clean, 5, Value::Null),
                change(&edited, 6, Value::Null),
            ],
        ),
    )
    .unwrap();
    let list = tasks(path, revision);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, edited);
    let conflicts = serde_json::to_value(store::conflicts(path, revision).unwrap()).unwrap();
    assert_eq!(conflicts.as_array().unwrap().len(), 1);
    assert_eq!(conflicts[0]["reason"], "deleted");
    assert_eq!(conflicts[0]["local"]["title"], "Моя сохранённая правка");
}
