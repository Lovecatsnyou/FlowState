mod connection;
mod error;
mod migrations;

use std::path::Path;

pub(crate) use error::DatabaseError;

pub(crate) fn initialize(data_dir: &Path) -> Result<u32, DatabaseError> {
    let mut connection = connection::open(data_dir)?;
    migrations::migrate(&mut connection)
}

pub(crate) fn open_existing(data_dir: &Path) -> Result<rusqlite::Connection, DatabaseError> {
    connection::open_existing(data_dir)
}

pub(crate) fn require_current_schema(
    connection: &rusqlite::Connection,
) -> Result<(), DatabaseError> {
    migrations::require_current_schema(connection)
}

#[cfg(test)]
mod tests;
