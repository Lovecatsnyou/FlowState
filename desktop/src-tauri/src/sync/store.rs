use std::path::Path;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    domain::task::CreateTaskInput,
    repositories::{profiles, study_preferences::StudyPreferences, tasks::RepositoryError},
};

use super::{
    SyncError, outbox,
    protocol::{Change, Kind, Operation, Page, PushOutcome, PushResult, VERSION},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Profile {
    pub(crate) id: String,
    pub(crate) revision: i64,
    pub(crate) user: Option<String>,
    pub(crate) origin: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Scope {
    pub(super) profile: Profile,
    consent: i64,
}

pub(super) struct Active {
    pub(super) profile: Profile,
    pub(super) status: Status,
    consent: i64,
    pub(super) cursor: i64,
}

impl Active {
    pub(super) fn scope(&self) -> Option<Scope> {
        (self.status.enabled && self.profile.user.is_some()).then(|| Scope {
            profile: self.profile.clone(),
            consent: self.consent,
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    pub(super) profile_revision: i64,
    pub(super) enabled: bool,
    pub(super) data_revision: i64,
    pub(super) pending: i64,
    pub(super) conflicts: i64,
    pub(super) last_success: Option<i64>,
    pub(super) pull_pending: bool,
    pub(super) phase: &'static str,
    pub(super) error: Option<SyncError>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Decision {
    Local,
    Cloud,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Conflict {
    id: String,
    reason: String,
    kind: Kind,
    entity_id: String,
    local: Value,
    cloud_available: bool,
    cloud: Option<Value>,
}

fn read(connection: &Connection) -> Result<Active, RepositoryError> {
    let profile = profiles::read(connection)?;
    Ok(connection.query_row(
        "SELECT profile.supabase_user_id, local.auth_origin, coalesce(s.enabled, 0),
             coalesce(s.consent_revision, 0), coalesce(s.cursor, 0), coalesce(s.data_revision, 0),
             (SELECT count(*) FROM sync_outbox WHERE profile_id = profile.id),
             (SELECT count(*) FROM sync_conflicts WHERE profile_id = profile.id),
             s.last_success, coalesce(s.pull_pending, 1)
         FROM local_profile_state local JOIN profiles profile ON profile.id = local.active_profile_id
         LEFT JOIN sync_profiles s ON s.profile_id = profile.id WHERE local.singleton = 1",
        [],
        |row| {
            let user: Option<String> = row.get(0)?;
            let enabled = row.get(2)?;
            let phase = if user.is_none() {
                "local"
            } else if enabled {
                "pending"
            } else {
                "disabled"
            };
            Ok(Active {
                profile: Profile { id: profile.active_id, revision: profile.revision, user, origin: row.get(1)? },
                consent: row.get(3)?,
                cursor: row.get(4)?,
                status: Status {
                    profile_revision: profile.revision, enabled, data_revision: row.get(5)?,
                    pending: row.get(6)?, conflicts: row.get(7)?, last_success: row.get(8)?,
                    pull_pending: row.get(9)?, phase, error: None,
                },
            })
        },
    )?)
}

pub(super) fn active(path: &Path, revision: Option<i64>) -> Result<Active, RepositoryError> {
    profiles::transaction(path, TransactionBehavior::Deferred, |connection| {
        let active = read(connection)?;
        if revision.is_some_and(|expected| expected != active.profile.revision) {
            return Err(RepositoryError::ProfileChanged);
        }
        Ok(active)
    })
}

pub(super) fn set_enabled(path: &Path, revision: i64, enabled: bool) -> Result<(), SyncError> {
    profiles::with_active(path, TransactionBehavior::Immediate, revision, |db, id| {
        let active = read(db)?;
        if enabled && (active.profile.user.is_none() || active.profile.origin.is_none()) {
            return Err(RepositoryError::ProfileConflict);
        }
        db.execute(
            "INSERT INTO sync_profiles (profile_id, enabled, consent_revision) VALUES (?1, ?2, 1)
             ON CONFLICT (profile_id) DO UPDATE SET enabled = excluded.enabled,
                 consent_revision = consent_revision + 1, pull_pending = 1
             WHERE enabled <> excluded.enabled",
            params![id, enabled],
        )?;
        Ok(())
    })
    .map_err(|error| match error {
        RepositoryError::ProfileConflict => SyncError::Authentication,
        error => error.into(),
    })
}

fn scoped<T>(
    path: &Path,
    scope: &Scope,
    behavior: TransactionBehavior,
    action: impl FnOnce(&Connection, Active) -> rusqlite::Result<T>,
) -> Result<T, SyncError> {
    Ok(profiles::transaction(path, behavior, |connection| {
        let active = read(connection)?;
        if active.scope().as_ref() != Some(scope) {
            return Err(RepositoryError::ProfileChanged);
        }
        Ok(action(connection, active)?)
    })?)
}

pub(super) fn verify(path: &Path, scope: &Scope) -> Result<(), SyncError> {
    scoped(path, scope, TransactionBehavior::Deferred, |_, _| Ok(()))
}

pub(super) fn begin_pull(path: &Path, scope: &Scope) -> Result<i64, SyncError> {
    scoped(path, scope, TransactionBehavior::Immediate, |db, active| {
        db.execute(
            "UPDATE sync_profiles SET pull_pending = 1 WHERE profile_id = ?1",
            [&scope.profile.id],
        )?;
        Ok(active.cursor)
    })
}

pub(super) fn save_page(
    path: &Path,
    scope: &Scope,
    after: i64,
    page: Page,
) -> Result<(i64, bool), SyncError> {
    let page = page.validate(after)?;
    scoped(path, scope, TransactionBehavior::Immediate, |db, active| {
        if active.cursor != after {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let profile = &scope.profile.id;
        for change in page.changes {
            receive(db, profile, change)?;
        }
        db.execute(
            "UPDATE sync_profiles SET cursor = ?1, pull_pending = ?2,
              last_success = CASE WHEN ?2 THEN last_success ELSE CAST(unixepoch('subsec') * 1000 AS INTEGER) END
             WHERE profile_id = ?3",
            params![page.cursor, !page.complete, profile],
        )?;
        Ok((page.cursor, page.complete))
    })
}

struct Intent {
    operation_id: String,
    version: i64,
    base: Value,
    desired: Value,
}

fn json(input: String) -> rusqlite::Result<Value> {
    serde_json::from_str(&input).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
    })
}

fn intent(
    db: &Connection,
    profile: &str,
    kind: Kind,
    id: &str,
    state: &str,
) -> rusqlite::Result<Option<Intent>> {
    db.query_row(
        "SELECT operation_id, base_version, base_snapshot, desired FROM sync_outbox
         WHERE profile_id = ?1 AND entity_kind = ?2 AND entity_id = ?3 AND state = ?4",
        params![profile, kind.as_str(), id, state],
        |row| {
            Ok(Intent {
                operation_id: row.get(0)?,
                version: row.get(1)?,
                base: json(row.get(2)?)?,
                desired: json(row.get(3)?)?,
            })
        },
    )
    .optional()
}

pub(super) fn freeze_next(path: &Path, scope: &Scope) -> Result<Option<Operation>, SyncError> {
    scoped(path, scope, TransactionBehavior::Immediate, |db, _| {
        let profile = &scope.profile.id;
        let entry = db
            .query_row(
                "SELECT entity_kind, entity_id, state FROM sync_outbox
             WHERE profile_id = ?1 ORDER BY state = 'sending' DESC, sequence LIMIT 1",
                [profile],
                |row| {
                    Ok((
                        Kind::from_storage(row.get_ref(0)?.as_str()?)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?;
        let Some((kind, entity_id, state)) = entry else {
            return Ok(None);
        };
        let row = intent(db, profile, kind, &entity_id, &state)?
            .ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        if state == "pending" {
            db.execute(
                "UPDATE sync_outbox SET state = 'sending' WHERE operation_id = ?1",
                [&row.operation_id],
            )?;
        }
        Ok(Some(Operation {
            protocol: VERSION,
            device_id: db.query_row(
                "SELECT id FROM sync_device WHERE singleton = 1",
                [],
                |row| row.get(0),
            )?,
            operation_id: row.operation_id,
            kind,
            entity_id,
            base_version: row.version,
            data: row.desired,
        }))
    })
}

fn latest(
    db: &Connection,
    profile: &str,
    kind: Kind,
    id: &str,
) -> rusqlite::Result<Option<Change>> {
    let snapshot: Option<String> = db.query_row(
        "SELECT snapshot FROM sync_shadow WHERE profile_id = ?1 AND entity_kind = ?2 AND entity_id = ?3",
        params![profile, kind.as_str(), id],
        |row| row.get(0),
    ).optional()?;
    snapshot
        .map(|input| {
            serde_json::from_str(&input).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(error),
                )
            })
        })
        .transpose()
}

fn shadow(db: &Connection, profile: &str, change: &Change) -> rusqlite::Result<bool> {
    let affected = db.execute(
        "INSERT INTO sync_shadow (profile_id, entity_kind, entity_id, version, snapshot)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (profile_id, entity_kind, entity_id)
         DO UPDATE SET version = excluded.version, snapshot = excluded.snapshot
         WHERE excluded.version > sync_shadow.version",
        params![
            profile,
            change.kind.as_str(),
            change.entity_id,
            change.version,
            serde_json::json!(change).to_string()
        ],
    )?;
    Ok(affected != 0)
}

fn current(db: &Connection, profile: &str, kind: Kind, id: &str) -> rusqlite::Result<Value> {
    let sql = match kind {
        Kind::Task => {
            "SELECT json_object('title',title,'subject',subject,'deadline',deadline,
                'estimatedMinutes',estimated_minutes,'priority',priority,'status',status)
                FROM tasks WHERE profile_id = ?1 AND id = ?2"
        }
        Kind::Preferences => {
            "SELECT json_object('monday',monday_minutes,'tuesday',tuesday_minutes,
                'wednesday',wednesday_minutes,'thursday',thursday_minutes,'friday',friday_minutes,
                'saturday',saturday_minutes,'sunday',sunday_minutes)
                FROM study_preferences WHERE profile_id = ?1 AND ?2 = 'weekly'"
        }
    };
    Ok(db
        .query_row(sql, params![profile, id], |row| json(row.get(0)?))
        .optional()?
        .unwrap_or(Value::Null))
}

fn apply(
    db: &Connection,
    profile: &str,
    kind: Kind,
    id: &str,
    data: &Value,
    remote: Option<&Change>,
) -> rusqlite::Result<()> {
    let data = match (kind, data) {
        (Kind::Preferences, Value::Null) => serde_json::json!(StudyPreferences::defaults()),
        (_, data) => data.clone(),
    };
    if current(db, profile, kind, id)? == data {
        return Ok(());
    }
    match (kind, &data) {
        (Kind::Task, Value::Null) => {
            db.execute(
                "DELETE FROM tasks WHERE profile_id = ?1 AND id = ?2",
                params![profile, id],
            )?;
        }
        (Kind::Task, _) => {
            let task = serde_json::from_value::<CreateTaskInput>(data)
                .map_err(|_| rusqlite::Error::InvalidQuery)?;
            db.execute(
                "INSERT INTO tasks (profile_id,id,title,subject,deadline,estimated_minutes,priority,status,created_at,updated_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,
                     coalesce(?9, CAST(unixepoch('subsec')*1000 AS INTEGER)),
                     coalesce(?10, CAST(unixepoch('subsec')*1000 AS INTEGER)))
                 ON CONFLICT (profile_id,id) DO UPDATE SET title=excluded.title,subject=excluded.subject,
                     deadline=excluded.deadline,estimated_minutes=excluded.estimated_minutes,
                     priority=excluded.priority,status=excluded.status,updated_at=max(tasks.updated_at + 1,excluded.updated_at)",
                params![profile, id, task.title, task.subject, task.deadline, task.estimated_minutes,
                    task.priority.as_str(), task.status.as_str(),
                    remote.and_then(|change| change.created_at), remote.map(|change| change.changed_at)],
            )?;
        }
        (Kind::Preferences, _) => {
            let week = serde_json::from_value::<StudyPreferences>(data)
                .map_err(|_| rusqlite::Error::InvalidQuery)?;
            week.write(db, profile)?;
        }
    }
    db.execute(
        "UPDATE sync_profiles SET data_revision = data_revision + 1 WHERE profile_id = ?1",
        [profile],
    )?;
    Ok(())
}

#[derive(Clone, Copy)]
struct Record<'a> {
    profile: &'a str,
    kind: Kind,
    id: &'a str,
}

impl Record<'_> {
    fn discard(self, db: &Connection) -> rusqlite::Result<()> {
        db.execute(
            "DELETE FROM sync_outbox WHERE profile_id = ?1 AND entity_kind = ?2 AND entity_id = ?3",
            params![self.profile, self.kind.as_str(), self.id],
        )?;
        Ok(())
    }

    fn conflict(
        self,
        db: &Connection,
        reason: &str,
        base: &Value,
        local: &Value,
    ) -> rusqlite::Result<()> {
        db.execute(
            "INSERT INTO sync_conflicts (profile_id,entity_kind,entity_id,conflict_id,kind,base_snapshot,local_snapshot)
             VALUES (?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT (profile_id,entity_kind,entity_id) DO UPDATE SET conflict_id=excluded.conflict_id,
                kind=excluded.kind, base_snapshot=excluded.base_snapshot, local_snapshot=excluded.local_snapshot",
            params![self.profile, self.kind.as_str(), self.id, Uuid::new_v4().to_string(), reason,
                base.to_string(), local.to_string()],
        )?;
        Ok(())
    }

    fn apply(self, db: &Connection, data: &Value, remote: Option<&Change>) -> rusqlite::Result<()> {
        apply(db, self.profile, self.kind, self.id, data, remote)
    }

    fn cloud(self, db: &Connection) -> rusqlite::Result<Option<Change>> {
        latest(db, self.profile, self.kind, self.id)
    }
}

fn merge(base: &Value, local: &Value, cloud: &Value) -> Option<Value> {
    if local == cloud || base == local {
        return Some(cloud.clone());
    }
    if base == cloud {
        return Some(local.clone());
    }
    let (base, local, cloud) = (base.as_object()?, local.as_object()?, cloud.as_object()?);
    if base.len() != local.len() || base.len() != cloud.len() {
        return None;
    }
    let mut result = serde_json::Map::new();
    for (field, original) in base {
        let left = local.get(field)?;
        let right = cloud.get(field)?;
        let value = if left == original || left == right {
            right
        } else if right == original {
            left
        } else {
            return None;
        };
        result.insert(field.clone(), value.clone());
    }
    Some(Value::Object(result))
}

fn reconcile(
    db: &Connection,
    record: Record<'_>,
    base: &Value,
    local: &Value,
    remote: Option<&Change>,
) -> rusqlite::Result<()> {
    record.discard(db)?;
    let cloud = remote.map_or(&Value::Null, |change| &change.data);
    if remote.is_some_and(|change| change.incompatible) {
        return record.conflict(db, "incompatible", base, local);
    }
    if remote.is_some()
        && record.kind == Kind::Task
        && cloud.is_null()
        && !local.is_null()
        && base != local
    {
        return record.conflict(db, "deleted", base, local);
    }
    let Some(next) = merge(base, local, cloud) else {
        return record.conflict(db, "changed", base, local);
    };
    record.apply(db, &next, remote)?;
    if &next != cloud {
        outbox::capture(db, record.profile, record.kind.as_str(), record.id, &next)?;
    }
    Ok(())
}

fn receive(db: &Connection, profile: &str, change: Change) -> rusqlite::Result<()> {
    let kind = change.kind;
    let id = &change.entity_id;
    if !shadow(db, profile, &change)? || intent(db, profile, kind, id, "sending")?.is_some() {
        return Ok(());
    }
    let record = Record { profile, kind, id };
    if !change.incompatible && db.execute(
        "DELETE FROM sync_conflicts WHERE profile_id = ?1 AND entity_kind = ?2 AND entity_id = ?3
          AND kind = 'incompatible' AND base_snapshot = local_snapshot",
        params![profile, kind.as_str(), id],
    )? != 0 {
        return record.apply(db, &change.data, Some(&change));
    }
    if db.execute(
        "UPDATE sync_conflicts SET conflict_id = ?1, kind = CASE WHEN ?5 THEN 'incompatible'
             WHEN kind = 'rejected' THEN kind
             WHEN ?6 AND local_snapshot <> 'null' THEN 'deleted' ELSE 'changed' END
         WHERE profile_id = ?2 AND entity_kind = ?3 AND entity_id = ?4",
        params![
            Uuid::new_v4().to_string(),
            profile,
            kind.as_str(),
            id,
            change.incompatible,
            kind == Kind::Task && change.data.is_null()
        ],
    )? != 0
    {
        return Ok(());
    }
    if let Some(local) = intent(db, profile, kind, id, "pending")? {
        return reconcile(db, record, &local.base, &local.desired, Some(&change));
    }
    if change.incompatible {
        let local = current(db, profile, kind, id)?;
        return record.conflict(db, "incompatible", &local, &local);
    }
    record.apply(db, &change.data, Some(&change))
}

pub(super) fn finish_push(
    path: &Path,
    scope: &Scope,
    op: &Operation,
    response: PushResult,
) -> Result<(), SyncError> {
    response.validate(op)?;
    scoped(path, scope, TransactionBehavior::Immediate, |db, _| {
        let profile = &scope.profile.id;
        let id = &op.entity_id;
        let frozen = intent(db, profile, op.kind, id, "sending")?
            .filter(|item| item.operation_id == op.operation_id)
            .ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        let tail = intent(db, profile, op.kind, id, "pending")?;
        if let Some(change) = &response.change {
            shadow(db, profile, change)?;
        }
        let record = Record {
            profile,
            kind: op.kind,
            id,
        };
        let cloud = record.cloud(db)?;
        let local = tail.as_ref().map_or(&frozen.desired, |item| &item.desired);
        match response.outcome {
            PushOutcome::Applied => {
                db.execute(
                    "UPDATE sync_profiles SET pull_pending=1 WHERE profile_id=?1",
                    [profile],
                )?;
                reconcile(db, record, &op.data, local, cloud.as_ref())
            }
            PushOutcome::Conflict => reconcile(db, record, &frozen.base, local, cloud.as_ref()),
            PushOutcome::Rejected => {
                record.discard(db)?;
                record.conflict(db, "rejected", &frozen.base, local)
            }
            PushOutcome::OperationReused | PushOutcome::Incompatible => {
                Err(rusqlite::Error::InvalidQuery)
            }
        }
    })
}

pub(super) fn reject_local(path: &Path, scope: &Scope, op: &Operation) -> Result<(), SyncError> {
    scoped(path, scope, TransactionBehavior::Immediate, |db, _| {
        let profile = &scope.profile.id;
        let frozen = intent(db, profile, op.kind, &op.entity_id, "sending")?
            .filter(|item| item.operation_id == op.operation_id)
            .ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        let tail = intent(db, profile, op.kind, &op.entity_id, "pending")?;
        let record = Record {
            profile,
            kind: op.kind,
            id: &op.entity_id,
        };
        record.discard(db)?;
        if let Some(tail) = tail {
            if tail.desired.to_string().len() <= 16_384 {
                return outbox::capture(
                    db,
                    profile,
                    op.kind.as_str(),
                    &op.entity_id,
                    &tail.desired,
                );
            }
            return record.conflict(db, "rejected", &frozen.base, &tail.desired);
        }
        record.conflict(db, "rejected", &frozen.base, &frozen.desired)
    })
}

pub(super) fn conflicts(path: &Path, revision: i64) -> Result<Vec<Conflict>, SyncError> {
    Ok(profiles::with_active(
        path,
        TransactionBehavior::Deferred,
        revision,
        |db, profile| {
            let mut statement = db.prepare(
                "SELECT c.conflict_id,c.kind,c.entity_kind,c.entity_id,c.local_snapshot,s.snapshot
             FROM sync_conflicts c LEFT JOIN sync_shadow s USING (profile_id,entity_kind,entity_id)
             WHERE c.profile_id = ?1 ORDER BY c.entity_kind,c.entity_id LIMIT 32",
            )?;
            let rows = statement.query_map([profile], |row| {
                let cloud = row.get::<_, Option<String>>(5)?.map(json).transpose()?;
                let cloud = cloud.filter(|value| value["incompatible"] == false);
                Ok(Conflict {
                    id: row.get(0)?,
                    reason: row.get(1)?,
                    kind: Kind::from_storage(row.get_ref(2)?.as_str()?)?,
                    entity_id: row.get(3)?,
                    local: json(row.get(4)?)?,
                    cloud_available: cloud.is_some(),
                    cloud: cloud.map(|value| value["data"].clone()),
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        },
    )?)
}

pub(super) fn resolve(
    path: &Path,
    revision: i64,
    conflict_id: Uuid,
    decision: Decision,
) -> Result<(), SyncError> {
    let result = profiles::with_active(
        path,
        TransactionBehavior::Immediate,
        revision,
        |db, profile| {
            let row = db.query_row(
            "SELECT entity_kind,entity_id,local_snapshot FROM sync_conflicts WHERE profile_id=?1 AND conflict_id=?2",
            params![profile, conflict_id.to_string()],
            |row| Ok((Kind::from_storage(row.get_ref(0)?.as_str()?)?, row.get::<_, String>(1)?, json(row.get(2)?)?)),
        ).optional()?.ok_or(RepositoryError::TaskNotFound)?;
            let (kind, id, local) = row;
            let record = Record {
                profile: &profile,
                kind,
                id: &id,
            };
            let cloud = record.cloud(db)?;
            let copy_local = kind == Kind::Task
                && !local.is_null()
                && cloud
                    .as_ref()
                    .is_some_and(|change| change.data.is_null() && !change.incompatible);
            if cloud.as_ref().is_some_and(|change| change.incompatible)
                || (matches!(decision, Decision::Cloud) && cloud.is_none())
            {
                return Err(RepositoryError::ProfileConflict);
            }
            db.execute(
                "DELETE FROM sync_conflicts WHERE profile_id=?1 AND conflict_id=?2",
                params![profile, conflict_id.to_string()],
            )?;
            match decision {
                Decision::Cloud => {
                    let change = cloud.as_ref().ok_or(RepositoryError::ProfileConflict)?;
                    record.apply(db, &change.data, Some(change))?;
                }
                Decision::Local if copy_local => {
                    record.apply(db, &Value::Null, cloud.as_ref())?;
                    let new_id = Uuid::new_v4().to_string();
                    apply(db, &profile, kind, &new_id, &local, None)?;
                    outbox::capture(db, &profile, kind.as_str(), &new_id, &local)?;
                }
                Decision::Local => outbox::capture(db, &profile, kind.as_str(), &id, &local)?,
            }
            Ok(())
        },
    );
    result.map_err(|error| match error {
        RepositoryError::TaskNotFound => SyncError::ConflictChanged,
        RepositoryError::ProfileConflict => SyncError::InvalidDecision,
        error => error.into(),
    })
}
