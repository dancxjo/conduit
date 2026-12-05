//! Authored matching of reported pending facts to Current, never producer ACK.
//! No storage, authentication, retirement, replay or installed Body claim.
#[path = "../../../../architecture/plot/tests/common/allocation_probe.rs"]
mod allocation_probe;
#[global_allocator]
static ALLOCATOR: allocation_probe::Allocator = allocation_probe::Allocator;
#[path = "catalogue_match/fixture.rs"]
mod fixture;
use conduit_core as c;
use conduit_plot::PreparedPortableExpressionEvaluator as Evaluator;
use fixture::*;

#[test]
fn matching_returns_the_original_pending_facts_and_prepared_execution_never_allocates() {
    let program = program();
    assert_eq!(program.input_maximum_bytes, Some(8192));
    let mut evaluator = Evaluator::new(&program).unwrap();
    for (first, last, samples) in [
        (1, 1, 1),
        (7, 70, 64),
        (7, 9, 2),
        (1, u64::MAX, 64),
        (u64::MAX - 63, u64::MAX, 64),
        (u64::MAX, u64::MAX, 1),
    ] {
        let mut pending = Pending::new();
        pending.first = first;
        pending.last = last;
        pending.samples = samples;
        // Largest declared reported contexts still pass unchanged; their text
        // does not establish actual Host/Boot/Plan/Play custody.
        if samples == 64 {
            pending.producer = [
                "h".repeat(256),
                "b".repeat(256),
                "p".repeat(256),
                "x".repeat(256),
            ];
        }
        let input = input(&program, &pending, Some(&pending.catalogue));
        let expected = expected(&program, Some(&pending));
        let ((), cost) = allocation_probe::observe(|| {
            for _ in 0..4 {
                assert_eq!(evaluator.evaluate(&input).unwrap(), expected);
            }
        });
        assert_eq!(
            (
                cost.allocation_attempts,
                cost.allocations,
                cost.reallocations
            ),
            (0, 0, 0)
        );
        let value = c::StructuredInfoValue::from_canonical_bytes(&expected).unwrap();
        let c::StructuredInfoValueShape::Variant { tag, payload } = value.shape() else {
            panic!("optional pending")
        };
        assert_eq!(tag, "some");
        let pending_type = field(&program.input_type, "pending");
        assert_eq!(
            payload.canonical_bytes().unwrap(),
            pending_value(pending_type, &pending)
                .canonical_bytes()
                .unwrap()
        );
    }
}

#[test]
fn absent_foreign_and_metadata_alias_catalogues_never_match() {
    let program = program();
    let mut evaluator = Evaluator::new(&program).unwrap();
    let pending = Pending::new();
    let mut aliases = vec![None, Some(reference(8))];
    let mut changed = pending.catalogue.clone();
    changed.identity = c::ResourceSemanticIdentity::from_digest([4; 32]);
    aliases.push(Some(changed));
    let mut changed = pending.catalogue.clone();
    changed.lifetime.version = c::ResourceVersionIdentity::from_digest([5; 32]);
    aliases.push(Some(changed));
    let mut changed = pending.catalogue.clone();
    changed.extent.bytes += 1;
    aliases.push(Some(changed));
    let mut changed = pending.catalogue.clone();
    changed.extent.items = Some(2);
    aliases.push(Some(changed));
    let mut changed = pending.catalogue.clone();
    changed.content_profile = "fixture/other-content@1".into();
    aliases.push(Some(changed));
    let mut changed = pending.catalogue.clone();
    changed.access_class = "fixture/other-access@1".into();
    aliases.push(Some(changed));
    let mut changed = pending.catalogue.clone();
    changed.lifetime.expires_at = Some(c::TemporalInstant {
        ticks: 42,
        scale: c::TemporalScale::Milliseconds,
        clock_basis: "unix/utc@1".into(),
        resolution_ticks: 1,
        uncertainty_ticks: 0,
    });
    aliases.push(Some(changed));
    let none = expected(&program, None);
    for current in aliases {
        let input = input(&program, &pending, current.as_ref());
        assert_eq!(evaluator.evaluate(&input).unwrap(), none);
    }
    let mut pending = pending;
    pending.chunk = pending.catalogue.clone();
    assert_eq!(
        evaluator
            .evaluate(&input(&program, &pending, Some(&pending.catalogue)))
            .unwrap(),
        none
    );
}

#[test]
fn empty_context_and_invalid_ranges_are_rejected_without_eager_underflow() {
    let program = program();
    let mut evaluator = Evaluator::new(&program).unwrap();
    let none = expected(&program, None);
    for index in 0..4 {
        let mut pending = Pending::new();
        pending.producer[index].clear();
        assert_eq!(
            evaluator
                .evaluate(&input(&program, &pending, Some(&pending.catalogue)))
                .unwrap(),
            none
        );
    }
    for (first, last, samples) in [
        (0, 0, 1),
        (1, 2, 1),
        (9, 8, 1),
        (1, 1, 0),
        (1, 65, 65),
        (7, 9, 4),
        (u64::MAX, u64::MAX, 2),
    ] {
        let mut pending = Pending::new();
        pending.first = first;
        pending.last = last;
        pending.samples = samples;
        let input = input(&program, &pending, Some(&pending.catalogue));
        let ((), cost) =
            allocation_probe::observe(|| assert_eq!(evaluator.evaluate(&input).unwrap(), none));
        assert_eq!(
            (
                cost.allocation_attempts,
                cost.allocations,
                cost.reallocations
            ),
            (0, 0, 0)
        );
    }
    let pending = Pending::new();
    let mut malformed = input(&program, &pending, Some(&pending.catalogue));
    malformed.pop();
    assert!(evaluator.evaluate(&malformed).is_err());
    assert_eq!(
        evaluator
            .evaluate(&input(&program, &pending, Some(&pending.catalogue)))
            .unwrap(),
        expected(&program, Some(&pending))
    );
}
