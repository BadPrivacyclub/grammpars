use grammpars::crypto::CryptoUtils;
use grammpars::qt_compat::{QByteArray, QDataStream, QDataStreamWriter, MAX_QT_VALUE_SIZE};
use grammpars::td::auth::{AuthKey, AuthKeyType, AUTH_KEY_LEN};
use grammpars::td::storage::Storage;
use grammpars::utils::Utils;
use grammpars::TDesktop;
use std::io::Cursor;

/// Verifies nullable byte arrays and Unicode Qt strings round trip correctly.
#[test]
fn qt_values_round_trip() {
    let mut bytes = Vec::new();
    let mut writer = QDataStreamWriter::new(Cursor::new(&mut bytes));
    writer
        .write_qbytearray(&QByteArray::new(vec![1, 2, 3]))
        .unwrap();
    writer.write_qbytearray(&QByteArray::null()).unwrap();
    writer.write_qstring("").unwrap();
    writer.write_qstring("Hello, 世界 🌍").unwrap();

    let mut reader = QDataStream::new(Cursor::new(bytes));
    assert_eq!(reader.read_qbytearray().unwrap().data, [1, 2, 3]);
    assert!(reader.read_qbytearray().unwrap().is_null);
    assert_eq!(reader.read_qstring().unwrap(), "");
    assert_eq!(reader.read_qstring().unwrap(), "Hello, 世界 🌍");
}

/// Verifies malformed `QString` lengths and excessive allocations are rejected.
#[test]
fn qt_reader_rejects_odd_and_excessive_lengths() {
    let mut odd = QDataStream::new(Cursor::new([0, 0, 0, 1, 0]));
    assert!(odd.read_qstring().is_err());

    let excessive = (MAX_QT_VALUE_SIZE as u32 + 1).to_be_bytes();
    let mut reader = QDataStream::new(Cursor::new(excessive));
    assert!(reader.read_qbytearray().is_err());
}

/// Verifies AES IGE and authenticated local storage encryption round trips.
#[test]
fn aes_ige_and_local_encryption_round_trip() {
    let key = [3u8; 32];
    let iv = [9u8; 32];
    let plaintext = [42u8; 16 * 32];
    let encrypted = CryptoUtils::aes_ige_encrypt(&plaintext, &key, &iv).unwrap();
    assert_ne!(encrypted, plaintext);
    assert_eq!(
        CryptoUtils::aes_ige_decrypt(&encrypted, &key, &iv).unwrap(),
        plaintext
    );

    let auth_key = AuthKey::new(
        (0..AUTH_KEY_LEN).map(|index| index as u8).collect(),
        AuthKeyType::Local,
        0,
    )
    .unwrap();
    for size in 0..128 {
        let data: Vec<u8> = (0..size).map(|value| value as u8).collect();
        let encrypted = Storage::prepare_encrypted(&data, &auth_key).unwrap();
        assert_eq!(Storage::decrypt_local(&encrypted, &auth_key).unwrap(), data);
    }
}

/// Verifies short authorization keys return errors instead of panicking.
#[test]
fn crypto_rejects_short_auth_keys_without_panicking() {
    assert!(CryptoUtils::prepare_aes_oldmtp(&[0; 16], &[0; 128], false).is_err());
    assert!(AuthKey::new(vec![0; AUTH_KEY_LEN - 1], AuthKeyType::Local, 0).is_err());
}

/// Verifies hashing helpers against established MD5 and SHA1 vectors.
#[test]
fn utility_hashes_match_known_vectors() {
    assert_eq!(
        hex::encode(Utils::md5(b"abc")),
        "900150983cd24fb0d6963f7d28e17f72"
    );
    assert_eq!(
        hex::encode(Utils::sha1(b"abc")),
        "a9993e364706816aba3e25717850c26c9cd0d89d"
    );
}

/// Verifies authorization key debug output never contains secret bytes.
#[test]
fn auth_key_debug_output_is_redacted() {
    let key = AuthKey::new(vec![0x42; AUTH_KEY_LEN], AuthKeyType::Local, 0).unwrap();
    let output = format!("{key:?}");
    assert!(output.contains("REDACTED"));
    assert!(!output.contains("66, 66, 66"));
}

/// Verifies desktop debug output never contains the local passcode.
#[test]
fn desktop_debug_output_redacts_passcode() {
    let desktop = TDesktop::new("tdata")
        .unwrap()
        .with_passcode("a-unique-secret-passcode");
    let output = format!("{desktop:?}");
    assert!(output.contains("REDACTED"));
    assert!(!output.contains("a-unique-secret-passcode"));
}
