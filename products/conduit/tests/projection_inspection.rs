//! Public read-only inspection of the independent Core wire fixture.
use std::{
    fs,
    io::Write,
    process::{Command, Output},
};
fn golden() -> Vec<u8> {
    let (pairs, tail) =
        include_str!("../../../architecture/core/tests/fixtures/projection_evidence_exact_v1.hex")
            .trim()
            .as_bytes()
            .as_chunks::<2>();
    assert!(
        tail.is_empty(),
        "fixture must contain whole hexadecimal bytes"
    );
    pairs
        .iter()
        .map(|chunk| u8::from_str_radix(std::str::from_utf8(chunk).unwrap(), 16).unwrap())
        .collect()
}
fn inspect(bytes: &[u8]) -> Output {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "cpe-{}-{}.bin",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::File::create_new(&path)
        .unwrap()
        .write_all(bytes)
        .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_conduit"))
        .arg("inspect")
        .arg(&path)
        .output()
        .unwrap();
    fs::remove_file(path).unwrap();
    result
}
#[test]
fn framing_exposes_inventory_and_opaque_bytes_without_claiming_replay() {
    let result = inspect(&golden());
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let text = String::from_utf8(result.stdout).unwrap();
    for expected in [
        "codec \"test/bits-evidence@1\"",
        "report \"report/1\"",
        "opaque source (8 bytes) 0100000000000000",
        "opaque target (8 bytes) 0100000000000000",
        "fact[0] Preserved",
        "native count 0",
        "score count 0",
        "admitted count 0",
        "attempt count 0",
        "diagnostic count 0",
        "selected attempt None",
        "claims remain unverified",
    ] {
        assert!(text.contains(expected), "{expected} absent in {text}");
    }
    assert_eq!(
        text.lines()
            .filter(|line| line.starts_with("loss "))
            .count(),
        12
    );
}
#[test]
fn invalid_extent_version_or_tail_never_publishes_a_partial_report() {
    let bytes = golden();
    let mut foreign = bytes.clone();
    foreign[3] = 2;
    let mut trailing = bytes.clone();
    trailing.push(0);
    let mut oversized = bytes.clone();
    oversized.resize(
        conduit_core::projection::MAX_PROJECTION_EVIDENCE_BYTES + 1,
        0,
    );
    for (input, reason) in [
        (&bytes[..bytes.len() - 1], "Malformed"),
        (&foreign, "UnsupportedVersion"),
        (&trailing, "Malformed"),
        (&oversized, "exceeds"),
    ] {
        let result = inspect(input);
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn populated_claims_are_enumerated_and_cannot_inject_terminal_lines() {
    fn label(buffer: &mut Vec<u8>, value: &str) {
        buffer.extend_from_slice(&u16::try_from(value.len()).unwrap().to_le_bytes());
        buffer.extend_from_slice(value.as_bytes());
    }
    fn realization(buffer: &mut Vec<u8>) {
        for value in ["plan/q", "host/q", "boot/q", "back/q", "artifact/q"] {
            label(buffer, value);
        }
    }
    // Replace the golden's empty inventories after its first preserved fact.
    // Deliberately descriptive wire claims, with no execution or policy proof.
    let mut wire = golden();
    assert_eq!(&wire[197..204], &[0; 7]);
    let mut inventory = vec![1];
    for name in ["n", "contract", "provider", "opaque"] {
        label(&mut inventory, name);
    }
    inventory.extend_from_slice(&[3, 0, 0, 0, 255, 0, 128]);
    inventory.extend_from_slice(&[1, 0]);
    label(&mut inventory, "n");
    label(&mut inventory, "scale");
    inventory.push(0);
    label(&mut inventory, "scorer");
    for value in [0i64, 100, 73] {
        inventory.extend_from_slice(&value.to_le_bytes());
    }
    inventory.push(1);
    realization(&mut inventory);
    inventory.push(1);
    realization(&mut inventory);
    // Completed attempt, no fallback, selected index zero, completed mechanism.
    inventory.extend_from_slice(&[0, 0, 1, 0, 0, 1]);
    label(&mut inventory, "line\nforged\x1b[31m");
    wire.splice(197..204, inventory);
    let result = inspect(&wire);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let text = String::from_utf8(result.stdout).unwrap();
    for expected in [
        "native[0]",
        "[255, 0, 128]",
        "score[0]",
        "value: 73",
        "admitted[0]",
        "attempt[0]",
        "selected attempt Some(0)",
        "artifact/q",
        r#"diagnostic[0] "line\nforged\u{1b}[31m""#,
    ] {
        assert!(text.contains(expected), "{expected} absent in {text}");
    }
    assert!(!text.contains('\x1b'));
    assert!(!text.contains("\nforged"));
}
