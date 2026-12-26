use crate::{Error, Result, Store};
use lexift_commands::CommandId;
use rusqlite::{Connection, ErrorCode, OpenFlags, TransactionBehavior, params};
use std::{fs, io::ErrorKind, time::Duration};

const VERSION: i64 = 1;
const CREATE_TABLE: &str = "CREATE TABLE recent_commands (
    command_id TEXT PRIMARY KEY NOT NULL CHECK (
        length(command_id) BETWEEN 1 AND 128 AND command_id GLOB '[A-Za-z0-9]*'
        AND command_id NOT GLOB '*[^A-Za-z0-9._-]*'
    ),
    unix_ms INTEGER NOT NULL CHECK (unix_ms >= 0)
) STRICT, WITHOUT ROWID";

/// A successful command's stable key and completion time. The app resolves the
/// key against the current command catalog before displaying it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Recent {
    id: String,
    unix_ms: i64,
}

impl Recent {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub const fn unix_ms(&self) -> i64 {
        self.unix_ms
    }
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Self::HistoryBusy,
            Some(
                ErrorCode::DatabaseCorrupt
                | ErrorCode::NotADatabase
                | ErrorCode::SchemaChanged
                | ErrorCode::TypeMismatch,
            ) => Self::InvalidHistory,
            _ => Self::HistoryIo,
        }
    }
}

fn validate_schema(connection: &Connection) -> Result<()> {
    let version = connection.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))?;
    let owned = connection.query_row(
        "SELECT count(*) = 1 AND max(sql = ?1) FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*'",
        [CREATE_TABLE],
        |row| row.get::<_, bool>(0),
    )?;
    if version != VERSION || !owned {
        return Err(Error::InvalidHistory);
    }
    Ok(())
}

impl Store {
    /// Check the exact schema and version of a recent-commands database
    /// without opening SQLite or replaying a journal during uninstallation.
    /// Only the first (schema) page is relevant. Use up to 64 KiB of input.
    pub fn recognizes_recent(prefix: &[u8]) -> bool {
        if !prefix.starts_with(b"SQLite format 3\0")
            || prefix.len() < 100
            || prefix[60..64] != (VERSION as u32).to_be_bytes()
        {
            return false;
        }
        let size = match u16::from_be_bytes([prefix[16], prefix[17]]) {
            1 => 65_536,
            n if n >= 512 && n.is_power_of_two() => usize::from(n),
            _ => return false,
        };
        prefix.get(..size).is_some_and(|page| {
            page.windows(CREATE_TABLE.len())
                .any(|text| text == CREATE_TABLE.as_bytes())
        })
    }

    /// Keep the database closed between commands. This also allows a failed or
    /// locked database to be repaired without restarting the application.
    fn database(&self, create: bool) -> Result<Option<Connection>> {
        if self.directory.as_os_str().is_empty() {
            return Err(Error::HistoryIo);
        }
        let path = self.directory.join(Self::HISTORY_FILE);
        let fresh = match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => meta.len() == 0,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                if !create {
                    return Ok(None);
                }
                fs::create_dir_all(&self.directory).map_err(|_| Error::HistoryIo)?;
                true
            }
            _ => return Err(Error::HistoryIo),
        };
        let mut flags = OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        flags |= if create {
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
        } else {
            OpenFlags::SQLITE_OPEN_READ_WRITE
        };
        let mut connection = Connection::open_with_flags(path, flags)?;
        // The app serializes operations. A second process holding the database
        // should not stall unrelated settings writes on this worker. Windows
        // already retries each pending file lock inside SQLite's VFS.
        connection.busy_timeout(Duration::ZERO)?;
        connection.pragma_update(None, "trusted_schema", false)?;
        connection.pragma_update(None, "secure_delete", true)?;
        if fresh && create {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            // Another store may have won the initial create race.
            let count = transaction.query_row("SELECT count(*) FROM sqlite_schema", [], |row| {
                row.get::<_, u32>(0)
            })?;
            let version =
                transaction.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))?;
            if count == 0 && version == 0 {
                transaction.execute(CREATE_TABLE, [])?;
                transaction.pragma_update(None, "user_version", VERSION)?;
            }
            transaction.commit()?;
        }
        validate_schema(&connection)?;
        Ok(Some(connection))
    }

    /// Record a completed command and return the exact retained order of this
    /// commit. A repeated command with an older timestamp cannot demote it.
    pub fn record_success(&mut self, id: CommandId, unix_ms: i64) -> Result<Vec<Recent>> {
        if !CommandId::is_valid_key(id.as_str()) || unix_ms < 0 {
            return Err(Error::InvalidRecord);
        }
        let mut connection = self.database(true)?.ok_or(Error::HistoryIo)?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute(
            "INSERT INTO recent_commands (command_id, unix_ms) VALUES (?1, ?2)
             ON CONFLICT(command_id) DO UPDATE SET unix_ms = excluded.unix_ms
             WHERE excluded.unix_ms > recent_commands.unix_ms",
            params![id.as_str(), unix_ms],
        )?;
        transaction.execute(
            "DELETE FROM recent_commands WHERE command_id IN (
                SELECT command_id FROM recent_commands
                ORDER BY unix_ms DESC, command_id LIMIT -1 OFFSET ?1
             )",
            [Self::MAX_HISTORY],
        )?;
        // Read within the write transaction. A different writer cannot change
        // the snapshot between the update and the read, and a failed commit
        // never publishes speculative results to the caller.
        let retained = Self::entries(&transaction, Self::MAX_HISTORY)?;
        transaction.commit()?;
        Ok(retained)
    }

    /// Most recent first, with a stable command-ID tie break for equal timestamps.
    pub fn recent(&mut self, limit: usize) -> Result<Vec<Recent>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let Some(connection) = self.database(false)? else {
            return Ok(Vec::new());
        };
        Self::entries(&connection, limit)
    }

    fn entries(connection: &Connection, limit: usize) -> Result<Vec<Recent>> {
        let mut query = connection.prepare(
            "SELECT command_id, unix_ms FROM recent_commands
             ORDER BY unix_ms DESC, command_id LIMIT ?1",
        )?;
        let mut rows = query.query([limit.min(Self::MAX_HISTORY)])?;
        let mut entries = Vec::new();
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            let unix_ms: i64 = row.get(1)?;
            if !CommandId::is_valid_key(&id) || unix_ms < 0 {
                return Err(Error::InvalidHistory);
            }
            entries.push(Recent { id, unix_ms });
        }
        Ok(entries)
    }

    /// Clear only command metadata. Preferences and content histories are independent.
    pub fn clear_recent(&mut self) -> Result<()> {
        if let Some(connection) = self.database(false)? {
            connection.execute("DELETE FROM recent_commands", [])?;
        }
        Ok(())
    }
}
