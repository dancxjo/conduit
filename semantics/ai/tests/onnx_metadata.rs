use conduit_ai::onnx_metadata::{inspect_onnx, OnnxDimension, OnnxMetadataRefusal};
use conduit_data::TensorElement;
use sha2::{Digest, Sha256};

#[path = "common/onnx_fixture.rs"]
mod fixture;
use fixture::{bytes, model, model_with_versions, number, port};

fn inspect(bytes: &[u8]) -> Result<conduit_ai::onnx_metadata::OnnxMetadata, OnnxMetadataRefusal> {
    inspect_onnx(bytes, Sha256::digest(bytes).into())
}

#[test]
fn mixed_named_inputs_keep_exact_types_and_symbolic_dimensions() {
    let metadata = inspect(&model(&[])).expect("finite metadata");
    assert_eq!(metadata.inputs.len(), 2);
    assert_eq!(metadata.inputs[0].name, "tokens");
    assert_eq!(metadata.inputs[0].element, TensorElement::I64);
    assert_eq!(
        metadata.inputs[0].dimensions,
        [OnnxDimension::Symbol("sequence".into())]
    );
    assert_eq!(metadata.inputs[1].element, TensorElement::F32);
    assert_eq!(metadata.outputs[0].dimensions, [OnnxDimension::Fixed(4)]);
    assert_eq!(metadata.opsets, [(String::new(), 18)]);
}

#[test]
fn altered_digest_duplicate_names_and_external_storage_refuse() {
    let original = model(&[]);
    assert_eq!(
        inspect_onnx(&original, [0; 32]),
        Err(OnnxMetadataRefusal::DigestMismatch)
    );
    let duplicate = bytes(11, &port("tokens", 7, number(1, 1)));
    assert_eq!(
        inspect(&model(&duplicate)),
        Err(OnnxMetadataRefusal::DuplicateField)
    );
    for tensor in [number(14, 1), bytes(13, &bytes(1, b"location"))] {
        assert_eq!(
            inspect(&model(&bytes(5, &tensor))),
            Err(OnnxMetadataRefusal::ExternalData)
        );
    }
    // An attribute without a declared type and payload remains unsupported.
    assert_eq!(
        inspect(&model(&bytes(1, &bytes(5, &[])))),
        Err(OnnxMetadataRefusal::Unsupported)
    );
}

#[test]
fn malformed_shapes_types_and_port_bounds_refuse() {
    for (port, expected) in [
        (
            port("bad", 1, number(1, 0)),
            OnnxMetadataRefusal::InvalidDimension,
        ),
        (
            port("bad", 1, number(1, u64::MAX)),
            OnnxMetadataRefusal::InvalidDimension,
        ),
        (
            port("bad", 8, number(1, 1)),
            OnnxMetadataRefusal::Unsupported,
        ),
        (port("", 1, number(1, 1)), OnnxMetadataRefusal::InvalidName),
    ] {
        assert_eq!(inspect(&model(&bytes(11, &port))), Err(expected));
    }
    let many = (0..30)
        .flat_map(|i| bytes(11, &port(&format!("extra-{i}"), 1, number(1, 1))))
        .collect::<Vec<_>>();
    assert_eq!(inspect(&model(&many)), Err(OnnxMetadataRefusal::PortBound));
    assert_eq!(inspect(&[58, 255]), Err(OnnxMetadataRefusal::Malformed));
}

#[test]
fn ir_and_opset_versions_are_positive_signed_integers() {
    for version in [0, i64::MAX as u64 + 1, u64::MAX] {
        assert_eq!(
            inspect(&model_with_versions(version, 18, &[])),
            Err(OnnxMetadataRefusal::InvalidVersion)
        );
        assert_eq!(
            inspect(&model_with_versions(9, version, &[])),
            Err(OnnxMetadataRefusal::InvalidVersion)
        );
    }
}

