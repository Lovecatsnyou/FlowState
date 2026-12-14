pub(crate) mod outbox;
mod protocol;
mod store;
mod transport;
mod worker;

pub(crate) use store::{Conflict, Decision, Profile, Status};
pub(crate) use transport::Endpoint;
pub(crate) use worker::Worker;

use serde::Serialize;

use crate::repositories::tasks::RepositoryError;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SyncError {
    ProfileChanged,
    LocalStorage,
    Configuration,
    Authentication,
    AccessDenied,
    Busy,
    Network,
    Timeout,
    RateLimited,
    Server,
    Incompatible,
    Protocol,
    ConflictChanged,
    InvalidDecision,
}

impl From<RepositoryError> for SyncError {
    fn from(error: RepositoryError) -> Self {
        match error {
            RepositoryError::ProfileChanged => Self::ProfileChanged,
            _ => Self::LocalStorage,
        }
    }
}

#[cfg(test)]
mod tests;
