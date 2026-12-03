use std::{fs, path::Path, time::Duration};

use rusqlite::Connection;

use super::DatabaseError;

const DATABASE_FILENAME: &str = "flowstate.sqlite3";
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

pub(super) fn open(data_dir: &Path) -> Result<Connection, DatabaseError> {
    let storage_dir = data_dir.join("storage");
    fs::create_dir_all(&storage_dir).map_err(DatabaseError::CreateDirectory)?;

    let connection =
        Connection::open(storage_dir.join(DATABASE_FILENAME)).map_err(DatabaseError::Open)?;
    connection
        .busy_timeout(BUSY_TIMEOUT)
        .map_err(DatabaseError::Configure)?;
    connection
        .pragma_update(None, "foreign_keys", true)
        .map_err(DatabaseError::Configure)?;

    Ok(connection)
}
