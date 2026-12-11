use grammpars::api::SessionFormat;
use grammpars::td::auth::{AuthKey, AuthKeyType, AUTH_KEY_LEN};
use grammpars::td::storage::{Storage, TDF_MAGIC};
use grammpars::td::TDesktop;
use grammpars::tl::TelethonSession;
use std::fs;

/// Produces deterministic synthetic key material for integration tests.
fn test_key() -> Vec<u8> {
    (0..AUTH_KEY_LEN).map(|index| index as u8).collect()
}

/// Verifies conversion from Telethon through tdata and back to Telethon.
#[test]
fn telethon_to_tdata_round_trip_without_real_credentials() {
    let workspace = tempfile::tempdir().unwrap();
    let source = workspace.path().join("source.session");
    let tdata = workspace.path().join("tdata");
    let exported = workspace.path().join("exported.session");
    let key = AuthKey::new(test_key(), AuthKeyType::ReadFromFile, 2).unwrap();
    TelethonSession::save_to_sqlite(&key, 2, "149.154.167.51", 443, &source).unwrap();

    let desktop = TDesktop::import_session(&source, SessionFormat::Telethon, 42, &tdata)
        .unwrap()
        .with_passcode("local passcode");
    desktop.save_tdata().unwrap();

    assert_eq!(&fs::read(tdata.join("key_datas")).unwrap()[..4], TDF_MAGIC);
    assert!(tdata.join("D877F783D5D3EF8Cs").is_file());
    assert!(tdata.join("D877F783D5D3EF8C").join("maps").is_file());

    let mut loaded = TDesktop::new(&tdata)
        .unwrap()
        .with_passcode("local passcode");
    loaded.load_tdata().unwrap();
    assert_eq!(loaded.accounts().len(), 1);
    assert!(loaded.accounts()[0].is_active());
    let (loaded_key, dc_id) = loaded.load_auth_key(0).unwrap();
    assert_eq!(loaded_key.as_bytes(), test_key());
    assert_eq!(dc_id, 2);

    loaded
        .export_session(&exported, SessionFormat::Telethon, 0)
        .unwrap();
    let (exported_key, exported_dc) = TelethonSession::read_telethon_session(&exported).unwrap();
    assert_eq!(exported_key, test_key());
    assert_eq!(exported_dc, 2);
}

