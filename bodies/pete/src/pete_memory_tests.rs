use super::*;
use conduit_ai::{
    TemporalEvidenceIdentities, TemporalEvidenceIdentity, TemporalEvidenceSelection,
    TemporalRetrievalIntent, TemporalRetrievalWindow,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    rust_binding::BoundedSequence,
};

fn selected(identities: &[&str]) -> TemporalEvidenceSelection {
    TemporalEvidenceSelection::selected(
        TemporalEvidenceIdentities::new(
            BoundedSequence::try_from_iter(
                identities
                    .iter()
                    .map(|identity| TemporalEvidenceIdentity::new((*identity).into()).unwrap()),
            )
            .unwrap(),
        )
        .unwrap(),
    )
    .unwrap()
}

fn candidate(identity: &str, kind: ExperienceKind) -> ExperienceCandidate {
    ExperienceCandidate {
        identity: identity.into(),
        kind,
        content: b"bounded fact".to_vec(),
        provenance: vec![ExperienceProvenance {
            source_identity: format!("sign/{identity}"),
            event_at_millis: 10,
            recorded_at_millis: 11,
            body_identity: "body/pete".into(),
            host_identity: Some("host/brainstem".into()),
            boot_identity: Some("boot/7".into()),
            plan_identity: Some("plan/3".into()),
            play_identity: Some("play/3".into()),
        }],
        sensitivity: Sensitivity::LocalPrivate,
        supersedes: None,
        explicit_remember: true,
    }
}

#[test]
fn distinct_fact_classes_retain_exact_provenance() {
    let mut memory = BoundedAutobiography::new(8).unwrap();
    for (identity, kind) in [
        ("observation", ExperienceKind::ObservedSign),
        ("human", ExperienceKind::HumanStatement),
        ("model", ExperienceKind::ModelDerived),
        ("request", ExperienceKind::ActionRequest),
        ("effect", ExperienceKind::EffectResult),
    ] {
        memory.retain(candidate(identity, kind), true).unwrap();
    }
    let records = memory.records(true).unwrap();
    assert_eq!(records.len(), 5);
    assert_ne!(records[0].candidate.kind, records[2].candidate.kind);
    assert_eq!(
        records[0].candidate.provenance[0].play_identity.as_deref(),
        Some("play/3")
    );
}

#[test]
fn corrections_append_and_pressure_provider_loss_and_authority_are_explicit() {
    let mut memory = BoundedAutobiography::new(2).unwrap();
    memory
        .retain(candidate("original", ExperienceKind::HumanStatement), true)
        .unwrap();
    let mut correction = candidate("correction", ExperienceKind::OperatorCorrection);
    correction.supersedes = Some("original".into());
    memory.retain(correction, true).unwrap();
    assert_eq!(memory.records(true).unwrap().len(), 2);
    assert_eq!(
        memory.retain(candidate("third", ExperienceKind::EffectResult), true),
        Err(MemoryRefusal::CapacityPressure)
    );
    assert_eq!(
        memory.forget("original", false),
        Err(MemoryRefusal::AuthorityRefused)
    );
    memory.set_provider_available(false);
    assert_eq!(
        memory.records(true),
        Err(MemoryRefusal::ProviderUnavailable)
    );
}

#[test]
fn canonical_memory_plot_is_checked_and_host_neutral() {
    let source = crate::PETE_MEMORY_PLOT_SOURCE;
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    install_pete_memory_catalog(&mut startup, &mut profile).unwrap();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authored = expand_canonical_plot_for_authoring(&checked, "pete-memory", &profile).unwrap();
    assert_eq!(authored.input_bindings.len(), 1);
    assert_eq!(authored.output_bindings.len(), 1);
    assert_eq!(authored.expanded.gears.len(), 3);
    assert!(authored
        .expanded
        .gears
        .iter()
        .any(|gear| gear.kind_id.as_str() == PETE_MEMORY_STORE_KIND));
    assert!(authored.expanded.gears.iter().any(|gear| gear
        .kind_id
        .as_str()
        .starts_with("conduitese/pure-expression/")));
}

#[test]
fn temporal_queries_delegate_to_the_generic_temporal_contract() {
    let mut memory = BoundedAutobiography::new(4).unwrap();
    let mut early = candidate("early", ExperienceKind::ObservedSign);
    early.provenance[0].event_at_millis = 10;
    early.provenance[0].recorded_at_millis = 11;
    let mut late = candidate("late", ExperienceKind::HumanStatement);
    late.provenance[0].event_at_millis = 30;
    late.provenance[0].recorded_at_millis = 31;
    memory.retain(late, true).unwrap();
    memory.retain(early, true).unwrap();
    assert_eq!(
        memory.select_temporal(100, &TemporalRetrievalIntent::EarliestEvidence, true),
        Ok(selected(&["early"]))
    );
    assert_eq!(
        memory.select_temporal(100, &TemporalRetrievalIntent::LatestEvidence, true),
        Ok(selected(&["late"]))
    );
    assert_eq!(
        memory.select_temporal(
            100,
            &TemporalRetrievalIntent::evidence_within(
                TemporalRetrievalWindow::new(20, 40).unwrap()
            )
            .unwrap(),
            true
        ),
        Ok(selected(&["late"]))
    );
}