#[test]
fn explicit_scalar_shape_differs_from_missing_shape_and_zero_dimension() {
    let scalar = [
        bytes(1, b"scalar"),
        bytes(2, &bytes(1, &[number(1, 7), bytes(2, &[])].concat())),
    ]
    .concat();
    let metadata = inspect(&model(&bytes(11, &scalar))).unwrap();
    assert!(metadata.inputs.last().unwrap().dimensions.is_empty());
    let unknown_tensor = number(1, 7);
    let unknown = [bytes(1, b"unknown"), bytes(2, &bytes(1, &unknown_tensor))].concat();
    assert_eq!(
        inspect(&model(&bytes(11, &unknown))),
        Err(OnnxMetadataRefusal::MissingField)
    );
    assert_eq!(
        inspect(&model(&bytes(11, &port("zero", 7, number(1, 0))))),
        Err(OnnxMetadataRefusal::InvalidDimension)
    );
}

#[test]
fn node_attributes_admit_inline_values_and_reject_hidden_resources() {
    let attribute = |kind, payload: Vec<u8>| {
        model(&bytes(
            1,
            &bytes(5, &[bytes(1, b"axes"), number(20, kind), payload].concat()),
        ))
    };
    assert!(inspect(&attribute(2, number(3, 1))).is_ok());
    assert!(inspect(&attribute(6, bytes(7, &[0; 4]))).is_ok());
    for (kind, payload) in [
        (6, bytes(7, &[0; 3])),
        (7, bytes(8, &[128])),
        (7, bytes(8, &[255; 10])),
        (7, [bytes(8, &[0; 65536]), number(8, 1)].concat()),
    ] {
        assert_eq!(
            inspect(&attribute(kind, payload)),
            Err(OnnxMetadataRefusal::Malformed)
        );
    }
    assert!(inspect(&attribute(7, bytes(8, &[1, 2, 3]))).is_ok());
    assert!(inspect(&attribute(7, [number(8, 1), number(8, 2)].concat())).is_ok());
    assert_eq!(
        inspect(&attribute(2, [number(3, 1), bytes(6, &[])].concat())),
        Err(OnnxMetadataRefusal::NestedGraph {
            node: 1,
            attribute: 0
        })
    );
    assert_eq!(
        inspect(&attribute(4, bytes(5, &bytes(13, &bytes(1, b"location"))))),
        Err(OnnxMetadataRefusal::ExternalData)
    );
    assert!(inspect(&attribute(4, bytes(5, &number(2, 1)))).is_ok());
    assert_eq!(
        inspect(&attribute(4, bytes(5, &number(14, 1)))),
        Err(OnnxMetadataRefusal::ExternalData)
    );
    assert_eq!(
        inspect(&attribute(5, bytes(6, &[]))),
        Err(OnnxMetadataRefusal::NestedGraph {
            node: 1,
            attribute: 0
        })
    );
    assert_eq!(
        inspect(&attribute(2, bytes(5, &number(2, 1)))),
        Err(OnnxMetadataRefusal::Unsupported)
    );
}

#[test]
fn nested_graphs_refuse_at_exact_wire_positions_before_operator_inventory() {
    use conduit_ai::onnx_metadata::inspect_onnx_operators;
    // The shared model already starts with Add at node zero.
    let first = bytes(1, &bytes(4, b"Identity"));
    let scalar = bytes(
        5,
        &[bytes(1, b"axis"), number(20, 2), number(3, 0)].concat(),
    );
    for (field, kind) in [(6, 5), (11, 10)] {
        let nested = bytes(
            5,
            &[bytes(field, &first), bytes(1, b"branch"), number(20, kind)].concat(),
        );
        let branch = bytes(1, &[bytes(4, b"If"), scalar.clone(), nested].concat());
        let graph = model(&[first.clone(), branch].concat());
        let expected = OnnxMetadataRefusal::NestedGraph {
            node: 2,
            attribute: 1,
        };
        assert_eq!(inspect(&graph), Err(expected.clone()));
        assert_eq!(
            inspect_onnx_operators(&graph, Sha256::digest(&graph).into()),
            Err(expected)
        );
        assert_eq!(
            inspect_onnx_operators(&graph, [0; 32]),
            Err(OnnxMetadataRefusal::DigestMismatch)
        );
    }
}
