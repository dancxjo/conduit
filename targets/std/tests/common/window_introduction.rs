//! Synthetic graphical interactions. No participant or real microphone.
use super::scanout;
use conduit_face::*;
use conduitos::{native_face_mask::NativeFaceMask, native_face_scene::FaceControl};

#[derive(Clone, Copy)]
enum Purpose<'a> {
    Enroll,
    Correct {
        slot: usize,
        previous: &'a str,
        binding_revision: u64,
    },
}

fn form(session: &str, revision: u64, proposed: Option<&str>, purpose: Purpose<'_>) -> Face {
    let context = scanout::context();
    let action = |id: &str, name: &str, arguments| FaceAction {
        identity: id.into(),
        intent: id.into(),
        target: session.into(),
        name: name.into(),
        arguments,
        disclosure: FaceDisclosureLevel::CurrentAction,
        availability: FaceActionAvailability::Available,
    };
    let (title, prompt) = match purpose {
        Purpose::Enroll => (
            "Voice introduction",
            "Choose a private display name.".to_owned(),
        ),
        Purpose::Correct { previous, .. } => (
            "Correct display name",
            format!("Choose a replacement for {previous}."),
        ),
    };
    let (role, text, primary) = match proposed {
        None => (
            FaceRole::TextEntry,
            prompt,
            action(
                "review",
                "Review name",
                vec![
                    FaceActionArgument::text("name".into(), "Display name".into(), 1, 64).unwrap(),
                ],
            ),
        ),
        Some(name) => match purpose {
            Purpose::Correct {
                previous,
                slot,
                binding_revision,
            } => (
                FaceRole::Item,
                format!("Change {previous} to {name}? Voice samples stay unchanged."),
                action(
                    &format!("correct/{slot}/{binding_revision}"),
                    "Confirm name change",
                    vec![],
                ),
            ),
            Purpose::Enroll => (
                FaceRole::Item,
                format!(
                    "Remember my voice locally as {name}. Save voice features, not recordings."
                ),
                action("confirm", "Confirm local enrollment", vec![]),
            ),
        },
    };
    Face::new_with_semantics(
        revision,
        FaceBasis {
            body_id: Some(context.body_id),
            wake_id: Some(context.wake_id),
            source_document_id: None,
            checked_plot_id: None,
            expanded_plot_id: None,
            plan_id: None,
            active_play_id: None,
            sign_ids: vec![],
        },
        vec![
            FaceSubject {
                identity: "body".into(),
                role: FaceRole::Body,
                name: context.display_name,
            },
            FaceSubject {
                identity: session.into(),
                role,
                name: title.into(),
            },
        ],
        vec![FaceRelationship {
            source: "body".into(),
            target: session.into(),
            kind: FaceRelationshipKind::Contains,
        }],
        vec![],
        vec![FaceText {
            subject: session.into(),
            text,
        }],
        vec![primary, action("decline", "Decline", vec![])],
        vec![],
    )
    .unwrap()
}

fn select(
    mask: &NativeFaceMask,
    index: usize,
    name: Option<&str>,
    sequence: u64,
) -> FaceInteraction {
    let scene = mask.scene().unwrap();
    let args = name
        .into_iter()
        .map(|s| FaceInteractionArgument {
            name: "name".into(),
            value_kind: UTF8_TEXT_VALUE_KIND.into(),
            value: s.as_bytes().to_vec(),
        })
        .collect();
    scene
        .interaction(
            &scene.face().identity,
            scene.face().revision,
            FaceControl {
                action: index,
                argument: None,
            },
            mask.show().unwrap(),
            args,
            sequence,
        )
        .unwrap()
}

#[path = "../replan_common/expression.rs"]
#[allow(dead_code)]
mod installed;
#[path = "../../../../plots/live-conversation/proof/introduction.rs"]
mod proof;

fn decide(
    case: &mut installed::Case,
    program: &conduit_plot::PortableExpressionProgram,
    evidence: proof::Evidence<'_>,
) -> String {
    use conduit_core::{ConnectionTrack, StructuredInfoValue, StructuredInfoValueShape};
    let mut output = installed::Outputs::default();
    let input = conduit_std_host::ExternalForeInput {
        front_port_id: "evidence".into(),
        track: ConnectionTrack::Payload,
        bytes: evidence.input(program),
    };
    let report = case
        .host
        .run_external_plot_to(
            case.previous.fragments[0].clone(),
            &[input],
            &mut output,
            &mut std::io::sink(),
            &mut installed::NoTimer,
        )
        .unwrap();
    assert!(matches!(
        report.observations.last().map(|item| &item.kind),
        Some(conduit_core::ObservationKind::PlanTerminal {
            disposition: conduit_core::TerminalDisposition::Completed
        })
    ));
    let [item] = output.0.as_slice() else {
        panic!()
    };
    assert_eq!(item.front_port_id.as_str(), "decision");
    assert_eq!(item.track, ConnectionTrack::Payload);
    let value = StructuredInfoValue::from_canonical_bytes(&item.bytes).unwrap();
    let StructuredInfoValueShape::Variant { tag, .. } = value.shape() else {
        panic!()
    };
    tag.to_owned()
}

