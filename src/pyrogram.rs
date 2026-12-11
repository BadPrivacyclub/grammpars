//! Pyrogram SQLite session support.

use crate::api::SessionData;
use crate::error::{OpenteleError, Result};
use crate::td::auth::{AuthKey, AUTH_KEY_LEN};
use crate::utils::{replace_file, temporary_sibling};
use rusqlite::{params, Connection};
use std::path::Path;

/// Schema version written by the exporter.
///
/// Version 3 is understood by Pyrogram 2.x and by the forks that migrate it.
const PYROGRAM_WRITE_VERSION: i64 = 3;
const PYROGRAM_READ_VERSIONS: [i64; 2] = [3, 4];

/// Columns of the Pyrogram `sessions` row used for conversion.
struct SessionRow {
    dc_id: i64,
    api_id: Option<i64>,
    test_mode: Option<i64>,
    auth_key: Option<Vec<u8>>,
    user_id: Option<i64>,
}

/// Creates or atomically replaces a Pyrogram `SQLite` session.
///
/// The API ID and user ID are optional because Telethon and grammers sessions
/// do not store them. Unknown values are left empty and resolved by Pyrogram.
///
/// # Errors
///
/// Returns an error for an unsupported DC, an invalid output path, a `SQLite`
/// failure, an I/O failure, or a failed atomic replacement.
pub fn export_pyrogram_session<P: AsRef<Path>>(
    path: P,
    dc_id: u32,
    auth_key: &AuthKey,
    api_id: Option<i32>,
    user_id: Option<u64>,
) -> Result<()> {
    if !(1..=5).contains(&dc_id) {
        return Err(OpenteleError::InvalidArgument(format!(
            "Telegram data-center ID must be between 1 and 5, got {dc_id}"
        )));
    }
    let user_id = user_id
        .map(i64::try_from)
        .transpose()
        .map_err(|_| OpenteleError::InvalidArgument("Telegram user ID is too large".into()))?;
    let destination = path.as_ref();
    let temporary = temporary_sibling(destination)?;
    let result = (|| -> Result<()> {
        let mut db = Connection::open(&temporary)?;
        let tx = db.transaction()?;
        tx.execute_batch(
            "CREATE TABLE sessions (
                 dc_id INTEGER PRIMARY KEY,
                 api_id INTEGER,
                 test_mode INTEGER,
                 auth_key BLOB,
                 date INTEGER NOT NULL,
                 user_id INTEGER,
                 is_bot INTEGER
             );
             CREATE TABLE peers (
                 id INTEGER PRIMARY KEY,
                 access_hash INTEGER,
                 type INTEGER NOT NULL,
                 username TEXT,
                 phone_number TEXT,
                 last_update_on INTEGER NOT NULL DEFAULT (CAST(STRFTIME('%s', 'now') AS INTEGER))
             );
             CREATE TABLE version (
                 number INTEGER PRIMARY KEY
             );
             CREATE INDEX idx_peers_id ON peers (id);
             CREATE INDEX idx_peers_username ON peers (username);
             CREATE INDEX idx_peers_phone_number ON peers (phone_number);
             CREATE TRIGGER trg_peers_last_update_on
                 AFTER UPDATE ON peers
             BEGIN
                 UPDATE peers
                 SET last_update_on = CAST(STRFTIME('%s', 'now') AS INTEGER)
                 WHERE id = NEW.id;
             END;",
        )?;
        tx.execute(
            "INSERT INTO version (number) VALUES (?1)",
            [PYROGRAM_WRITE_VERSION],
        )?;
        tx.execute(
            "INSERT INTO sessions (dc_id, api_id, test_mode, auth_key, date, user_id, is_bot)
             VALUES (?1, ?2, 0, ?3, 0, ?4, 0)",
            params![dc_id, api_id, auth_key.as_bytes(), user_id],
        )?;
        tx.commit()?;
        drop(db);
        replace_file(&temporary, destination)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

/// Reads and validates the authorization data from a Pyrogram session.
///
/// # Errors
///
/// Returns an error when the file is missing, `SQLite` cannot read it, the schema
/// is unsupported, the session targets a test server, is not authorized, uses an
/// invalid DC, or the key is not 256 bytes.
pub fn read_pyrogram_session(session_path: &Path) -> Result<SessionData> {
    if !session_path.is_file() {
        return Err(OpenteleError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("session file {} does not exist", session_path.display()),
        )));
    }
    let conn = Connection::open(session_path)?;
    let version: i64 = conn
        .query_row("SELECT number FROM version LIMIT 1", [], |row| row.get(0))
        .map_err(|error| {
            OpenteleError::InvalidTData(format!(
                "Pyrogram session has no readable schema version: {error}"
            ))
        })?;
    if !PYROGRAM_READ_VERSIONS.contains(&version) {
        return Err(OpenteleError::Unsupported(format!(
            "Pyrogram schema version {version}; expected 3 or 4"
        )));
    }
    let row = conn
        .query_row(
            "SELECT dc_id, api_id, test_mode, auth_key, user_id FROM sessions LIMIT 1",
            [],
            |row| {
                Ok(SessionRow {
                    dc_id: row.get(0)?,
                    api_id: row.get(1)?,
                    test_mode: row.get(2)?,
                    auth_key: row.get(3)?,
                    user_id: row.get(4)?,
                })
            },
        )
        .map_err(|error| match error {
            rusqlite::Error::QueryReturnedNoRows => {
                OpenteleError::InvalidTData("Pyrogram session contains no authorization row".into())
            }
            other => other.into(),
        })?;
    let SessionRow {
        dc_id,
        api_id,
        test_mode,
        auth_key,
        user_id,
    } = row;
    if test_mode.unwrap_or(0) != 0 {
        return Err(OpenteleError::Unsupported(
            "Pyrogram test-server sessions".into(),
        ));
    }
    let dc_id = u32::try_from(dc_id)
        .ok()
        .filter(|dc| (1..=5).contains(dc))
        .ok_or_else(|| {
            OpenteleError::InvalidTData(format!(
                "Pyrogram DC ID must be between 1 and 5, got {dc_id}"
            ))
        })?;
    let auth_key = auth_key
        .ok_or_else(|| OpenteleError::InvalidTData("Pyrogram session is not authorized".into()))?;
    if auth_key.len() != AUTH_KEY_LEN {
        return Err(OpenteleError::InvalidTData(format!(
            "Pyrogram auth key must contain {AUTH_KEY_LEN} bytes, got {}",
            auth_key.len()
        )));
    }
    Ok(SessionData {
        auth_key,
        dc_id,
        user_id: user_id
            .and_then(|id| u64::try_from(id).ok())
            .filter(|id| *id != 0),
        api_id: api_id
            .and_then(|id| i32::try_from(id).ok())
            .filter(|id| *id != 0),
    })
}
