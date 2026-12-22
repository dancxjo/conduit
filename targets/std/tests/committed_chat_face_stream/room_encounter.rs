//! Physical proof using the same checked encounter and deadline as the owner.
use conduit_core::{ActivePlayId, ConfigurationValue};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    PortableExpressionProgram, ProfileCatalog, StartupCatalog,
};
use conduit_std_host::{
    body_execution::spoken_follow_up::{ActiveSpokenFollowUp, PreparedSpokenFollowUp},
    spoken_face_mask::{PreparedSpokenEncounter, SpokenEncounterTurn},
};
use conduit_text::AddressSet;
use std::time::Instant;

fn expression(source: &str, name: &str) -> PortableExpressionProgram {
    let checked =
        check_syntax_document(&parse_syntax_document(source), &StartupCatalog::new()).unwrap();
    let expanded =
        expand_canonical_plot_for_authoring(&checked, name, &ProfileCatalog::new()).unwrap();
    let ConfigurationValue::Text(hex) = &expanded.expanded.gears[0].configuration[0].value else {
        panic!("expected checked expression")
    };
    PortableExpressionProgram::from_canonical_hex(hex).unwrap()
}

pub(super) struct Encounter {
    pub(super) names: AddressSet,
    policy: PreparedSpokenEncounter,
    prepared: Option<PreparedSpokenFollowUp>,
    active: Option<ActiveSpokenFollowUp>,
}

impl Encounter {
    pub(super) fn prepare(full: &str) -> Self {
        let policy = expression(
            include_str!("../../../../plots/live-conversation/encounter.conduit"),
            "spoken-encounter",
        );
        let follow = expression(
            include_str!("../../../../plots/live-conversation/follow-up.conduit"),
            "spoken-follow-up",
        );
        Self {
            names: AddressSet::for_person("Pete", full, &["Hey Pete"]).unwrap(),
            policy: PreparedSpokenEncounter::prepare(&policy).unwrap(),
            prepared: Some(PreparedSpokenFollowUp::prepare(&follow).unwrap()),
            active: None,
        }
    }

    pub(super) fn turn(&mut self, play: &ActivePlayId, now: Instant) -> SpokenEncounterTurn<'_> {
        let follow = self
            .active
            .get_or_insert_with(|| self.prepared.take().unwrap().bind(play.clone()));
        SpokenEncounterTurn {
            addresses: &self.names,
            policy: &self.policy,
            current_follow_up: follow.current(play, now).unwrap(),
        }
    }

    pub(super) fn accepted(&mut self, play: &ActivePlayId, now: Instant) {
        self.active.as_mut().unwrap().admitted(play, now).unwrap();
    }
}
