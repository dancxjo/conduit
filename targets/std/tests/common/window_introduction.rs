//! Synthetic graphical interactions. No participant or real microphone.
use super::scanout;
use conduit_face::*;
use conduitos::{native_face_mask::NativeFaceMask, native_face_scene::FaceControl};

fn form(session: &str, revision: u64, proposed: Option<&str>) -> Face {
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
    let (role, text, primary) = match proposed {
        None => (
            FaceRole::TextEntry,
            "Choose a private display name.".to_owned(),
            action(
                "review",
                "Review name",
                vec![
                    FaceActionArgument::text("name".into(), "Display name".into(), 1, 64).unwrap(),
                ],
            ),
        ),
        Some(name) => (
            FaceRole::Item,
            format!("Remember my voice locally as {name}. Save voice features, not recordings."),
            action("confirm", "Confirm local enrollment", vec![]),
        ),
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
                name: "Voice introduction".into(),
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
pub(super) fn exercise() -> Decisions {
    let (mut mask, mut output) = scanout::surface();
    let mut sessions = Vec::with_capacity(3);
    let mut stale = None;
    for (session, revision, name, accept, participant) in [
        ("intro/declined", 1, "Unused", false, None),
        ("intro/second", 3, "Sam", true, Some(1)),
        ("intro/first", 5, "Alex", true, Some(0)),
    ] {
        let entry = form(session, revision, None);
        mask.present(entry, revision, revision, &mut output)
            .unwrap();
        let request = select(&mask, 0, Some(name), revision);
        let submitted = mask.submit(request.clone()).unwrap().interaction;
        assert_eq!(submitted.action_id, "review");
        assert_eq!(submitted.target, session);
        let proposed = std::str::from_utf8(&submitted.arguments[0].value).unwrap();
        let review = form(session, revision + 1, Some(proposed));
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
        if accepted.action_id == "confirm" {
            sessions.push((session, participant, Some(proposed.to_owned())));
        } else {
            assert_eq!(accepted.action_id, "decline");
            sessions.push((session, participant, None));
        }
    }
    Decisions {
        sessions: sessions.try_into().unwrap(),
    }
}
