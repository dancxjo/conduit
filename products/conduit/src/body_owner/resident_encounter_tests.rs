//! The owner supplies continuity from its retained Play and monotonic clock.
use super::{host, Owner};
use conduit_plot::PortableExpressionProgram;
use host::body_execution::spoken_follow_up::{ActiveSpokenFollowUp, PreparedSpokenFollowUp};
use host::spoken_face_mask::{PreparedSpokenEncounter, SpokenEncounterTurn};
use std::time::Instant;

const FOLLOW: &str = include_str!("../../../../plots/live-conversation/follow-up.conduit");
const ENCOUNTER: &str = include_str!("../../../../plots/live-conversation/encounter.conduit");

fn program(source: &str, entry: &str) -> PortableExpressionProgram {
    let expanded = crate::plot_source::parse(source)
        .unwrap()
        .expand_named_for_authoring(entry)
        .unwrap();
    let [gear] = expanded.expanded.gears.as_slice() else {
        panic!("expected one expression")
    };
    let conduit_core::ConfigurationValue::Text(hex) = &gear.configuration[0].value else {
        panic!("expected checked program")
    };
    PortableExpressionProgram::from_canonical_hex(hex).unwrap()
}

pub(super) struct Encounter<F> {
    policy: PreparedSpokenEncounter,
    names: conduit_text::AddressSet,
    follow: F,
}

impl Encounter<PreparedSpokenFollowUp> {
    pub(super) fn new(owner: &Owner, given: &str, aliases: &[&str]) -> Self {
        let name = &owner.session.evidence().friendly_name;
        Self {
            policy: PreparedSpokenEncounter::prepare(&program(ENCOUNTER, "spoken-encounter"))
                .unwrap(),
            names: conduit_text::AddressSet::for_person(given, name.as_str(), aliases).unwrap(),
            follow: PreparedSpokenFollowUp::prepare(&program(FOLLOW, "spoken-follow-up")).unwrap(),
        }
    }

    pub(super) fn bind(self, owner: &Owner) -> Encounter<ActiveSpokenFollowUp> {
        Encounter {
            policy: self.policy,
            names: self.names,
            follow: self.follow.bind(owner.current_play_id().unwrap().clone()),
        }
    }
}

impl Encounter<ActiveSpokenFollowUp> {
    pub(super) fn turn(&mut self, owner: &Owner) -> SpokenEncounterTurn<'_> {
        SpokenEncounterTurn {
            policy: &self.policy,
            addresses: &self.names,
            current_follow_up: self
                .follow
                .current(owner.current_play_id().unwrap(), Instant::now())
                .unwrap(),
        }
    }

    pub(super) fn admitted(&mut self, owner: &Owner) {
        self.follow
            .admitted(owner.current_play_id().unwrap(), Instant::now())
            .unwrap();
    }
}

#[test]
fn spoken_follow_up_is_source_timed_and_play_scoped() {
    use host::body_execution::spoken_follow_up::FollowUpRefusal;
    use std::time::Duration;
    let play: conduit_core::ActivePlayId = "play/current".into();
    let other = "play/other".into();
    let start = Instant::now();
    assert!(matches!(
        PreparedSpokenFollowUp::prepare(&program(ENCOUNTER, "spoken-encounter")),
        Err(FollowUpRefusal::Contract)
    ));
    for (source, limit) in [
        (FOLLOW.to_string(), 30000),
        (FOLLOW.replace("30000", "1250"), 1250),
    ] {
        let mut state = PreparedSpokenFollowUp::prepare(&program(&source, "spoken-follow-up"))
            .unwrap()
            .bind(play.clone());
        let before = start + Duration::from_millis(limit - 1);
        let end = start + Duration::from_millis(limit);
        assert!(!state.current(&play, start).unwrap());
        assert!(state.admitted(&other, start).is_err());
        state.admitted(&play, start).unwrap();
        assert!(!state.current(&other, before).unwrap());
        assert!(state.current(&play, before).unwrap());
        assert!(!state.current(&play, end).unwrap());
        assert_eq!(
            state.current(&play, before),
            Err(FollowUpRefusal::ClockRegression)
        );
        assert_eq!(
            state.admitted(&play, before),
            Err(FollowUpRefusal::ClockRegression)
        );
        assert!(!state.current(&play, end).unwrap());
        state.admitted(&play, end).unwrap();
        assert_eq!(
            state.current(&play, before),
            Err(FollowUpRefusal::ClockRegression)
        );
        assert!(state.current(&play, end).unwrap());
    }
}
