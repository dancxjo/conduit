//! Prepare and run the authored two-state scan on the production std kernel.
use conduit_core::*;
mod common_source_recurrence;
#[path = "common_acoustic_timed/parent_kernel.rs"]
mod kernel;

const SOURCE: &str = include_str!("fixtures/two-state-belief.conduit");

fn message(ty: &StructuredInfoType, tag: &str, bytes: &[u8]) -> Vec<u8> {
    let StructuredInfoTypeShape::Variant { cases, .. } = ty.shape() else {
        panic!("belief message");
    };
    let case = cases.iter().find(|case| case.tag() == tag).unwrap();
    let payload = StructuredInfoValue::leaf(case.payload_type().clone(), bytes.to_vec()).unwrap();
    StructuredInfoValue::variant(ty.clone(), tag, payload)
        .unwrap()
        .canonical_bytes()
        .unwrap()
}

fn run(host: &HostAdvertisement, source: &str, prior: i32, gap: usize, hold: usize) {
    let common_source_recurrence::Fixture {
        plan,
        front,
        registry,
        ty,
    } = common_source_recurrence::prepare(
        host,
        source,
        "BeliefMessage",
        "belief/scan",
        "belief/combine",
        &format!("posterior({prior})"),
    );
    let items = [
        message(&ty, "observed", &[1]),
        message(&ty, "missing", &[]),
        message(&ty, "impossible", &[]),
        message(&ty, "observed", &[0]),
        message(&ty, "reset", &(-1_i32).to_le_bytes()),
        message(&ty, "missing", &[]),
        message(&ty, "reset", &1001_i32.to_le_bytes()),
        message(&ty, "reset", &500_i32.to_le_bytes()),
        message(&ty, "observed", &[0]),
    ];
    let prediction = 100 + 7 * prior / 10;
    let posterior = 3000 * prediction / (1000 + 2 * prediction);
    let expected = [
        message(&ty, "posterior", &posterior.to_le_bytes()),
        message(
            &ty,
            "prediction_only",
            &(100 + 7 * posterior / 10).to_le_bytes(),
        ),
        message(&ty, "zero_evidence", &[]),
        message(&ty, "zero_evidence", &[]),
        message(&ty, "invalid_input", &[]),
        message(&ty, "invalid_input", &[]),
        message(&ty, "invalid_input", &[]),
        message(&ty, "posterior", &500_i32.to_le_bytes()),
        message(&ty, "posterior", &214_i32.to_le_bytes()),
    ];
    assert_eq!(
        kernel::run(plan, &front, registry, &items, gap, hold),
        expected
    );
}

#[test]
fn bounded_belief_scan_retains_prediction_and_recovers_by_explicit_reset() {
    let host = conduit_std_host::StdHost::new();
    for (prior, gap, hold) in [
        (0, 0, 1),
        (400, 0, 1),
        (400, 3, 4),
        (650, 3, 4),
        (1000, 3, 4),
    ] {
        run(host.advertisement(), SOURCE, prior, gap, hold);
    }
}
