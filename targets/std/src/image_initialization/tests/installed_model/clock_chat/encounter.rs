//! Test bridge from the selected address detector and the owner's current
//! encounter to the checked Plot. No transcript is rewritten for Chat.
use conduit_core::{
    ConfigurationValue, StructuredFieldValue, StructuredInfoTypeShape, StructuredInfoValue,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    PortableExpressionProgram, ProfileCatalog, StartupCatalog,
};
use conduit_text::{AddressDetection, AddressSet};

const SOURCE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../plots/live-conversation/encounter.conduit"
));

pub(super) struct Encounter {
    program: PortableExpressionProgram,
    pub(super) policy: crate::spoken_face_mask::PreparedSpokenEncounter,
}

impl Encounter {
    fn program(source: &str) -> PortableExpressionProgram {
        let checked =
            check_syntax_document(&parse_syntax_document(source), &StartupCatalog::new()).unwrap();
        let expanded = expand_canonical_plot_for_authoring(
            &checked,
            "spoken-encounter",
            &ProfileCatalog::new(),
        )
        .unwrap();
        let ConfigurationValue::Text(hex) = &expanded.expanded.gears[0].configuration[0].value
        else {
            panic!("expected expression")
        };
        PortableExpressionProgram::from_canonical_hex(hex).unwrap()
    }

    pub(super) fn prepare(source: &str) -> Self {
        let program = Self::program(source);
        let policy = crate::spoken_face_mask::PreparedSpokenEncounter::prepare(&program).unwrap();
        Self { program, policy }
    }

    pub(super) fn selected() -> Self {
        Self::prepare(SOURCE)
    }

    pub(super) fn accepts(
        &mut self,
        names: &AddressSet,
        text: Option<&str>,
        follow_up: bool,
    ) -> bool {
        let detection = text.map(|line| names.detect(line).unwrap());
        let StructuredInfoTypeShape::Record { fields, .. } = self.program.input_type.shape() else {
            panic!()
        };
        let input = StructuredInfoValue::record(
            self.program.input_type.clone(),
            fields
                .iter()
                .map(|field| {
                    let value = match field.name() {
                        "addressed" => matches!(detection, Some(AddressDetection::Addressed(_))),
                        "current_follow_up" => follow_up,
                        "user_event" => text.is_some(),
                        _ => panic!("unbound encounter field"),
                    };
                    let leaf = StructuredInfoValue::leaf(
                        field.value_type().clone(),
                        vec![u8::from(value)],
                    )
                    .unwrap();
                    StructuredFieldValue::new(field.name(), leaf).unwrap()
                })
                .collect(),
        )
        .unwrap()
        .canonical_bytes()
        .unwrap();
        let result = [u8::from(text.is_some_and(|line| {
            self.policy
                .accepts(names.detect_borrowed(line).unwrap().is_some(), follow_up)
        }))];
        assert_eq!(self.program.evaluate(&input).unwrap(), result);
        result == [1]
    }
}

#[test]
fn spoken_encounter_requires_address_until_follow_up_and_preserves_echo_exclusion() {
    let mut policy = Encounter::selected();
    let names = AddressSet::new(&["Pete", "Pete Oakesworth"]).unwrap();
    for line in [
        "Pete, what time is it?",
        "Pete Oakesworth! What time is it?",
    ] {
        assert!(policy.accepts(&names, Some(line), false));
    }
    for line in [
        "Peter, what time is it?",
        "Oakesworth, what time is it?",
        "Buddy, what time is it?",
        "What time is it?",
    ] {
        assert!(!policy.accepts(&names, Some(line), false));
    }
    let alias = AddressSet::new(&["Pete", "Pete Oakesworth", "Buddy"]).unwrap();
    assert!(policy.accepts(&alias, Some("Buddy, what time is it?"), false));
    assert!(!policy.accepts(&names, None, true));
    let follow = Some("What are you doing right now?");
    assert!(policy.accepts(&names, follow, true));
    assert!(!policy.accepts(&names, follow, false));
    let mut strict =
        Encounter::prepare(&SOURCE.replace("(.addressed || .current_follow_up)", ".addressed"));
    assert!(!strict.accepts(&names, follow, true));
    assert!(strict.accepts(&names, Some("Pete, what time is it?"), false));
}

#[test]
fn spoken_encounter_refuses_unbound_inputs_and_cannot_authorize_echo() {
    use crate::spoken_face_mask::{PreparedSpokenEncounter, SpokenFaceRefusal};
    for source in [
        SOURCE.replace("current_follow_up", "unrelated"),
        SOURCE.replace(".user_event &&", ".user_event ||"),
    ] {
        assert!(matches!(
            PreparedSpokenEncounter::prepare(&Encounter::program(&source)),
            Err(SpokenFaceRefusal::InvalidValue)
        ));
    }
}