pub(super) struct Decisions {
    sessions: [(&'static str, Option<usize>, Option<String>); 3],
}
impl Decisions {
    pub fn evidence(&self, session: &str, slot: usize) -> (bool, bool) {
        let (_, participant, name) = self
            .sessions
            .iter()
            .find(|(id, _, _)| *id == session)
            .unwrap();
        (name.is_some(), *participant == Some(slot))
    }
    pub fn bindings(self) -> [String; 2] {
        let mut slots = [None, None];
        for (_, slot, name) in self.sessions {
            if let Some(name) = name {
                assert!(slots[slot.unwrap()].replace(name).is_none());
            }
        }
        slots.map(Option::unwrap)
    }
}
type Trial = (&'static str, u64, &'static str, bool, Option<usize>);
type Outcome = (&'static str, Option<usize>, Option<String>);

pub(super) fn exercise() -> Decisions {
    Decisions {
        sessions: review(
            Purpose::Enroll,
            [
                ("intro/declined", 1, "Unused", false, None),
                ("intro/second", 3, "Sam", true, Some(1)),
                ("intro/first", 5, "Alex", true, Some(0)),
            ],
        ),
    }
}

pub(super) fn correction(slot: usize, previous: &str, binding_revision: u64) -> String {
    let [declined, foreign, accepted] = review(
        Purpose::Correct {
            slot,
            previous,
            binding_revision,
        },
        [
            ("rename/decline", 1, "Unused", false, Some(slot)),
            ("rename/foreign", 3, "Other", true, Some(1)),
            ("rename/first", 5, "Aleks", true, Some(slot)),
        ],
    );
    assert!(declined.2.is_none() && foreign.2.is_none());
    accepted.2.unwrap()
}

fn review<const N: usize>(purpose: Purpose<'_>, trials: [Trial; N]) -> [Outcome; N] {
    let (mut case, program) = installed::case_for_source(
        conduit_std_host::StdHostConfig {
            host_id: "host/introduction".into(),
            boot_id: "boot/introduction".into(),
            offer_generation: conduit_core::OfferGeneration(1),
        },
        include_str!("../../../../plots/live-conversation/familiarity-introduction.conduit"),
        "familiarity-introduction",
        true,
    );
    let (mut mask, mut output) = scanout::surface();
    let mut sessions = Vec::with_capacity(N);
    let mut stale = None;
    for (session, revision, name, accept, participant) in trials {
        let bound = match purpose {
            Purpose::Enroll => participant.is_some(),
            Purpose::Correct { slot, .. } => participant == Some(slot),
        };
        let entry = form(session, revision, None, purpose);
        mask.present(entry, revision, revision, &mut output)
            .unwrap();
        let request = select(&mask, 0, Some(name), revision);
        let submitted = mask.submit(request.clone()).unwrap().interaction;
        assert_eq!(submitted.action_id, "review");
        assert_eq!(submitted.target, session);
        let proposed = std::str::from_utf8(&submitted.arguments[0].value).unwrap();
        let confirmation = match purpose {
            Purpose::Enroll => "confirm".to_owned(),
            Purpose::Correct {
                slot,
                binding_revision,
                ..
            } => format!("correct/{slot}/{binding_revision}"),
        };
        let evidence = |interaction: &FaceInteraction, same_proposal| proof::Evidence {
            action: match interaction.action_id.as_str() {
                "review" => "review",
                id if id == confirmation => "confirm",
                "decline" => "decline",
                _ => panic!(),
            },
            session_current: interaction.target == session,
            private_view: true,
            participant_bound: bound,
            name_valid: !proposed.trim().is_empty() && !proposed.chars().any(char::is_control),
            same_proposal,
            entry_revision: submitted.face_revision,
            interaction_revision: interaction.face_revision,
        };
        assert_eq!(
            decide(&mut case, &program, evidence(&submitted, false)),
            "review_required"
        );
        let review = form(session, revision + 1, Some(proposed), purpose);
        let expected = review.identity.clone();
        mask.present(review, revision + 1, revision + 1, &mut output)
            .unwrap();
        assert!(mask.submit(request).is_err());
        if let Some(previous) = stale.take() {
            assert!(mask.submit(previous).is_err());
        }
        let choice = select(&mask, usize::from(!accept), None, revision + 1);
        stale = Some(choice.clone());
        let accepted = mask.submit(choice).unwrap().interaction;
        assert_eq!(accepted.target, session);
        let decision = decide(
            &mut case,
            &program,
            evidence(&accepted, accepted.face_id == expected.as_str()),
        );
        if decision == "confirmed" {
            sessions.push((session, participant, Some(proposed.to_owned())));
        } else {
            assert_eq!(decision, if accept { "refused" } else { "declined" });
            sessions.push((session, participant, None));
        }
    }
    sessions.try_into().unwrap()
}
