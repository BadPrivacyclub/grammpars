//! Session format selection and format-independent session conversion.

use crate::error::Result;
use crate::td::auth::{AuthKey, AuthKeyType};
use std::fmt;
use std::path::Path;
use zeroize::Zeroize;

/// `SQLite` session formats supported by conversion operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionFormat {
    /// Telethon's `SQLite` schema version 8.
    Telethon,
    /// The grammers `SQLite` session schema version 1.
    Grammers,
    /// Pyrogram's `SQLite` session schema (versions 3 and 4 are read, 3 is written).
    Pyrogram,
}

/// Authorization data shared by all supported `SQLite` session formats.
#[derive(Clone, PartialEq, Eq)]
pub struct SessionData {
    /// 256-byte authorization key of the home DC.
    pub auth_key: Vec<u8>,
    /// Production home DC ID, from 1 to 5.
    pub dc_id: u32,
    /// Telegram user ID, when the source format stores it.
    pub user_id: Option<u64>,
    /// Application API ID, when the source format stores it.
    pub api_id: Option<i32>,
}

impl fmt::Debug for SessionData {
    /// Formats session metadata while redacting the authorization key.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SessionData")
            .field("auth_key", &"[REDACTED]")
            .field("dc_id", &self.dc_id)
            .field("user_id", &self.user_id)
            .field("api_id", &self.api_id)
            .finish()
    }
}

impl Drop for SessionData {
    /// Zeroizes the authorization key before its allocation is released.
    fn drop(&mut self) {
        self.auth_key.zeroize();
    }
}

/// Reads the authorization data from a session file of the given format.
///
/// # Errors
///
/// Returns an error when the file is missing or malformed, its schema is
/// unsupported, or its DC or key fails validation.
pub fn read_session(path: &Path, format: SessionFormat) -> Result<SessionData> {
    match format {
        SessionFormat::Telethon => {
            let (auth_key, dc_id) = crate::tl::TelethonSession::read_telethon_session(path)?;
            Ok(SessionData {
                auth_key,
                dc_id,
                user_id: None,
                api_id: None,
            })
        }
        SessionFormat::Grammers => {
            let (auth_key, dc_id) = crate::grammers::read_grammers_session(path)?;
            Ok(SessionData {
                auth_key,
                dc_id,
                user_id: None,
                api_id: None,
            })
        }
        SessionFormat::Pyrogram => crate::pyrogram::read_pyrogram_session(path),
    }
}

/// Writes authorization data as a session file of the given format.
///
/// Fields that the destination format cannot store are ignored.
///
/// # Errors
///
/// Returns an error for an unsupported DC, a malformed key, an invalid output
/// path, or a `SQLite` or I/O failure.
pub fn write_session(path: &Path, format: SessionFormat, data: &SessionData) -> Result<()> {
    let key = AuthKey::new(data.auth_key.clone(), AuthKeyType::ReadFromFile, data.dc_id)?;
    match format {
        SessionFormat::Telethon => crate::tl::TelethonSession::save_to_sqlite(
            &key,
            data.dc_id,
            crate::td::tdesktop::dc_ipv4(data.dc_id)?,
            443,
            path,
        ),
        SessionFormat::Grammers => crate::grammers::export_grammers_session(path, data.dc_id, &key),
        SessionFormat::Pyrogram => crate::pyrogram::export_pyrogram_session(
            path,
            data.dc_id,
            &key,
            data.api_id,
            data.user_id,
        ),
    }
}

/// Converts a session file between any two supported `SQLite` formats.
///
/// # Errors
///
/// Returns an error when the source cannot be read or validated, or the
/// destination cannot be written safely.
pub fn convert_session(
    source: &Path,
    from: SessionFormat,
    destination: &Path,
    to: SessionFormat,
) -> Result<()> {
    let data = read_session(source, from)?;
    write_session(destination, to, &data)
}
