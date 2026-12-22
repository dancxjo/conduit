//! No participant data. The owner supplies the Show and session facts.
#[path = "../../../../plots/live-conversation/proof/introduction.rs"]
mod proof;
use conduit_core::{StructuredInfoValue, StructuredInfoValueShape};
use conduit_plot::PreparedPortableExpressionEvaluator;
use proof::Evidence;

#[test]
fn name_entry_is_never_consent_and_only_the_reviewed_proposal_can_be_confirmed() {
    let program = super::program(
        include_str!("../../../../plots/live-conversation/familiarity-introduction.conduit"),
        "familiarity-introduction",
    );
    let mut evaluator = PreparedPortableExpressionEvaluator::new(&program).unwrap();
    let mut check = |evidence: Evidence<'_>, expected: &str| {
        let input = evidence.input(&program);
        let bytes = evaluator.evaluate(&input).unwrap();
        assert_eq!(bytes, program.evaluate(&input).unwrap());
        let output = StructuredInfoValue::from_canonical_bytes(bytes).unwrap();
        let StructuredInfoValueShape::Variant { tag, .. } = output.shape() else {
            panic!()
        };
        assert_eq!(tag, expected);
    };
    let reviewed = Evidence {
        action: "confirm",
        session_current: true,
        owner_current: true,
        private_view: true,
        participant_bound: true,
        name_valid: true,
        same_proposal: true,
        entry_revision: 7,
        interaction_revision: 8,
    };
    check(
        Evidence {
            action: "review",
            interaction_revision: 7,
            same_proposal: false,
            ..reviewed
        },
        "review_required",
    );
    check(
        Evidence {
            action: "decline",
            participant_bound: false,
            owner_current: false,
            name_valid: false,
            same_proposal: false,
            ..reviewed
        },
        "declined",
    );
    for denied in [
        Evidence {
            owner_current: false,
            ..reviewed
        },
        Evidence {
            action: "review",
            interaction_revision: 7,
            owner_current: false,
            ..reviewed
        },
        Evidence {
            session_current: false,
            ..reviewed
        },
        Evidence {
            private_view: false,
            ..reviewed
        },
        Evidence {
            participant_bound: false,
            ..reviewed
        },
        Evidence {
            name_valid: false,
            ..reviewed
        },
        Evidence {
            same_proposal: false,
            ..reviewed
        },
        Evidence {
            interaction_revision: 7,
            ..reviewed
        },
        Evidence {
            interaction_revision: 6,
            ..reviewed
        },
        Evidence {
            entry_revision: u64::MAX,
            interaction_revision: 0,
            ..reviewed
        },
        Evidence {
            action: "review",
            ..reviewed
        },
        Evidence {
            action: "decline",
            session_current: false,
            ..reviewed
        },
    ] {
        check(denied, "refused");
    }
    check(reviewed, "confirmed");
}
