use super::*;

#[test]
fn terminal_show_returns_one_typed_clock_change_to_the_same_owner() {
    use conduit_face::{FaceActionAvailability, FaceInteraction, FaceInteractionArgument};
    use conduit_std_host::terminal_face_mask::{TerminalFaceMask, TerminalMaskExecution};
    use conduit_std_host::terminal_mask_execution::HostedTerminalMaskExecution;

    let root = std::env::temp_dir().join(super::super::super::super::fresh_identity(
        "owner-clock-interaction-test",
        "terminal-show",
    ));
    std::fs::create_dir_all(&root).unwrap();
    let installation = super::super::super::super::Installation {
        schema: super::super::super::super::INSTALL_SCHEMA.into(),
        host_id: "host/owner-test".into(),
        release_source_identity: "source/test".into(),
        release_bundle_sha256: super::super::super::super::digest(b"bundle/test"),
        product_executable: "fixture-unused".into(),
        body_state: None,
        joined_body_state: None,
        selected_speech: None,
        selected_model: None,
        selected_host_configuration: None,
        selected_todo_checkpoint: None,
    };
    super::super::super::super::write_json_atomic(&root.join("installation.json"), &installation)
        .unwrap();
    let checked = crate::plot_source::parse(CLOCK_SOURCE)
        .unwrap()
        .expand_entry_for_authoring()
        .unwrap();
    let mut owner =
        Owner::open(host("boot/interaction"), resident(&checked), None, "Clock").unwrap();
    owner.persist(&root).unwrap();
    std::fs::write(root.join("body/source.conduit"), CLOCK_SOURCE).unwrap();
    owner.set_resident_plot_name(&checked).unwrap();
    let face = owner.local_face_snapshot().unwrap();
    let action = face
        .actions
        .iter()
        .find(|action| action.intent == super::clock_interval_action())
        .unwrap();
    assert_eq!(action.name, "Change ticker pace");
    assert!(face
        .subjects
        .iter()
        .any(|subject| { subject.identity == action.target && subject.name == "Interval ticker" }));
    let summary = conduit_std_host::spoken_face_mask::primary_face_clauses(&face)
        .unwrap()
        .join(" ");
    assert!(summary.contains("The ticker is stopped."));
    assert!(summary.contains("pulse every 1000 milliseconds"));
    for metadata in [
        "body-id",
        "checked-plot-id",
        "workload-revision",
        "Unavailable",
    ] {
        assert!(
            !summary.contains(metadata),
            "unexpected primary speech: {summary}"
        );
    }
    let inspection = conduit_std_host::spoken_face_mask::mechanical_face_clauses(&face)
        .unwrap()
        .join(" ");
    assert!(inspection.contains("body-id"));
    assert!(inspection.contains("checked-plot-id"));
    assert!(face.disclosures.iter().any(|disclosure| {
        disclosure.subject == action.target
            && disclosure.level == conduit_face::FaceDisclosureLevel::Primary
    }));
    assert!(face
        .text
        .iter()
        .any(|text| text.text == "The ticker emits a pulse every 1000 milliseconds."));
    assert_eq!(action.availability, FaceActionAvailability::Available);
    assert_eq!(action.arguments.len(), 1);
    let start = face
        .actions
        .iter()
        .find(|action| action.intent == super::clock_interval::CLOCK_START_ACTION)
        .unwrap();
    assert_eq!(start.name, "Start the ticker");
    let wake = face
        .actions
        .iter()
        .find(|action| action.intent == "conduit.intent/wake@1")
        .unwrap();
    let stop = face
        .actions
        .iter()
        .find(|action| action.intent == super::clock_interval::CLOCK_LULL_ACTION)
        .unwrap();
    assert_eq!(stop.name, "Stop the ticker");
    assert_eq!(start.availability, FaceActionAvailability::Available);
    assert_eq!(wake.availability, FaceActionAvailability::Available);
    let overview = face
        .actions
        .iter()
        .find(|action| action.intent == "conduit.intent/open-body-overview@1")
        .unwrap();
    assert!(matches!(
        &overview.availability,
        FaceActionAvailability::Unavailable { reason_code, .. }
            if reason_code == "owner-action-return-not-admitted"
    ));
    assert!(start.arguments.is_empty());
    assert!(matches!(
        stop.availability,
        FaceActionAvailability::Unavailable { .. }
    ));
    let mut mask = TerminalFaceMask::prepare(face.clone(), 80, 24).unwrap();
    let mut execution = HostedTerminalMaskExecution::new(owner.host.advertisement()).unwrap();
    let mut output = Vec::new();
    mask.present(&mut execution, &mut output).unwrap();
    let show = mask.show().unwrap().clone();
    let start_interaction =
        FaceInteraction::new(&face, &show, &start.identity, &start.target, vec![], 0).unwrap();
    assert_eq!(
        owner
            .resolve_clock_interaction(&show, &start_interaction)
            .unwrap(),
        super::clock_interval::ClockAction::Start
    );
    let wake_interaction =
        FaceInteraction::new(&face, &show, &wake.identity, &wake.target, vec![], 1).unwrap();
    assert_eq!(
        owner
            .resolve_clock_interaction(&show, &wake_interaction)
            .unwrap(),
        super::clock_interval::ClockAction::Start
    );
    let change = |basis: &conduit_face::MaskShow, value: &[u8], sequence| {
        FaceInteraction::new(
            &face,
            basis,
            &action.identity,
            &action.target,
            vec![FaceInteractionArgument {
                name: action.arguments[0].name.clone(),
                value_kind: action.arguments[0].contract.value_kind.as_str().into(),
                value: value.to_vec(),
            }],
            sequence,
        )
        .unwrap()
    };
    let interaction = change(&show, b"500", 1);
    let mut second_mask = TerminalFaceMask::prepare(face.clone(), 100, 30).unwrap();
    let mut second_execution =
        HostedTerminalMaskExecution::new(owner.host.advertisement()).unwrap();
    second_mask
        .present(&mut second_execution, &mut Vec::new())
        .unwrap();
    let second_show = second_mask.show().unwrap().clone();
    let competing = change(&second_show, b"250", 2);
    assert_ne!(interaction.identity, competing.identity);
    assert!(FaceInteraction::new(
        &face,
        &show,
        &action.identity,
        &action.target,
        vec![FaceInteractionArgument {
            name: action.arguments[0].name.clone(),
            value_kind: action.arguments[0].contract.value_kind.as_str().into(),
            value: b"3000".to_vec(),
        }],
        2,
    )
    .is_err());
    let correlated = execution.interact(interaction.clone()).unwrap();
    assert_eq!(correlated.interaction, interaction);
    // Both returns are valid against the same Face through separate acknowledged Shows before either commits.
    let other = second_execution.interact(competing).unwrap();
    owner
        .resolve_clock_interaction(&second_show, &other.interaction)
        .unwrap();
    let result = owner
        .apply_clock_interval_interaction(&root, &show, &correlated.interaction)
        .unwrap();
    assert_eq!(result["interval_ms"], 500);
    assert_eq!(result["next_step"], "start-replacement-plan");
    assert_eq!(result["prior_show_id"], show.show_id.as_str());
    let winner = owner.session.evidence().clone();
    let retained = |path: &str| std::fs::read(root.join("body").join(path)).unwrap();
    let biography = retained("biography.json");
    let source = retained("source.conduit");
    let refusal = owner
        .apply_clock_interval_interaction(&root, &second_show, &other.interaction)
        .unwrap_err();
    assert!(refusal.contains("stale owner Mask Show"), "{refusal}");
    assert_eq!(owner.session.evidence(), &winner);
    assert_eq!(retained("biography.json"), biography);
    assert_eq!(retained("source.conduit"), source);
    assert!(!owner.host.is_playing());
    assert!(owner.session.realization().is_none());
    assert!(owner
        .apply_clock_interval_interaction(&root, &show, &correlated.interaction)
        .is_err());
    assert!(owner
        .resolve_clock_interaction(&show, &start_interaction)
        .is_err());
    assert!(owner
        .resolve_clock_interaction(&show, &wake_interaction)
        .is_err());
    assert_eq!(owner.session.evidence().body.workload_revision, 2);
    assert_eq!(
        state::load(&root).unwrap().unwrap(),
        *owner.session.evidence()
    );
    std::fs::remove_dir_all(root).unwrap();
}
