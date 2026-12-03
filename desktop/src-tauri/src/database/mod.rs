mod connection;
mod error;
mod migrations;

use std::path::Path;

pub(crate) use error::DatabaseError;

pub(crate) fn initialize(data_dir: &Path) -> Result<u32, DatabaseError> {
    let mut connection = connection::open(data_dir)?;
    migrations::migrate(&mut connection)
}

#[cfg(test)]
mod tests;
