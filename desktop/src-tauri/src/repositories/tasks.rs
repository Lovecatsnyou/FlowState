use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params, types::Type};
use uuid::Uuid;

use crate::{
    database::DatabaseError,
    domain::task::{
        CreateTaskInput, Task, TaskPriority, TaskStatus, UpdateTaskInput, ValidationError,
    },
    repositories::profiles,
    sync::outbox,
};

const COLUMNS: &str = "profile_id, id, title, subject, deadline, estimated_minutes, priority, status, created_at, updated_at";

#[derive(Debug)]
pub(crate) enum RepositoryError {
    Validation(ValidationError),
    TaskNotFound,
    ProfileUnavailable,
    ProfileChanged,
    ProfileConflict,
    AuthOriginMismatch,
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
    revision: i64,
    operation: impl FnOnce(&TaskRepository<'_>) -> Result<T, RepositoryError>,
) -> Result<T, RepositoryError> {
    profiles::with_active(data_dir, behavior, revision, |connection, profile_id| {
        operation(&TaskRepository::for_profile(connection, profile_id))
    })
}

impl<'connection> TaskRepository<'connection> {
    pub(crate) fn for_profile(connection: &'connection Connection, profile_id: String) -> Self {
        Self {
            connection,
            profile_id,
        }
    }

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
        outbox::capture(
            self.connection,
            &self.profile_id,
            "task",
            &task.id,
            &outbox::task_payload(&task),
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
        let task = self
            .connection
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
            .ok_or(RepositoryError::TaskNotFound)?;
        outbox::capture(
            self.connection,
            &self.profile_id,
            "task",
            &task.id,
            &outbox::task_payload(&task),
        )?;
        Ok(task)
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
        outbox::capture(
            self.connection,
            &self.profile_id,
            "task",
            &id,
            &serde_json::Value::Null,
        )?;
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
