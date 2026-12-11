use std::path::Path;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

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
        operation(connection, state.active_id)
    })
}

pub(crate) struct AuthContext {
    pub(crate) profile: ProfileState,
    pub(crate) origin: Option<String>,
    pub(crate) saved: Option<(String, String)>,
}

pub(crate) fn context(data_dir: &Path) -> Result<AuthContext, RepositoryError> {
    transaction(data_dir, TransactionBehavior::Deferred, |connection| {
        let profile = read(connection)?;
        let (origin, ticket, subject) = connection.query_row(
            "SELECT auth_origin, restoration_ticket, restoration_user FROM local_profile_state WHERE singleton = 1",
            [],
            |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, Option<String>>(1)?, row.get::<_, Option<String>>(2)?)),
        )?;
        let saved = match (ticket, subject) {
            (Some(ticket), Some(subject))
                if uuid::Uuid::parse_str(&ticket).is_ok()
                    && uuid::Uuid::parse_str(&subject).is_ok()
                    && origin.is_some() =>
            {
                Some((ticket, subject))
            }
            (None, None) => None,
            _ => return Err(RepositoryError::ProfileUnavailable),
        };
        Ok(AuthContext {
            profile,
            origin,
            saved,
        })
    })
}

fn account(connection: &Connection, subject: &str) -> Result<Option<String>, RepositoryError> {
    Ok(connection
        .query_row(
            "SELECT id FROM profiles WHERE supabase_user_id = ?1",
            [subject],
            |row| row.get(0),
        )
        .optional()?)
}

fn check_origin(connection: &Connection, origin: &str) -> Result<(), RepositoryError> {
    let stored: Option<String> = connection.query_row(
        "SELECT auth_origin FROM local_profile_state WHERE singleton = 1",
        [],
        |row| row.get(0),
    )?;
    if stored.as_deref().is_some_and(|stored| stored != origin) {
        return Err(RepositoryError::AuthOriginMismatch);
    }
    Ok(())
}

pub(crate) fn activate_login(
    data_dir: &Path,
    origin: &str,
    subject: &str,
    ticket: Option<&str>,
) -> Result<(), RepositoryError> {
    transaction(data_dir, TransactionBehavior::Immediate, |connection| {
        let state = read(connection)?;
        check_origin(connection, origin)?;
        let active = account(connection, subject)?.unwrap_or(state.guest_id);
        connection.execute(
            "UPDATE local_profile_state SET active_profile_id = ?1, auth_origin = ?2,
               restoration_ticket = ?3, restoration_user = ?4,
               revision = revision + (active_profile_id <> ?1)
             WHERE singleton = 1",
            params![active, origin, ticket, ticket.map(|_| subject)],
        )?;
        Ok(())
    })
}

pub(crate) fn remember(
    data_dir: &Path,
    origin: &str,
    subject: &str,
    ticket: Option<&str>,
) -> Result<(), RepositoryError> {
    transaction(data_dir, TransactionBehavior::Immediate, |connection| {
        read(connection)?;
        check_origin(connection, origin)?;
        connection.execute(
            "UPDATE local_profile_state SET restoration_ticket = ?1, restoration_user = ?2 WHERE singleton = 1",
            params![ticket, ticket.map(|_| subject)],
        )?;
        Ok(())
    })
}

fn create_profile(connection: &Connection, subject: Option<&str>) -> rusqlite::Result<String> {
    let profile = uuid::Uuid::new_v4().to_string();
    connection.execute(
        "INSERT INTO profiles (id, supabase_user_id) VALUES (?1, ?2)",
        params![profile, subject],
    )?;
    connection.execute(
        "INSERT INTO study_preferences (profile_id) VALUES (?1)",
        [&profile],
    )?;
    Ok(profile)
}

pub(crate) fn choose_account(
    data_dir: &Path,
    origin: &str,
    subject: &str,
    link_guest: bool,
) -> Result<(), RepositoryError> {
    transaction(data_dir, TransactionBehavior::Immediate, |connection| {
        let state = read(connection)?;
        check_origin(connection, origin)?;
        let existing = account(connection, subject)?;
        let mut guest = state.guest_id;
        let active = if link_guest {
            if state.active_id != guest || existing.is_some() {
                return Err(RepositoryError::ProfileConflict);
            }
            connection.execute(
                "UPDATE profiles SET supabase_user_id = ?1 WHERE id = ?2 AND supabase_user_id IS NULL",
                params![subject, guest],
            )?;
            std::mem::replace(&mut guest, create_profile(connection, None)?)
        } else {
            match existing {
                Some(profile) => profile,
                None => create_profile(connection, Some(subject))?,
            }
        };
        connection.execute(
            "UPDATE local_profile_state SET guest_profile_id = ?1, active_profile_id = ?2,
               revision = revision + (guest_profile_id <> ?1 OR active_profile_id <> ?2)
             WHERE singleton = 1",
            params![guest, active],
        )?;
        Ok(())
    })
}

pub(crate) fn sign_out(data_dir: &Path) -> Result<(), RepositoryError> {
    transaction(data_dir, TransactionBehavior::Immediate, |connection| {
        read(connection)?;
        connection.execute(
            "UPDATE local_profile_state SET active_profile_id = guest_profile_id,
               revision = revision + (active_profile_id <> guest_profile_id),
               restoration_ticket = NULL, restoration_user = NULL WHERE singleton = 1",
            [],
        )?;
        Ok(())
    })
}