#[test]
fn first_recall_and_oversized_identity_refuse_without_panicking() {
    let mut memory = BoundedAutobiography::new(4).unwrap();
    assert_eq!(
        memory.select_temporal(100, &TemporalRetrievalIntent::LatestEvidence, true),
        Err(MemoryQueryRefusal::Temporal(
            TemporalEvidenceSelectionRefusal::EmptyCandidates
        ))
    );
    let oversized = candidate(&"x".repeat(257), ExperienceKind::ObservedSign);
    assert_eq!(memory.retain(oversized, true), Err(MemoryRefusal::TooLarge));
    assert!(memory.records(true).unwrap().is_empty());
}

#[test]
fn authored_memory_selection_changes_retention_without_granting_write_authority() {
    use crate::PETE_MEMORY_POLICY_SOURCE;
    use conduit_core::ConfigurationValue;
    use conduit_plot::{PortableExpressionProgram, PreparedPortableExpressionEvaluator};

    let program = |source| {
        let mut startup = StartupCatalog::new();
        let mut profile = ProfileCatalog::new();
        install_pete_memory_catalog(&mut startup, &mut profile).unwrap();
        let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
        let authored =
            expand_canonical_plot_for_authoring(&checked, "pete/select-memory", &profile).unwrap();
        let ConfigurationValue::Text(encoded) = &authored.expanded.gears[0].configuration[0].value
        else {
            panic!("expected checked selection policy");
        };
        PortableExpressionProgram::from_canonical_hex(encoded).unwrap()
    };
    let original = program(PETE_MEMORY_POLICY_SOURCE);
    let changed = program(&PETE_MEMORY_POLICY_SOURCE.replace(
        ".kind is body_biography ?",
        ".kind is body_biography || .kind is model_derived ?",
    ));
    assert_eq!(original.input_type, changed.input_type);
    assert_eq!(original.output_type, changed.output_type);

    for (kind, selected) in [
        (ExperienceKind::ObservedSign, false),
        (ExperienceKind::HumanStatement, false),
        (ExperienceKind::ModelDerived, false),
        (ExperienceKind::ActionRequest, false),
        (ExperienceKind::EffectResult, true),
        (ExperienceKind::BodyBiography, true),
        (ExperienceKind::OperatorCorrection, true),
    ] {
        for explicit_remember in [false, true] {
            let mut experience = candidate("candidate", kind);
            experience.explicit_remember = explicit_remember;
            let bytes = experience
                .retention_policy_input(&original.input_type)
                .unwrap();
            let mut prepared = PreparedPortableExpressionEvaluator::new(&original).unwrap();
            let decision = prepared.evaluate(&bytes).unwrap();
            let mut memory = BoundedAutobiography::new(1).unwrap();
            assert_eq!(
                memory.retain_policy_result(
                    experience.clone(),
                    false,
                    &original.output_type,
                    decision
                ),
                Err(MemoryRefusal::AuthorityRefused),
            );
            let result = memory.retain_policy_result(
                experience.clone(),
                true,
                &original.output_type,
                decision,
            );
            if selected || explicit_remember {
                assert_eq!(result.unwrap().candidate, experience);
            } else {
                assert_eq!(result, Err(MemoryRefusal::NotSelected));
                assert!(memory.records(true).unwrap().is_empty());
            }
        }
    }
    let mut model = candidate("model-derived", ExperienceKind::ModelDerived);
    model.explicit_remember = false;
    let bytes = model.retention_policy_input(&changed.input_type).unwrap();
    let mut prepared = PreparedPortableExpressionEvaluator::new(&changed).unwrap();
    let decision = prepared.evaluate(&bytes).unwrap();
    let mut memory = BoundedAutobiography::new(1).unwrap();
    assert_eq!(
        memory
            .retain_policy_result(model.clone(), true, &changed.output_type, decision)
            .unwrap()
            .candidate,
        model,
    );
    let another = candidate("another", ExperienceKind::EffectResult);
    let bytes = another.retention_policy_input(&changed.input_type).unwrap();
    let decision = prepared.evaluate(&bytes).unwrap();
    assert_eq!(
        memory.retain_policy_result(another, true, &changed.output_type, decision),
        Err(MemoryRefusal::CapacityPressure),
    );
}
