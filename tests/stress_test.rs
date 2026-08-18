use grammpars::qt_compat::QDataStream;
use grammpars::td::auth::{AuthKey, AuthKeyType, AUTH_KEY_LEN};
use grammpars::td::storage::Storage;
use rand::{RngCore, SeedableRng};
use std::io::Cursor;

// Run explicitly with `cargo test --test stress_test -- --ignored`.
/// Exercises authenticated local encryption over a wide range of input sizes.
#[test]
#[ignore = "extended deterministic stress suite"]
fn local_encryption_stress_round_trip() {
    let key = AuthKey::new(vec![0x5a; AUTH_KEY_LEN], AuthKeyType::Local, 0).unwrap();
    let mut rng = rand::rngs::StdRng::seed_from_u64(0x4752_414d_4d50_4152);
    for size in 0..=8192usize {
        let mut input = vec![0; size];
        rng.fill_bytes(&mut input);
        let encrypted = Storage::prepare_encrypted(&input, &key).unwrap();
        let output = Storage::decrypt_local(&encrypted, &key).unwrap();
        assert_eq!(output, input, "failed at input size {size}");
    }
}

/// Feeds deterministic malformed lengths to the Qt parser and checks for panics.
#[test]
#[ignore = "extended malformed-input stress suite"]
fn qt_length_parser_never_panics_on_random_prefixes() {
    let mut rng = rand::rngs::StdRng::seed_from_u64(0x4d41_4c46_4f52_4d45);
    for size in 0..=4096usize {
        let mut input = vec![0; size];
        rng.fill_bytes(&mut input);
        let outcome = std::panic::catch_unwind(|| {
            let mut stream = QDataStream::new(Cursor::new(input));
            let _ = stream.read_qbytearray();
        });
        assert!(outcome.is_ok(), "parser panicked for {size} bytes");
    }
}
