//! The domain specimen's existing actions all target Plots, which the graph
//! cursor excludes. Add test-only actions to exercise nonempty projections.
use super::*;
use conduit_face::{FaceActionAvailability, FaceDisclosureLevel};

pub(super) fn with_controls(mut face: Face) -> Face {
    let target = |role| {
        face.subjects
            .iter()
            .find(|s| s.role == role)
            .unwrap()
            .identity
            .clone()
    };
    face.actions.push(FaceAction {
        identity: "fixture/label-gear".into(),
        intent: "fixture/label@1".into(),
        target: target(FaceRole::Gear),
        name: "Label gear".into(),
        arguments: alloc::vec![
            FaceActionArgument::text("label".into(), "Label".into(), 1, 24).unwrap()
        ],
        disclosure: FaceDisclosureLevel::CurrentAction,
        availability: FaceActionAvailability::Available,
    });
    face.actions.push(FaceAction {
        identity: "fixture/remove-cord".into(),
        intent: "fixture/remove@1".into(),
        target: target(FaceRole::Cord),
        name: "Remove cord".into(),
        arguments: Vec::new(),
        disclosure: FaceDisclosureLevel::CurrentAction,
        availability: FaceActionAvailability::Unavailable {
            reason_code: "in-use".into(),
            explanation: "The Cord is in use.".into(),
        },
    });
    face.actions.push(FaceAction {
        identity: "fixture/edit-port".into(),
        intent: "fixture/edit@1".into(),
        target: target(FaceRole::Port),
        name: "Edit port".into(),
        arguments: Vec::new(),
        disclosure: FaceDisclosureLevel::CurrentAction,
        availability: FaceActionAvailability::Refused {
            reason_code: "read-only".into(),
            explanation: "This port is read only.".into(),
        },
    });
    reseal(face)
}

pub(super) fn check(name: &str, native: &NativeFaceScene, browser: &Value, lines: &[String]) {
    let face = native.face();
    let visible: Vec<_> = face
        .actions
        .iter()
        .enumerate()
        .filter(|(_, action)| {
            face.subjects.iter().any(|s| {
                s.identity == action.target
                    && matches!(s.role, FaceRole::Gear | FaceRole::Port | FaceRole::Cord)
            })
        })
        .collect();
    assert_eq!(visible.len(), if name == "graph-actions" { 3 } else { 0 });
    let returned: Vec<FaceAction> = serde_json::from_value(browser["actions"].clone()).unwrap();
    assert_eq!(returned.len(), visible.len());
    let linear: Vec<_> = lines
        .iter()
        .filter(|line| line.starts_with("ACTION "))
        .collect();
    assert_eq!(linear.len(), visible.len());
    for ((index, action), projected) in visible.into_iter().zip(returned) {
        assert_eq!(projected, *action);
        let control = FaceControl {
            action: index,
            argument: (!action.arguments.is_empty()).then_some(0),
        };
        let resolve = |revision, control| native.resolve(&face.identity, revision, control);
        assert_eq!(
            resolve(face.revision + 1, control),
            Err(FaceSceneError::StaleFace)
        );
        let availability = match &action.availability {
            FaceActionAvailability::Available => {
                let (resolved, argument) = resolve(face.revision, control).unwrap();
                assert_eq!(resolved, action);
                assert_eq!(argument, Some(&action.arguments[0]));
                for contract in [
                    &argument.unwrap().contract,
                    &projected.arguments[0].contract,
                ] {
                    assert!(contract.validate(b"").is_err());
                    assert!(contract.validate(&[b'x'; 24]).is_ok());
                    assert!(contract.validate(&[b'x'; 25]).is_err());
                }
                assert_eq!(
                    resolve(
                        face.revision,
                        FaceControl {
                            argument: Some(1),
                            ..control
                        }
                    ),
                    Err(FaceSceneError::UnknownControl)
                );
                String::from("available")
            }
            FaceActionAvailability::Unavailable {
                reason_code,
                explanation,
            } => {
                assert_eq!(
                    resolve(face.revision, control),
                    Err(FaceSceneError::UnavailableAction)
                );
                format!("unavailable code={reason_code:?} explanation={explanation:?}")
            }
            FaceActionAvailability::Refused {
                reason_code,
                explanation,
            } => {
                assert_eq!(
                    resolve(face.revision, control),
                    Err(FaceSceneError::UnavailableAction)
                );
                format!("refused code={reason_code:?} explanation={explanation:?}")
            }
        };
        let expected = format!(
            "ACTION id={:?} intent={:?} target={:?} name={:?} arguments={:?} disclosure={:?} availability={availability}",
            action.identity,
            action.intent,
            action.target,
            action.name,
            action.arguments,
            action.disclosure
        );
        assert!(linear.iter().any(|line| **line == expected), "{expected}");
    }
}
