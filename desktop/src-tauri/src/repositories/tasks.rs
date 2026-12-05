use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params, types::Type};
use uuid::Uuid;

use crate::{
    database::{self, DatabaseError},
    domain::task::{
        CreateTaskInput, Task, TaskPriority, TaskStatus, UpdateTaskInput, ValidationError,
    },
};

const COLUMNS: &str = "profile_id, id, title, subject, deadline, estimated_minutes, priority, status, created_at, updated_at";

#[derive(Debug)]
pub(crate) enum RepositoryError {
    Validation(ValidationError),
    TaskNotFound,
    ProfileUnavailable,
    DatabaseUnavailable(DatabaseError),
    Storage(rusqlite::Error),
}

impl From<ValidationError> for RepositoryError {
    fn from(error: ValidationError) -> Self {
        Self::Validation(error)
    }
}

impl From<rusqlite::Error> for RepositoryError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error)
    }
}

pub(crate) struct TaskRepository<'connection> {
    connection: &'connection Connection,
    profile_id: String,
}

pub(crate) fn with_active_repository<T>(
    data_dir: &Path,
    behavior: TransactionBehavior,
    operation: impl FnOnce(&TaskRepository<'_>) -> Result<T, RepositoryError>,
) -> Result<T, RepositoryError> {
    with_active_profile(data_dir, behavior, |connection, profile_id| {
        operation(&TaskRepository {
            connection,
            profile_id,
        })
    })
}

pub(crate) fn with_active_profile<T>(
    data_dir: &Path,
    behavior: TransactionBehavior,
    operation: impl FnOnce(&Connection, String) -> Result<T, RepositoryError>,
) -> Result<T, RepositoryError> {
    let mut connection =
        database::open_existing(data_dir).map_err(RepositoryError::DatabaseUnavailable)?;
    let transaction = connection.transaction_with_behavior(behavior)?;
    database::require_current_schema(&transaction).map_err(RepositoryError::DatabaseUnavailable)?;
    let profile_id = active_profile(&transaction)?;
    let result = operation(&transaction, profile_id)?;
    transaction.commit()?;
    Ok(result)
}

fn active_profile(connection: &Connection) -> Result<String, RepositoryError> {
    let mut statement = connection.prepare("SELECT id FROM profiles LIMIT 2")?;
    let mut rows = statement.query([])?;
    let candidate = rows
        .next()?
        .ok_or(RepositoryError::ProfileUnavailable)?
        .get(0)?;
    if rows.next()?.is_some() {
        return Err(RepositoryError::ProfileUnavailable);
    }
    Ok(candidate)
}

impl TaskRepository<'_> {
    pub(crate) fn create(&self, input: CreateTaskInput) -> Result<Task, RepositoryError> {
        let input = input.validate()?;
        let id = Uuid::new_v4().to_string();
        let sql = format!(
            "INSERT INTO tasks (profile_id, id, title, subject, deadline, estimated_minutes, priority, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             RETURNING {COLUMNS}"
        );
        let task = self.connection.query_row(
            &sql,
            params![
                self.profile_id,
                id,
                input.title,
                input.subject,
                input.deadline,
                input.estimated_minutes,
                input.priority.as_str(),
                input.status.as_str(),
            ],
            |row| self.read_task(row),
        )?;
        Ok(task)
    }

    pub(crate) fn list(&self) -> Result<Vec<Task>, RepositoryError> {
        let sql = format!(
            "SELECT {COLUMNS} FROM tasks WHERE profile_id = ?1 ORDER BY deadline ASC, created_at ASC, id ASC"
        );
        let mut statement = self.connection.prepare(&sql)?;
        let rows = statement.query_map([&self.profile_id], |row| self.read_task(row))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn get(&self, id: Uuid) -> Result<Task, RepositoryError> {
        let sql = format!("SELECT {COLUMNS} FROM tasks WHERE profile_id = ?1 AND id = ?2");
        self.connection
            .query_row(&sql, params![self.profile_id, id.to_string()], |row| {
                self.read_task(row)
            })
            .optional()?
            .ok_or(RepositoryError::TaskNotFound)
    }

    pub(crate) fn update(&self, id: Uuid, input: UpdateTaskInput) -> Result<Task, RepositoryError> {
        let input = input.validate()?;
        let sql = format!(
            "UPDATE tasks SET title = coalesce(?1, title), subject = coalesce(?2, subject),
                 deadline = coalesce(?3, deadline), estimated_minutes = coalesce(?4, estimated_minutes),
                 priority = coalesce(?5, priority), status = coalesce(?6, status),
                 updated_at = max(updated_at + 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
             WHERE profile_id = ?7 AND id = ?8 RETURNING {COLUMNS}"
        );
        self.connection
            .query_row(
                &sql,
                params![
                    input.title,
                    input.subject,
                    input.deadline,
                    input.estimated_minutes,
                    input.priority.map(TaskPriority::as_str),
                    input.status.map(TaskStatus::as_str),
                    self.profile_id,
                    id.to_string(),
                ],
                |row| self.read_task(row),
            )
            .optional()?
            .ok_or(RepositoryError::TaskNotFound)
    }

    pub(crate) fn delete(&self, id: Uuid) -> Result<String, RepositoryError> {
        let id = id.to_string();
        let deleted = self.connection.execute(
            "DELETE FROM tasks WHERE profile_id = ?1 AND id = ?2",
            params![self.profile_id, id],
        )?;
        if deleted == 0 {
            return Err(RepositoryError::TaskNotFound);
        }
        Ok(id)
    }

    fn read_task(&self, row: &Row<'_>) -> rusqlite::Result<Task> {
        let priority = row.get_ref("priority")?.as_str()?;
        let status = row.get_ref("status")?.as_str()?;
        let task = Task {
            profile_id: row.get("profile_id")?,
            id: row.get("id")?,
            title: row.get("title")?,
            subject: row.get("subject")?,
            deadline: row.get("deadline")?,
            estimated_minutes: row.get("estimated_minutes")?,
            priority: TaskPriority::from_storage(priority).ok_or_else(|| {
                rusqlite::Error::FromSqlConversionFailure(6, Type::Text, "unknown priority".into())
            })?,
            status: TaskStatus::from_storage(status).ok_or_else(|| {
                rusqlite::Error::FromSqlConversionFailure(7, Type::Text, "unknown status".into())
            })?,
            created_at: row.get("created_at")?,
            updated_at: row.get("updated_at")?,
        };
        if task.profile_id != self.profile_id {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok(task)
    }
}

#[cfg(test)]
#[path = "tasks_tests.rs"]
mod tests;
