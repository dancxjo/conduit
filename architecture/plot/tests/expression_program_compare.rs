//! Full canonical verification without a second retained program byte buffer.
use conduit_core::{kind_id, StructuredInfoType};
use conduit_plot::{
    PortableExpressionNode, PortableExpressionOperation, PortableExpressionProgram as Program,
};
#[path = "common/allocation_probe.rs"]
mod allocation_probe;
#[global_allocator]
static ALLOCATOR: allocation_probe::Allocator = allocation_probe::Allocator;
fn program() -> Program {
    let text = StructuredInfoType::leaf(kind_id("value/text")).unwrap();
    Program {
        input_type: StructuredInfoType::leaf(kind_id("value/u8")).unwrap(),
        input_maximum_bytes: None,
        output_type: text.clone(),
        root: PortableExpressionNode {
            value_type: text,
            operation: PortableExpressionOperation::Literal("x".repeat(64 * 1024)),
        },
    }
}
#[test]
fn canonical_decode_preserves_v2_v3_bytes_and_refuses_truncation_or_trailing_data() {
    for bound in [None, Some(1)] {
        let mut original = program();
        original.input_maximum_bytes = bound;
        let encoded = original.canonical_bytes().unwrap();
        let decoded = Program::from_canonical_bytes(&encoded).unwrap();
        assert_eq!(decoded, original);
        assert_eq!(decoded.canonical_bytes().unwrap(), encoded);
        assert!(Program::from_canonical_bytes(&encoded[..encoded.len() - 1]).is_err());
        let mut trailing = encoded.clone();
        trailing.push(0);
        assert!(Program::from_canonical_bytes(&trailing).is_err());
        let mut malformed = encoded;
        malformed[0] ^= 1;
        assert!(Program::from_canonical_bytes(&malformed).is_err());
    }
}
#[test]
fn decoding_large_literal_does_not_retain_a_second_program_sized_encoding() {
    let original = program();
    let encoded = original.canonical_bytes().unwrap();
    let (decoded, cost) =
        allocation_probe::observe(|| Program::from_canonical_bytes(&encoded).unwrap());
    assert_eq!(decoded, original);
    // The owned literal is required decoder output. Canonical verification may
    // use small nested Type scratch, but must not add another complete encoding.
    assert!(
        cost.peak_bytes < encoded.len() + 8192,
        "{cost:?} encoded={}",
        encoded.len()
    );
}

#[test]
fn reserved_hex_output_is_recomputed_exactly_without_growing_its_owner() {
    let original = program();
    let expected = original.canonical_hex().unwrap();
    let mut storage = String::with_capacity(expected.len());
    storage.push_str("caller text must not be trusted");
    let pointer = storage.as_ptr();
    let capacity = storage.capacity();
    let actual = original.canonical_hex_with_storage(storage).unwrap();
    assert_eq!(actual, expected);
    assert_eq!(actual.as_ptr(), pointer);
    assert_eq!(actual.capacity(), capacity);
    assert!(matches!(
        original.canonical_hex_with_storage(String::new()),
        Err(conduit_plot::PortableExpressionProgramRefusal::TooLarge)
    ));
    assert_eq!(
        conduit_plot::portable_expression_definition(&original, conduit_core::PortTemporal::Value)
            .unwrap(),
        conduit_plot::portable_expression_definition_with_storage(
            &original,
            conduit_core::PortTemporal::Value,
            actual
        )
        .unwrap()
    );
}

#[test]
fn unqualified_bindings_keep_the_pre_qualification_wire_tags() {
    // Independent framing from dev before the qualified arithmetic operation.
    // A binding of the input followed by a read of local zero uses 14, 0, 15.
    let ty = StructuredInfoType::leaf(kind_id("value/u8")).unwrap();
    let bytes = ty.canonical_bytes().unwrap();
    let mut framed = (bytes.len() as u64).to_le_bytes().to_vec();
    framed.extend_from_slice(&bytes);
    for bound in [None, Some(1u32)] {
        let mut original = match bound {
            None => b"conduit.pure-expression.program.v2".to_vec(),
            Some(maximum) => {
                let mut header = b"conduit.pure-expression.program.v3".to_vec();
                header.extend_from_slice(&maximum.to_le_bytes());
                header
            }
        };
        original.extend_from_slice(&framed); // input
        original.extend_from_slice(&framed); // output
        for tag in [14, 0, 15] {
            original.extend_from_slice(&framed);
            original.push(tag);
        }
        original.extend_from_slice(&0u16.to_le_bytes());
        let decoded = Program::from_canonical_bytes(&original).unwrap();
        assert_eq!(decoded.input_maximum_bytes, bound);
        let PortableExpressionOperation::Binding { initializer, body } = &decoded.root.operation
        else {
            panic!("binding tag was reassigned")
        };
        assert_eq!(initializer.operation, PortableExpressionOperation::Input);
        assert_eq!(body.operation, PortableExpressionOperation::Local(0));
        assert_eq!(decoded.canonical_bytes().unwrap(), original);
    }
}

#[test]
fn unqualified_physical_addition_preserves_its_original_wire_and_result() {
    use conduit_core::{Quantity, FREQUENCY_INFO_ID, QUANTITY_ENCODED_LEN};
    // Legacy physical expression framing before the qualified operation was
    // added. Build ". + ." directly, without using the current node encoder.
    let ty = StructuredInfoType::leaf(kind_id(FREQUENCY_INFO_ID))
        .unwrap()
        .canonical_bytes()
        .unwrap();
    let mut field = (ty.len() as u64).to_le_bytes().to_vec();
    field.extend_from_slice(&ty);
    let input = Quantity::parse_plot_literal("0.5Hz").unwrap().encode();
    let expected = Quantity::parse_plot_literal("1Hz").unwrap().encode();
    for bounded in [false, true] {
        let mut wire = if bounded {
            let mut bytes = b"conduit.pure-expression.program.v3".to_vec();
            bytes.extend_from_slice(&(QUANTITY_ENCODED_LEN as u32).to_le_bytes());
            bytes
        } else {
            b"conduit.pure-expression.program.v2".to_vec()
        };
        for _ in 0..3 {
            wire.extend_from_slice(&field); // input, output, physical root
        }
        wire.extend_from_slice(&[4, 3, 0]); // binary, add, no proof flag
        for _ in 0..2 {
            wire.extend_from_slice(&field);
            wire.push(0); // input
        }
        let program = Program::from_canonical_bytes(&wire).unwrap();
        assert_eq!(program.canonical_bytes().unwrap(), wire);
        assert_eq!(program.evaluate(&input).unwrap(), expected);
    }
}
