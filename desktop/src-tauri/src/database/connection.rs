use std::{fs, path::Path, time::Duration};

use rusqlite::{Connection, OpenFlags};

use super::DatabaseError;

const DATABASE_FILENAME: &str = "flowstate.sqlite3";
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

pub(super) fn open(data_dir: &Path) -> Result<Connection, DatabaseError> {
    let storage_dir = data_dir.join("storage");
    fs::create_dir_all(&storage_dir).map_err(DatabaseError::CreateDirectory)?;

    configure(Connection::open(storage_dir.join(DATABASE_FILENAME)).map_err(DatabaseError::Open)?)
}

pub(super) fn open_existing(data_dir: &Path) -> Result<Connection, DatabaseError> {
    let file = data_dir.join("storage").join(DATABASE_FILENAME);
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    configure(Connection::open_with_flags(file, flags).map_err(DatabaseError::Open)?)
}

fn configure(connection: Connection) -> Result<Connection, DatabaseError> {
    connection
        .busy_timeout(BUSY_TIMEOUT)
        .map_err(DatabaseError::Configure)?;
    connection
        .pragma_update(None, "foreign_keys", true)
        .map_err(DatabaseError::Configure)?;

    Ok(connection)
}
