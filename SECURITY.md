# Security policy

## Credentials

Telegram Desktop and SQLite session files contain long-lived authorization
keys. Never attach a real session, `tdata` directory, passcode, or decoded key
to a public issue. Use generated test keys when reporting a parser problem.

If a real session may have been copied, committed, logged, or shared, terminate
it immediately from **Settings → Devices** in an official Telegram client.
Deleting the leaked file does not revoke the key.

## Reporting a vulnerability

Until a private security contact is configured for the repository, do not open
a public issue containing exploit details or credentials. Contact the package
owner through the address published on crates.io and include a minimal,
credential-free reproducer. Maintainers should acknowledge a report within
seven days and coordinate disclosure after a fix is available.

Only the latest released minor version receives security fixes before 1.0.
