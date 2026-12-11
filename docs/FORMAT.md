# Session format and compatibility notes

This document records the compatibility contract of `grammpars` 0.1.

## Telegram Desktop

The crate reads and writes the `TDF$` container, including its versioned MD5
checksum, Qt big-endian byte arrays, modern PBKDF2-HMAC-SHA-512 local keys, and
AES-256-IGE encrypted records. It recognizes the normal safe-file suffixes
`s`, `0`, and `1` and writes the current `key_data`, account MTP authorization,
and account map files. Legacy SHA-1 passcode derivation is retained for reading
older local-key material.

The authorization record may contain keys under shifted DC IDs such as 1004;
only the key of the main DC is used.

Generated data contains one authorization key for the account's main DC. It is
not a complete copy of Telegram Desktop settings or caches. Telegram Desktop
may add or rewrite files after opening the directory.

## Telethon

The SQLite writer uses schema version 8 and stores one row in `sessions` with
the production DC address, port 443, and a 256-byte authorization key. Entity,
update-state, sent-file, and version tables are created for compatibility.

## Pyrogram

The reader accepts schema versions 3 and 4. The writer creates version 3 with
`sessions`, `peers`, and `version` tables and one `sessions` row holding the DC,
API ID, 256-byte key, user ID, and `is_bot = 0`. Pyrogram forks migrate it to
version 4 on first open. Test-server sessions are rejected.

## grammers

The SQLite writer sets `user_version` to 1 and creates the `dc_home`,
`dc_option`, `peer_info`, `update_state`, and `channel_state` tables. IPv4 and
IPv6 production addresses are stored for the selected DC.

## Deliberate limits

- Production DC IDs 1 through 5 only.
- One main-DC authorization key per imported SQLite session.
- No network operations, login flow, QR codes, test servers, proxy data, or
  automatic user-ID discovery.
- Input files and Qt fields are bounded to limit memory use on malformed data.

Schemas used by external projects can evolve. A new upstream schema should be
treated as a compatibility change and covered by fixture tests before release.
