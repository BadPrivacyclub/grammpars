//! Session format selection.

/// SQLite session formats supported by conversion operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionFormat {
    /// Telethon's SQLite schema version 8.
    Telethon,
    /// The grammers SQLite session schema version 1.
    Grammers,
}
