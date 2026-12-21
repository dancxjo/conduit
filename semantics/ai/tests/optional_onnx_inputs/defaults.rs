use super::*;
use conduit_ai::ModelTensorNumericPolicy;

fn initializer(dims: &[u8], dtype: u64, raw: &[u8], extra: &[u8]) -> Vec<u8> {
    proto::bytes(
        5,
        &[
            dims,
            &proto::number(2, dtype),
            &proto::bytes(8, b"opt"),
            &proto::bytes(9, raw),
            extra,
        ]
        .concat(),
    )
}
fn model(default: &[u8]) -> Vec<u8> {
    graph(9, &dynamic_type(), &dynamic_type(), default)
}

#[test]
fn default_borrows_exact_admitted_bytes_without_relaxing_required_presence() {
    let raw = [(-0.0f32).to_le_bytes(), 1.5f32.to_le_bytes()].concat();
    for dims in [proto::number(1, 2), proto::bytes(1, &[2])] {
        let bytes = model(&initializer(&dims, 1, &raw, &[]));
        let admitted = bind(signature(ModelPortPresence::Required), bytes).unwrap();
        let (shape, data) = admitted.input_default("gain").unwrap();
        assert_eq!(shape, [2]);
        assert_eq!(data, raw);
        assert!(admitted
            .resource()
            .bytes()
            .as_ptr_range()
            .contains(&data.as_ptr()));
        assert_eq!(
            admitted.metadata().input_defaults[0].raw_sha256,
            <[u8; 32]>::from(Sha256::digest(&raw))
        );
        assert_eq!(admitted.input_default("opt"), None);
        assert_eq!(admitted.input_default("identifiers"), None);
        assert_eq!(
            admitted.validate_named_inputs(&inputs(2, None)),
            Err(ImportedOnnxTensorRefusal::Semantic(
                ModelTensorIoRefusal::MissingPort
            ))
        );
        admitted.validate_named_inputs(&inputs(3, Some(3))).unwrap();
    }
}

#[test]
fn reject_malformed_or_ambiguous_graph_defaults() {
    use OnnxMetadataRefusal as R;
    let dims = proto::number(1, 1);
    let value = initializer(&dims, 1, &[0; 4], &[]);
    for (extra, expected) in [
        ([value.clone(), value.clone()].concat(), R::DuplicateField),
        (
            initializer(&dims, 1, &[0; 4], &proto::bytes(9, &[0; 4])),
            R::DuplicateField,
        ),
        (
            initializer(&dims, 1, &[0; 4], &proto::number(14, 1)),
            R::ExternalData,
        ),
        (
            initializer(&dims, 1, &[0; 4], &proto::bytes(4, &[0; 4])),
            R::Unsupported,
        ),
        (initializer(&dims, 7, &[0; 8], &[]), R::Unsupported),
        (initializer(&dims, 1, &[0; 3], &[]), R::ByteBound),
        (
            initializer(&proto::bytes(1, &[0x80]), 1, &[0; 4], &[]),
            R::Malformed,
        ),
        (
            initializer(&proto::bytes(1, &[1, 1]), 1, &[0; 4], &[]),
            R::InvalidDimension,
        ),
        (initializer(&[], 1, &[0; 4], &[]), R::InvalidDimension),
    ] {
        assert_eq!(inspect(&model(&extra)), Err(expected));
    }
    assert_eq!(
        inspect(&graph(
            9,
            &optional(&dynamic_type()),
            &dynamic_type(),
            &value
        )),
        Err(R::Unsupported)
    );
}

#[test]
fn defaults_must_fit_semantic_axes_and_numeric_policy() {
    let wide = model(&initializer(&proto::number(1, 33), 1, &[0; 132], &[]));
    assert_eq!(
        bind(signature(ModelPortPresence::Required), wide).err(),
        Some(ImportedOnnxRefusal::Dimension)
    );
    let nan = model(&initializer(
        &proto::number(1, 1),
        1,
        &f32::NAN.to_le_bytes(),
        &[],
    ));
    assert!(bind(signature(ModelPortPresence::Required), nan.clone()).is_ok());
    let strict = signature_with_policy(
        ModelPortPresence::Required,
        ModelTensorNumericPolicy::FiniteOnly,
    );
    assert_eq!(
        bind(strict, nan).err(),
        Some(ImportedOnnxRefusal::DefaultNumericPolicy)
    );
}