/// Verifies grammers session replacement and key preservation.
#[test]
fn grammers_session_round_trip_and_overwrite() {
    let workspace = tempfile::tempdir().unwrap();
    let path = workspace.path().join("grammers.session");
    let key = AuthKey::new(test_key(), AuthKeyType::ReadFromFile, 4).unwrap();

    grammpars::grammers::export_grammers_session(&path, 4, &key).unwrap();
    grammpars::grammers::export_grammers_session(&path, 4, &key).unwrap();
    let (actual_key, dc_id) = grammpars::grammers::read_grammers_session(&path).unwrap();
    assert_eq!(actual_key, test_key());
    assert_eq!(dc_id, 4);

    let connection = rusqlite::Connection::open(path).unwrap();
    let addresses: (String, String) = connection
        .query_row(
            "SELECT ipv4, ipv6 FROM dc_option WHERE dc_id = 4",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert!(!addresses.0.is_empty());
    assert!(!addresses.1.is_empty());
}

/// Verifies TDF checksum corruption is detected before parsing its payload.
#[test]
fn generated_tdf_detects_corruption() {
    let workspace = tempfile::tempdir().unwrap();
    let key = AuthKey::new(vec![7; AUTH_KEY_LEN], AuthKeyType::Local, 0).unwrap();
    let encrypted = Storage::prepare_encrypted(b"payload", &key).unwrap();
    assert_eq!(
        Storage::decrypt_local(&encrypted, &key).unwrap(),
        b"payload"
    );

    let mut descriptor =
        grammpars::td::storage::FileWriteDescriptor::new("sample", workspace.path()).unwrap();
    descriptor.write_data(b"payload").unwrap();
    descriptor.finish(1).unwrap();
    assert_eq!(
        Storage::read_tdf_file(workspace.path(), "sample")
            .unwrap()
            .0,
        [0, 0, 0, 7, b'p', b'a', b'y', b'l', b'o', b'a', b'd']
    );

    let path = workspace.path().join("sample");
    let mut bytes = fs::read(&path).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    fs::write(path, bytes).unwrap();
    assert!(Storage::read_tdf_file(workspace.path(), "sample").is_err());
}

/// Verifies missing session paths are not created as a read side effect.
#[test]
fn readers_do_not_create_missing_session_files() {
    let workspace = tempfile::tempdir().unwrap();
    let missing = workspace.path().join("missing.session");
    assert!(TelethonSession::read_telethon_session(&missing).is_err());
    assert!(!missing.exists());
    assert!(grammpars::grammers::read_grammers_session(&missing).is_err());
    assert!(!missing.exists());
}

/// Verifies unsupported Telethon and grammers schema versions are rejected.
#[test]
fn sqlite_readers_reject_unknown_schema_versions() {
    let workspace = tempfile::tempdir().unwrap();

    let telethon_path = workspace.path().join("unknown-telethon.session");
    let telethon = rusqlite::Connection::open(&telethon_path).unwrap();
    telethon
        .execute_batch(
            "CREATE TABLE version (version INTEGER PRIMARY KEY);
             INSERT INTO version VALUES (999);
             CREATE TABLE sessions (dc_id INTEGER, auth_key BLOB);",
        )
        .unwrap();
    drop(telethon);
    assert!(TelethonSession::read_telethon_session(&telethon_path).is_err());

    let grammers_path = workspace.path().join("unknown-grammers.session");
    let grammers = rusqlite::Connection::open(&grammers_path).unwrap();
    grammers.pragma_update(None, "user_version", 999).unwrap();
    grammers
        .execute_batch(
            "CREATE TABLE dc_home (dc_id INTEGER);
             CREATE TABLE dc_option (dc_id INTEGER, auth_key BLOB);",
        )
        .unwrap();
    drop(grammers);
    assert!(grammpars::grammers::read_grammers_session(&grammers_path).is_err());
}

/// Verifies conversion between every pair of `SQLite` session formats.
#[test]
fn all_sqlite_formats_convert_between_each_other() {
    use grammpars::{convert_session, read_session, write_session, SessionData};
    let workspace = tempfile::tempdir().unwrap();
    let origin = SessionData {
        auth_key: test_key(),
        dc_id: 3,
        user_id: Some(777),
        api_id: Some(2040),
    };
    let formats = [
        SessionFormat::Telethon,
        SessionFormat::Pyrogram,
        SessionFormat::Grammers,
    ];
    for (i, from) in formats.iter().enumerate() {
        let source = workspace.path().join(format!("src{i}.session"));
        write_session(&source, *from, &origin).unwrap();
        for (j, to) in formats.iter().enumerate() {
            let destination = workspace.path().join(format!("dst{i}{j}.session"));
            convert_session(&source, *from, &destination, *to).unwrap();
            let data = read_session(&destination, *to).unwrap();
            assert_eq!(data.auth_key, test_key());
            assert_eq!(data.dc_id, 3);
        }
    }
}

/// Verifies Pyrogram metadata is stored and read back.
#[test]
fn pyrogram_session_keeps_user_and_api_ids() {
    use grammpars::{read_session, write_session, SessionData};
    let workspace = tempfile::tempdir().unwrap();
    let path = workspace.path().join("pyrogram.session");
    let data = SessionData {
        auth_key: test_key(),
        dc_id: 2,
        user_id: Some(123_456_789),
        api_id: Some(2040),
    };
    write_session(&path, SessionFormat::Pyrogram, &data).unwrap();
    write_session(&path, SessionFormat::Pyrogram, &data).unwrap();
    let loaded = read_session(&path, SessionFormat::Pyrogram).unwrap();
    assert_eq!(loaded, data);
    assert!(read_session(&path, SessionFormat::Telethon).is_err());
}
