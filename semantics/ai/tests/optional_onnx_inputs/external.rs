use super::*;
use conduit_ai::fixed_tensor_resource::AdmittedFixedTensorResource;
use external::{materialize, ExternalInitializer};
use OnnxMetadataRefusal as R;
#[path = "../common/admitted_tensor_fixture.rs"]
mod admitted;

fn weight(bytes: &[u8]) -> AdmittedFixedTensorResource {
    let tensor = admitted::tensor(&[(bytes.len() / 4) as u64], bytes);
    let grant = admitted::access(&tensor);
    AdmittedFixedTensorResource::adopt(tensor.into(), bytes.into(), &grant).unwrap()
}

fn binding<'a>(
    name: &'a str,
    location: &'a str,
    resource: &'a AdmittedFixedTensorResource,
) -> ExternalInitializer<'a> {
    ExternalInitializer {
        name,
        location,
        resource,
        sha256: Sha256::digest(resource.bytes()).into(),
    }
}
fn graph_with(fields: &[u8]) -> Vec<u8> {
    graph(9, &dynamic_type(), &dynamic_type(), fields)
}
fn tensor(name: &str, body: &[u8]) -> Vec<u8> {
    proto::bytes(
        5,
        &[
            proto::bytes(1, &[32]),
            proto::number(2, 1),
            proto::bytes(8, name.as_bytes()),
            body.to_vec(),
        ]
        .concat(),
    )
}
fn external_data(location: &str) -> Vec<u8> {
    let label = [
        proto::bytes(1, b"location"),
        proto::bytes(2, location.as_bytes()),
    ]
    .concat();
    [proto::bytes(13, &label), proto::number(14, 1)].concat()
}
fn prepare(
    input: &[u8],
    bindings: &[ExternalInitializer<'_>],
    expected: &[u8],
    budget: usize,
) -> Result<Vec<u8>, R> {
    let source = resource::resource(signature(ModelPortPresence::Required), input.to_vec());
    materialize(
        &source,
        Sha256::digest(input).into(),
        bindings,
        Sha256::digest(expected).into(),
        budget,
    )
}

#[test]
fn whole_admitted_tensors_reproduce_an_independently_pinned_inline_model() {
    let a = weight(&[0; 128]);
    let b = weight(&[1; 128]);
    let bindings = [binding("opt", "a.bin", &a), binding("weight", "b.bin", &b)];
    let input = graph_with(
        &[
            tensor("opt", &external_data("a.bin")),
            tensor("weight", &external_data("b.bin")),
        ]
        .concat(),
    );
    let inline = graph_with(
        &[
            tensor("opt", &proto::bytes(9, a.bytes())),
            tensor("weight", &proto::bytes(9, b.bytes())),
        ]
        .concat(),
    );
    assert_eq!(inspect(&input), Err(R::ExternalData));
    let output = prepare(&input, &bindings, &inline, inline.len()).unwrap();
    assert_eq!(output, inline);
    let model = bind(signature(ModelPortPresence::Required), output).unwrap();
    assert_eq!(model.input_default("gain").unwrap().1, a.bytes());
    assert_eq!(
        prepare(&input, &bindings, &inline, inline.len() - 1),
        Err(R::ByteBound)
    );
    assert_eq!(
        prepare(&input, &bindings[..1], &inline, inline.len()),
        Err(R::ExternalData)
    );
    assert_eq!(
        prepare(&input, &bindings, b"changed", inline.len()),
        Err(R::DigestMismatch)
    );
    let source = resource::resource(signature(ModelPortPresence::Required), input);
    assert_eq!(
        materialize(
            &source,
            [0; 32],
            &bindings,
            Sha256::digest(&inline).into(),
            inline.len()
        ),
        Err(R::DigestMismatch)
    );
}

#[test]
fn external_references_cannot_select_paths_ranges_or_unreviewed_bytes() {
    let a = weight(&[0; 128]);
    let wrong_shape = weight(&[0; 124]);
    let inline = graph_with(&tensor("opt", &proto::bytes(9, a.bytes())));
    for path in ["../weights", "/tmp/data", "a\\b", "https://host/data", "."] {
        let input = graph_with(&tensor("opt", &external_data(path)));
        assert_eq!(
            prepare(&input, &[binding("opt", path, &a)], &inline, 4096),
            Err(R::ExternalData)
        );
    }
    let input = graph_with(&tensor("opt", &external_data("a.bin")));
    let check = |binding| prepare(&input, &[binding], &inline, 4096);
    assert_eq!(
        check(binding("opt", "a.bin", &wrong_shape)),
        Err(R::InvalidDimension)
    );
    assert_eq!(check(binding("opt", "b.bin", &a)), Err(R::ExternalData));
    assert_eq!(check(binding("other", "a.bin", &a)), Err(R::ExternalData));
    let mut changed = binding("opt", "a.bin", &a);
    changed.sha256[0] ^= 1;
    assert_eq!(check(changed), Err(R::DigestMismatch));
    for (extra, reason) in [
        (proto::bytes(9, a.bytes()), R::Unsupported),
        (external_data("a.bin"), R::DuplicateField),
        (
            proto::bytes(
                13,
                &[proto::bytes(1, b"offset"), proto::bytes(2, b"4")].concat(),
            ),
            R::ExternalData,
        ),
    ] {
        let input = graph_with(&tensor("opt", &[external_data("a.bin"), extra].concat()));
        assert_eq!(
            prepare(&input, &[binding("opt", "a.bin", &a)], &inline, 4096),
            Err(reason)
        );
    }
}

#[test]
fn external_and_inline_initializers_cannot_claim_the_same_name() {
    let a = weight(&[0; 128]);
    let input = graph_with(
        &[
            tensor("weight", &proto::bytes(9, a.bytes())),
            tensor("weight", &external_data("a.bin")),
        ]
        .concat(),
    );
    assert_eq!(
        prepare(&input, &[binding("weight", "a.bin", &a)], b"", 4096),
        Err(R::DuplicateField)
    );
    let input = graph_with(&tensor("weight", &external_data("a.bin")));
    assert_eq!(
        prepare(
            &input,
            &[
                binding("weight", "a.bin", &a),
                binding("other", "a.bin", &a)
            ],
            b"",
            4096
        ),
        Err(R::DuplicateField)
    );
}
