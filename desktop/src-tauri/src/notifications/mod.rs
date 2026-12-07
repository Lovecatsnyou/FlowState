pub(crate) mod delivery;
pub(crate) mod settings;

use serde::Serialize;

use crate::repositories::tasks::RepositoryError;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Error {
    InvalidSettings,
    Busy,
    ProfileChanged,
    Storage,
    Unavailable,
}

impl From<RepositoryError> for Error {
    fn from(error: RepositoryError) -> Self {
        match error {
            RepositoryError::ProfileChanged => Self::ProfileChanged,
            _ => Self::Storage,
        }
    }
}
