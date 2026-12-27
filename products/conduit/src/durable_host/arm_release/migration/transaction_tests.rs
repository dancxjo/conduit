use super::super::tests::setup;
use super::*;

#[test]
fn interrupted_pairs_restore_only_before_selector_commit_and_never_infer_success() {
    for phase in 0..4 {
        let f = membership::producer_fixture();
        membership::complete_fixture_join(&f).unwrap();
        let state = &f.root;
        let (mut options, next) = setup(state, f.verifying_key());
        let review = Review::open(&options).unwrap();
        {
            let _locks = locked(state).unwrap();
            let (before, legacy) = checked_predecessor(&options, &review).unwrap();
            let after =
                Pair::destination(state, &replacement(state, legacy, &next).unwrap()).unwrap();
            fence(&options, before).unwrap();
            if phase >= 1 {
                write(state, UNIT, &after.unit).unwrap();
            }
            if phase >= 2 {
                write(state, SELECTOR, &after.selector).unwrap();
            }
            if phase == 3 {
                write(state, UNIT, b"foreign").unwrap();
            }
        }
        let _locks = locked(state).unwrap();
        assert!(read_installation(&state.join(SELECTOR)).is_err());
        assert!(checked_predecessor(&options, &review).is_err());
        let ordinary = Reviewed {
            manifest_name: "not-a-legacy-proof".into(),
        };
        assert!(recover(&ordinary, state, &next).is_err());
        options.recover_interrupted = true;
        let pin = options.review_sha256.clone();
        options.review_sha256 = digest(b"another review");
        assert!(Pair::predecessor(&options).is_err());
        options.review_sha256 = pin;
        let (before, legacy) = checked_predecessor(&options, &review).unwrap();
        let after = Pair::destination(state, &replacement(state, legacy, &next).unwrap()).unwrap();
        let result = select(&options, before, after);
        if phase == 3 {
            assert!(result.is_err());
            assert!(require_no_pending(state).is_err());
            assert_eq!(fs::read(state.join(UNIT)).unwrap(), b"foreign");
        } else {
            result.unwrap();
            let selected = read_installation(&state.join(SELECTOR)).unwrap();
            assert_eq!(
                selected.release_bundle_sha256 == next.bundle_sha256,
                phase == 2
            );
            let current = Pair::read(state).unwrap();
            assert_eq!(
                current.unit,
                linux_service_definition(state, &selected)
                    .unwrap()
                    .into_bytes()
            );
            if phase < 2 {
                assert_eq!(digest(&current.selector), review.selector_sha256);
                assert_eq!(digest(&current.unit), review.unit_sha256);
            }
            assert!(Pair::predecessor(&options).is_err());
        }
    }
}
