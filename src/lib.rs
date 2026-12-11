//! Convert Telegram Desktop `tdata` directories to and from Telethon,
//! Pyrogram, and grammers SQLite sessions.
//!
//! The crate performs local file conversion only; it never connects to Telegram.
//! Session files contain authorization keys and must be handled as credentials.
//!
//! # Example
//!
//! ```no_run
//! use grammpars::{SessionFormat, TDesktop};
//!
//! # fn main() -> grammpars::Result<()> {
//! let mut desktop = TDesktop::new("./tdata")?;
//! desktop.load_tdata()?;
//! desktop.export_session("account.session", SessionFormat::Telethon, 0)?;
//! # Ok(())
//! # }
//! ```

#![warn(missing_docs)]
#![warn(clippy::missing_errors_doc)]

/// Session format types.
pub mod api;
/// Cryptographic primitives used by Telegram Desktop local storage.
pub mod crypto;
/// Crate error and result types.
pub mod error;
/// grammers SQLite session support.
pub mod grammers;
/// Pyrogram SQLite session support.
pub mod pyrogram;
/// Minimal Qt data-stream compatibility types.
pub mod qt_compat;
/// Telegram Desktop storage types.
pub mod td;
/// Telethon SQLite session support.
pub mod tl;
/// Hashing utilities.
pub mod utils;

pub use api::{convert_session, read_session, write_session, SessionData, SessionFormat};
pub use error::{OpenteleError, Result};
pub use td::TDesktop;
