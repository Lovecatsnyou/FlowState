use std::path::Path;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior};

use crate::{database, repositories::tasks::RepositoryError};

pub(crate) struct ProfileState {
    pub(crate) guest_id: String,
    pub(crate) active_id: String,
    pub(crate) revision: i64,
}

pub(crate) fn read(connection: &Connection) -> Result<ProfileState, RepositoryError> {
    connection
        .query_row(
            "SELECT state.guest_profile_id, state.active_profile_id, state.revision
             FROM local_profile_state state
             JOIN profiles guest ON guest.id = state.guest_profile_id
             JOIN profiles active ON active.id = state.active_profile_id
             WHERE state.singleton = 1 AND guest.supabase_user_id IS NULL
               AND (active.id = guest.id OR active.supabase_user_id IS NOT NULL)",
            [],
            |row| {
                Ok(ProfileState {
                    guest_id: row.get(0)?,
                    active_id: row.get(1)?,
                    revision: row.get(2)?,
                })
            },
        )
        .optional()?
        .ok_or(RepositoryError::ProfileUnavailable)
}

pub(crate) fn transaction<T>(
    data_dir: &Path,
    behavior: TransactionBehavior,
    operation: impl FnOnce(&Connection) -> Result<T, RepositoryError>,
) -> Result<T, RepositoryError> {
    let mut connection =
        database::open_existing(data_dir).map_err(RepositoryError::DatabaseUnavailable)?;
    let transaction = connection.transaction_with_behavior(behavior)?;
    database::require_current_schema(&transaction).map_err(RepositoryError::DatabaseUnavailable)?;
    let result = operation(&transaction)?;
    transaction.commit()?;
    Ok(result)
}

pub(crate) fn with_active<T>(
    data_dir: &Path,
    behavior: TransactionBehavior,
    revision: i64,
    operation: impl FnOnce(&Connection, String) -> Result<T, RepositoryError>,
) -> Result<T, RepositoryError> {
    transaction(data_dir, behavior, |connection| {
        let state = read(connection)?;
        if state.revision != revision {
            return Err(RepositoryError::ProfileChanged);
        }
        let profile_id = if state.active_id == state.guest_id {
            state.guest_id
        } else {
            state.active_id
        };
        operation(connection, profile_id)
    })
}
