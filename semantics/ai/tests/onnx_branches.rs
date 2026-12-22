use conduit_ai::onnx_metadata::{
    inspect_onnx, inspect_onnx_with_branches, OnnxMetadataRefusal as E,
};
use sha2::{Digest, Sha256};
#[path = "common/onnx_fixture.rs"]
mod fixture;
use fixture::*;

fn arm(op: &[u8], extra: &[u8]) -> Vec<u8> {
    [
        bytes(1, &bytes(4, op)),
        bytes(2, b"branch"),
        bytes(12, &port("out", 1, number(1, 4))),
        extra.to_vec(),
    ]
    .concat()
}
fn branch(name: &[u8], graph: &[u8]) -> Vec<u8> {
    bytes(
        5,
        &[bytes(6, graph), number(20, 5), bytes(1, name)].concat(),
    )
}
fn conditional(attributes: &[u8]) -> Vec<u8> {
    bytes(
        1,
        &[
            bytes(1, b"flag"),
            bytes(2, b"choice"),
            bytes(4, b"If"),
            attributes.to_vec(),
        ]
        .concat(),
    )
}
fn check(attributes: &[u8]) -> Result<Vec<String>, E> {
    let graph = model(&conditional(attributes));
    let sha = Sha256::digest(&graph).into();
    assert!(matches!(
        inspect_onnx(&graph, sha),
        Err(E::NestedGraph { .. })
    ));
    inspect_onnx_with_branches(&graph, sha)
        .map(|(_, ops)| ops.into_iter().map(|op| op.name).collect())
}

#[test]
fn inventory_requires_both_arms_and_preserves_flat_refusal() {
    let yes = branch(b"then_branch", &arm(b"Squeeze", &[]));
    let no = branch(b"else_branch", &arm(b"Identity", &[]));
    assert_eq!(
        check(&[no, yes.clone()].concat()).unwrap(),
        ["Add", "Identity", "If", "Squeeze"]
    );
    assert_eq!(check(&yes), Err(E::MissingField));
    assert_eq!(check(&[yes.clone(), yes].concat()), Err(E::DuplicateField));
}

#[test]
fn unchosen_arm_cannot_hide_graphs_or_storage() {
    let yes = branch(b"then_branch", &arm(b"Identity", &[]));
    let external = bytes(
        5,
        &[bytes(1, b"value"), number(20, 4), bytes(5, &number(14, 1))].concat(),
    );
    let constant = bytes(1, &[bytes(4, b"Constant"), external].concat());
    for (extra, expected) in [
        (constant, E::ExternalData),
        (conditional(&yes), E::Unsupported),
        (bytes(5, b"initializer"), E::Unsupported),
        (bytes(15, b"sparse"), E::Unsupported),
        (
            bytes(12, &port("other", 1, number(1, 4))),
            E::DuplicateField,
        ),
    ] {
        let no = branch(b"else_branch", &arm(b"Identity", &extra));
        assert_eq!(check(&[yes.clone(), no].concat()), Err(expected));
    }
}

#[test]
fn node_budget_is_shared_by_outer_graph_and_both_arms() {
    let node = bytes(1, &bytes(4, b"Identity"));
    let yes = branch(b"then_branch", &arm(b"Identity", &[]));
    // Add, If and one node in each arm account for the first four slots.
    for extra in [4092, 4093] {
        let no = branch(b"else_branch", &arm(b"Identity", &node.repeat(extra)));
        let result = check(&[yes.clone(), no].concat());
        if extra == 4092 {
            assert_eq!(result.unwrap(), ["Add", "Identity", "If"]);
        } else {
            assert_eq!(result, Err(E::Unsupported));
        }
    }
}

#[test]
fn conflicting_arm_element_types_refuse_even_when_one_side_is_unused() {
    let yes = branch(b"then_branch", &arm(b"Identity", &[]));
    let no = branch(
        b"else_branch",
        &[
            bytes(1, &bytes(4, b"Identity")),
            bytes(2, b"branch"),
            bytes(12, &port("out", 7, number(1, 4))),
        ]
        .concat(),
    );
    assert_eq!(check(&[yes, no].concat()), Err(E::Unsupported));
}
