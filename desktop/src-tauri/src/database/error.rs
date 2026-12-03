use std::{fmt, io};

#[derive(Debug)]
pub(crate) enum DatabaseError {
    CreateDirectory(io::Error),
    Open(rusqlite::Error),
    Configure(rusqlite::Error),
    Migration(rusqlite::Error),
    UnknownFile,
    UnsupportedVersion { found: i64, supported: u32 },
}

impl fmt::Display for DatabaseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CreateDirectory(error) => write!(formatter, "create database directory: {error}"),
            Self::Open(error) => write!(formatter, "open SQLite database: {error}"),
            Self::Configure(error) => write!(formatter, "configure SQLite connection: {error}"),
            Self::Migration(error) => write!(formatter, "apply SQLite migrations: {error}"),
            Self::UnknownFile => write!(formatter, "file is not a FlowState database"),
            Self::UnsupportedVersion { found, supported } => {
                write!(
                    formatter,
                    "unsupported SQLite schema {found}, supported up to {supported}"
                )
            }
        }
    }
}

impl std::error::Error for DatabaseError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::CreateDirectory(error) => Some(error),
            Self::Open(error) | Self::Configure(error) | Self::Migration(error) => Some(error),
            Self::UnknownFile | Self::UnsupportedVersion { .. } => None,
        }
    }
}
