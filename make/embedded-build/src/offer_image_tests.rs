use super::*;
#[test]
fn bounded_json_refuses_a_large_scalar_before_retaining_the_document() {
    let large = "x".repeat(128 * 1024);
    let mut writer = BoundedJson {
        bytes: Vec::new(),
        maximum: 32,
        exceeded: false,
    };
    assert!(serde_json::to_writer(&mut writer, &large).is_err());
    assert!(writer.exceeded);
    assert!(writer.bytes.len() <= 32);
    // The large scalar is one write; its body was never appended then checked.
    assert!(!writer.bytes.windows(32).any(|b| b == [b'x'; 32]));
}
#[test]
fn bounded_json_exact_and_short_writes_preserve_the_finite_prefix() {
    let mut exact = BoundedJson {
        bytes: Vec::new(),
        maximum: 5,
        exceeded: false,
    };
    serde_json::to_writer(&mut exact, &"abc").unwrap();
    assert_eq!(exact.bytes, br#""abc""#);
    assert!(!exact.exceeded);
    let mut short = BoundedJson {
        bytes: Vec::new(),
        maximum: 4,
        exceeded: false,
    };
    assert!(serde_json::to_writer(&mut short, &"abc").is_err());
    assert!(short.exceeded);
    assert!(short.bytes.len() <= 4);
    let previous = short.bytes.clone();
    assert!(short.write_all(&[0; 5]).is_err());
    assert_eq!(short.bytes, previous);
}
