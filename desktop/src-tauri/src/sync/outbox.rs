use rusqlite::{Connection, params};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::domain::task::Task;

pub(crate) fn task_payload(task: &Task) -> Value {
    json!({
        "title": task.title,
        "subject": task.subject,
        "deadline": task.deadline,
        "estimatedMinutes": task.estimated_minutes,
        "priority": task.priority,
        "status": task.status,
    })
}

pub(crate) fn capture(
    connection: &Connection,
    profile: &str,
    kind: &str,
    entity: &str,
    desired: &Value,
) -> rusqlite::Result<()> {
    let desired = desired.to_string();
    let operation = Uuid::new_v4().to_string();

    // Revise the local side of an open conflict without losing its base or
    // silently turning that user edit into a conflict resolution.
    if connection.execute(
        "UPDATE sync_conflicts SET conflict_id = ?1, local_snapshot = ?2
         WHERE profile_id = ?3 AND entity_kind = ?4 AND entity_id = ?5",
        params![operation, desired, profile, kind, entity],
    )? != 0
    {
        return Ok(());
    }

    connection.execute(
        "INSERT INTO sync_outbox (operation_id, profile_id, entity_kind, entity_id,
                                  base_version, base_snapshot, desired)
         VALUES (?1, ?2, ?3, ?4,
            coalesce((SELECT version FROM sync_shadow
                      WHERE profile_id = ?2 AND entity_kind = ?3 AND entity_id = ?4), 0),
            coalesce((SELECT desired FROM sync_outbox
                      WHERE profile_id = ?2 AND entity_kind = ?3 AND entity_id = ?4 AND state = 'sending'),
                     (SELECT snapshot -> 'data' FROM sync_shadow
                      WHERE profile_id = ?2 AND entity_kind = ?3 AND entity_id = ?4), 'null'),
            ?5)
         ON CONFLICT (profile_id, entity_kind, entity_id, state)
         DO UPDATE SET desired = excluded.desired",
        params![operation, profile, kind, entity, desired],
    )?;
    Ok(())
}
