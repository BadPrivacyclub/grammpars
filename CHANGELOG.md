# Changelog

All notable changes are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and releases follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.2.0] 2026-12-11

### Added

- Pyrogram SQLite session support (versions 3 and 4 are read, version 3 is written).
- `convert` command and `convert_session`, `read_session`, `write_session`
  functions for conversion between Telethon, Pyrogram, and grammers.
- `TDesktop::add_account` and `TDesktop::session_data` for multi-account `tdata`.
- `--api-id` for exports and conversions to Pyrogram; `--user-id` is optional on
  import when the session stores it.

- `export --all` writes every account of a `tdata` to its own session file, and
  `import` accepts several `--session` files to build one multi-account `tdata`.

### Changed

- The account limit is now 6, matching Telegram Desktop (slots 0 to 5); it
  rejects a `key_data` with more accounts. `add_account` rejects duplicate user
  IDs and reuses the lowest free slot.

### Fixed

- Loading `tdata` accounts whose authorization record contains keys under
  shifted DC IDs (for example 1004) no longer fails.

## [0.1.0] 2026-08-18

### Added

- Offline conversion between Telegram Desktop `tdata`, Telethon schema 8, and
  grammers schema 1 sessions.
- Password-protected local storage, checksum validation, atomic output, CLI,
  cross-platform CI, malformed-input tests, and extended stress tests.

[Unreleased]: https://github.com/BadPrivacyclub/grammpars/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/BadPrivacyclub/grammpars/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/BadPrivacyclub/grammpars/releases/tag/v0.1.0
