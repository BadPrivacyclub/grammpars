//! Telegram Desktop `tdata` storage and conversion support.

/// Authorization-key types.
pub mod auth;
/// Low-level encrypted TDF storage.
pub mod storage;
/// High-level `tdata` conversion API.
pub mod tdesktop;

pub use tdesktop::TDesktop;
