# Usage guide

`grammpars` is an offline converter for local Telegram sessions. It supports
Telegram Desktop `tdata`, Telethon SQLite schema 8, Pyrogram SQLite schema 3 and
4, and grammers SQLite schema 1 through both a Rust API and a cross-platform command-line interface.

A session contains a Telegram authorization key. Treat `tdata` and `.session`
files like passwords: do not commit them, attach them to issue reports, or send
them to other people. Revoke a compromised session from an official Telegram
client. This project is not affiliated with Telegram and never connects to its
servers.

## Capabilities and limits

- Read password-protected and unprotected `tdata` directories.
- Export a selected account to Telethon or grammers.
- Import a Telethon or grammers session into a new `tdata` directory.
- Validate checksums, sizes, DC identifiers, keys, and SQLite schemas.
- Run on Linux, macOS, and Windows with Rust 1.74 or newer.

Production DCs 1 through 5 are supported. The library does not log in, discover
a user ID over the network, migrate accounts between DCs, or support test DCs.

## Command-line interface

```console
grammpars export --tdata ./tdata --format telethon --output account.session

grammpars import --session account.session --format grammers \
  --user-id 123456789 --output ./new-tdata
```

Pass a local password through an environment variable so it does not appear in
the shell history:

```console
GRAMMPARS_PASSCODE='local password' grammpars export \
  --tdata ./tdata --format telethon --output account.session
```

Use `--passcode-env` to select a different variable. Import refuses to write to
a non-empty directory unless `--force` is present. Close Telegram Desktop and
create a backup before replacing live data.

## Rust API

```rust,no_run
use grammpars::{Result, SessionFormat, TDesktop};

fn main() -> Result<()> {
    let mut desktop = TDesktop::new("./tdata")?.with_passcode("local password");
    desktop.load_tdata()?;
    desktop.export_session("account.session", SessionFormat::Telethon, 0)?;
    Ok(())
}
```

A session file holds one account, so a multi-account `tdata` is exported with
`--all` (one file per account, named after the user ID) or with `--account N`
for a single slot. Several sessions can be merged into one `tdata`:

```console
grammpars export --tdata ./tdata --format telethon --all --output ./sessions
grammpars import --session a.session --session b.session --format telethon   --user-id 111 --user-id 222 --output ./merged-tdata
```

Telegram Desktop accepts at most 6 accounts (slots 0 to 5) in one `tdata`, and
refuses a `key_data` that lists more. Importing more than 6 sessions, or the same
user twice, fails before anything is written. Telethon and grammers sessions do
not store the user ID, so pass one `--user-id` per `--session`; Pyrogram
sessions carry it. Importing into an existing directory with `--force` replaces
its `key_data`, so accounts that are not part of the import are lost.

Convert a session between formats without touching `tdata`:

```console
grammpars convert --input account.session --from telethon   --to pyrogram --output pyro.session --api-id 2040
```

Pyrogram sessions store the user ID and API ID. Exports from `tdata` fill the
user ID automatically; `--api-id` and `--user-id` fill them for sessions
converted from Telethon or grammers. Import accepts a Pyrogram session without
`--user-id`. When opening converted sessions with a real client, set the device
model, system version, and app version fields of that client.

See [FORMAT.md](FORMAT.md) for the format and compatibility contract.
