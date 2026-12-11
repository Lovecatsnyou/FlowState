use rusqlite::{Connection, TransactionBehavior};

use super::DatabaseError;

const APPLICATION_ID: i64 = 0x464C4F57; // FLOW
const MIGRATIONS: &[&str] = &[
    include_str!("../../migrations/0001_initial.sql"),
    include_str!("../../migrations/0002_local_profile_state.sql"),
    include_str!("../../migrations/0003_sync_state.sql"),
    include_str!("../../migrations/0004_notification_settings.sql"),
];

pub(super) fn require_current_schema(connection: &Connection) -> Result<(), DatabaseError> {
    let (version, application_id) = schema_metadata(connection)?;
    let latest = MIGRATIONS.len() as u32;
    if version != i64::from(latest) {
        return Err(DatabaseError::UnsupportedVersion {
            found: version,
            supported: latest,
        });
    }
    if application_id != APPLICATION_ID {
        return Err(DatabaseError::UnknownFile);
    }
    Ok(())
}

fn schema_metadata(connection: &Connection) -> Result<(i64, i64), DatabaseError> {
    let version = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(DatabaseError::Migration)?;
    let application_id = connection
        .pragma_query_value(None, "application_id", |row| row.get(0))
        .map_err(DatabaseError::Migration)?;
    Ok((version, application_id))
}

pub(super) fn migrate(connection: &mut Connection) -> Result<u32, DatabaseError> {
    apply_migrations(connection, MIGRATIONS)
}

pub(super) fn apply_migrations(
    connection: &mut Connection,
    migrations: &[&str],
) -> Result<u32, DatabaseError> {
    let latest = migrations.len() as u32;
    // Read the version under the same write lock that protects schema updates.
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(DatabaseError::Migration)?;
    let (version, application_id) = schema_metadata(&transaction)?;
    if !(0..=i64::from(latest)).contains(&version) {
        return Err(DatabaseError::UnsupportedVersion {
            found: version,
            supported: latest,
        });
    }

    if version == 0 {
        let has_objects = transaction
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*')",
                [],
                |row| row.get::<_, bool>(0),
            )
            .map_err(DatabaseError::Migration)?;
        if application_id != 0 || has_objects {
            return Err(DatabaseError::UnknownFile);
        }
        transaction
            .pragma_update(None, "application_id", APPLICATION_ID)
            .map_err(DatabaseError::Migration)?;
    } else if application_id != APPLICATION_ID {
        return Err(DatabaseError::UnknownFile);
    }

    if version < i64::from(latest) {
        for migration in &migrations[version as usize..] {
            transaction
                .execute_batch(migration)
                .map_err(DatabaseError::Migration)?;
        }

        transaction
            .pragma_update(None, "user_version", latest)
            .map_err(DatabaseError::Migration)?;
    }
    transaction.commit().map_err(DatabaseError::Migration)?;

    Ok(latest)
}
