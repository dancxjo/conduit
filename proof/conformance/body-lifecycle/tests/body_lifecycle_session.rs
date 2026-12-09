use conduit_body::{
    AuthenticatedHostObservation, Body, BodyBiographyEvidence, BodyMembership, BodyPlayIdentity,
    BodyPlotPlan, BodyState, CurrentHostOfferError, CurrentHostOffers, FulfillmentReadiness,
    MembershipProofId, PartId, PurposeObligationState, ResidentPlot, WakeLifecycle,
    derive_fulfillment_readiness,
};
use conduit_body::{BodyLifecycleSession, BodyLifecycleSessionError};
use conduit_core::{
    AuthorityGrantId, BootId, ExpandedPlotId, HostAdvertisement, HostId, HostProfileId,
    OfferGeneration, PROTOCOL_VERSION, PlotIdentity, SignId, bind_sign, seal_plan,
};

#[test]
fn tutorial_builds_an_exact_orifina_request_from_current_body_truth() {
    let body = born();
    let request = conduit_tutorial_plot::generative_request(
        &body,
        "request/orifina/initial".into(),
        11,
        conduit_tutorial_plot::TutorialPlayback::Lulled,
    )
    .unwrap();
    assert_eq!(
        request.policy.template_contract_revision,
        conduit_face::ORIFINA_COMPLETION_POLICY_REVISION
    );
    assert_eq!(request.semantic_data.face.revision, 11);
    assert!(
        request
            .semantic_data
            .face
            .text
            .iter()
            .any(|text| { text.text.contains("Birth made one retained body") })
    );
    assert!(
        request
            .semantic_data
            .face
            .properties
            .iter()
            .any(|property| {
                property.name == "tutorial-phase"
                    && property.value == conduit_face::FacePropertyValue::Text("wake".into())
            })
    );
    assert!(
        !request
            .semantic_data
            .face
            .text
            .iter()
            .any(|text| { text.text.contains(body.evidence().body.body_id.as_str()) })
    );
    assert_eq!(
        request.semantic_data.face.basis.body_id.as_ref(),
        Some(&body.evidence().body.body_id)
    );
    assert!(
        request
            .semantic_data
            .face
            .properties
            .iter()
            .any(|property| {
                property.name == "readiness"
                    && property.value == conduit_face::FacePropertyValue::Text("not-ready".into())
            })
    );
    assert!(
        request
            .semantic_data
            .face
            .properties
            .iter()
            .any(|property| {
                property.name == "workload-revision"
                    && property.value == conduit_face::FacePropertyValue::Count(0)
            })
    );
    assert!(request.semantic_data.face.subjects.iter().any(|subject| {
        subject.role == conduit_face::FaceRole::Plot && subject.identity == "plot/checked/morse"
    }));
    assert!(
        request
            .semantic_data
            .face
            .actions
            .iter()
            .any(|action| action.identity == "body.wake")
    );
    assert!(
        !request
            .semantic_data
            .face
            .actions
            .iter()
            .any(|action| action.identity == "body.fulfill")
    );
}

#[test]
fn production_tutorial_face_keeps_one_constraint_across_encounters_and_validation() {
    let body = born();
    let face = conduit_tutorial_plot::canonical_face(
        &body,
        12,
        conduit_tutorial_plot::TutorialPlayback::Lulled,
    )
    .unwrap();
    let action = face
        .actions
        .iter()
        .find(|action| action.intent == "conduit.intent/tutorial-next@1")
        .expect("production tutorial Face exposes its current action");
    let argument = action
        .arguments
        .first()
        .expect("production tutorial action owns its input contract");

    assert_eq!(argument.name, "input/tutorial-action");
    assert_eq!(argument.contract.maximum_bytes, 256);
    argument
        .contract
        .validate(action.name.as_bytes())
        .expect("the current production action label satisfies its Face contract");
    assert_eq!(
        argument.contract.validate(&vec![b'x'; 257]),
        Err(conduit_core::ValueConstraintRefusal::Oversize {
            actual: 257,
            maximum: 256,
        })
    );

    let spoken = conduit_face::plan_face_utterances(&face).unwrap();
    let spoken_argument = spoken
        .clauses
        .iter()
        .find(|clause| {
            clause.provenance
                == conduit_face::FaceUtteranceProvenance::action_argument(
                    action.identity.clone(),
                    argument.name.clone(),
                )
                .unwrap()
        })
        .expect("aural projection retains the production Face argument");
    assert!(spoken_argument.text.contains("kind value/text"));
    assert!(spoken_argument.text.contains("at most 256 bytes"));

    let linear = conduit_face::render_linear_face(&face).unwrap();
    let linear_action = linear
        .lines
        .iter()
        .find(|line| line.starts_with("ACTION ") && line.contains(&action.identity))
        .expect("deterministic-linear projection retains the production Face action");
    assert!(linear_action.contains("input/tutorial-action"));
    assert!(linear_action.contains("maximum_bytes: 256"));
}

#[test]
fn playing_tutorial_request_uses_the_canonical_face_execution_projection() {
    let mut body = born();
    let play = start(&mut body);
    let realization = body.realization().unwrap();
    let request = conduit_tutorial_plot::generative_request(
        &body,
        "request/orifina/playing".into(),
        13,
        conduit_tutorial_plot::TutorialPlayback::Playing,
    )
    .unwrap();
    let face = &request.semantic_data.face;

    assert_eq!(face.basis.wake_id.as_ref(), Some(&realization.wake.wake_id));
    assert!(face.subjects.iter().any(|subject| {
        subject.role == conduit_face::FaceRole::Plan
            && subject.identity == format!("plan/{}", realization.plan.plan_id.as_str())
    }));
    assert!(face.subjects.iter().any(|subject| {
        subject.role == conduit_face::FaceRole::Play
            && subject.identity == format!("play/{}", play.active_play_id.as_str())
    }));
    assert_eq!(body.realization().unwrap().play.as_ref(), Some(&play));
}

#[test]
fn exact_tutorial_completion_only_presents_fulfillment_as_an_operator_choice() {
    let mut body = born();
    let proposal = body
        .propose(plans(&body), &host(), &boot())
        .unwrap()
        .clone();
    body.fail(
        &host(),
        &boot(),
        vec![conduit_body::WakeRejectionEvidence {
            reason_code: "execution.line-unavailable".into(),
            category: "Connectivity".into(),
            stage: "Body execution".into(),
            resource: "execution-line".into(),
            required: 1,
            available: 0,
            host_id: host(),
            boot_id: boot(),
            plan_id: Some(proposal.plan.plan_id.clone()),
            checked_plot_ids: proposal
                .plan
                .plots
                .iter()
                .map(|plot| plot.plot.checked_plot_id.clone())
                .collect(),
        }],
    )
    .unwrap();
    let play = start(&mut body);
    body.lull(&host(), &boot(), Some(&play)).unwrap();

    let mut evidence = body.evidence().clone();
    let mut membership = evidence.membership.clone();
    let other_part = PartId::bind(&evidence.body_id, "other", 1).unwrap();
    let other_proof = MembershipProofId::bind("proof/other").unwrap();
    let admitted = membership
        .admit(
            &evidence.body_id,
            membership.revision,
            other_part.clone(),
            other_proof.clone(),
            "sign/admit-other".into(),
        )
        .unwrap();
    let joined = membership
        .observe_present(
            &evidence.body_id,
            membership.revision,
            &other_part,
            AuthenticatedHostObservation {
                host_id: "host/other".into(),
                boot_id: "boot/other".into(),
                offer_generation: OfferGeneration(1),
                proof_id: other_proof,
                sequence: 1,
            },
            "sign/join-other".into(),
        )
        .unwrap();
    let next = evidence.records.last().unwrap().sequence + 1;
    evidence
        .append_membership_events(membership, &[(admitted, next), (joined, next + 1)])
        .unwrap();
    let body = BodyLifecycleSession::open(evidence).unwrap();
    let request = conduit_tutorial_plot::generative_request(
        &body,
        "request/orifina/ready".into(),
        12,
        conduit_tutorial_plot::TutorialPlayback::Completed,
    )
    .unwrap();
    assert!(
        request
            .semantic_data
            .face
            .properties
            .iter()
            .any(|property| {
                property.name == "readiness"
                    && property.value == conduit_face::FacePropertyValue::Text("ready".into())
            })
    );
    assert!(
        request
            .semantic_data
            .face
            .actions
            .iter()
            .any(|action| action.identity == "body.fulfill")
    );
    assert!(matches!(body.evidence().body.state, BodyState::Lulled));
}

#[test]
fn tutorial_guidance_is_a_renderer_neutral_revision_bound_application_view() {
    let body = born();
    let view =
        conduit_tutorial_plot::face(&body, 7, conduit_tutorial_plot::TutorialPlayback::Lulled)
            .unwrap()
            .lower()
            .unwrap();
    assert_eq!(view.revision, 7);
    assert!(view.nodes.iter().any(|node| node.text == "Wake this body"));
    assert!(view.actions.iter().any(|action| action.id == "body.wake"));
    assert!(view.nodes.iter().any(|node| {
        node.text.contains("Lifecycle evidence") && node.text.contains("Not yet fulfilled.")
    }));
}

#[test]
fn revised_tutorial_uses_the_shared_host_invitation_action() {
    let mut body = born();
    body.admit_plot(0, plot("notes"), &host(), &boot()).unwrap();
    start(&mut body);
    let view =
        conduit_tutorial_plot::face(&body, 8, conduit_tutorial_plot::TutorialPlayback::Playing)
            .unwrap()
            .lower()
            .unwrap();
    assert!(
        view.nodes
            .iter()
            .any(|node| node.text == "Invite another host")
    );
    assert!(
        view.actions
            .iter()
            .any(|action| action.id == "body.invite-host")
    );
}

#[test]
fn tutorial_purpose_is_derived_from_exact_body_evidence_not_a_chapter_counter() {
    let mut body = born();
    let initial = conduit_tutorial_plot::purpose_state(&body).unwrap();
    assert!(matches!(
        initial.obligations[0].state,
        PurposeObligationState::Satisfied { ref evidence_sign_ids }
            if evidence_sign_ids == &[SignId::from("sign/birth")]
    ));
    assert!(
        initial.obligations[1..]
            .iter()
            .all(|obligation| matches!(obligation.state, PurposeObligationState::Pending))
    );

    start(&mut body);
    let active = conduit_tutorial_plot::purpose_state(&body).unwrap();
    for obligation_id in ["born", "wake", "plan-ready", "play-started"] {
        let obligation = active
            .obligations
            .iter()
            .find(|obligation| obligation.obligation_id == obligation_id)
            .unwrap();
        assert!(matches!(
            obligation.state,
            PurposeObligationState::Satisfied { .. }
        ));
    }
    assert!(matches!(
        derive_fulfillment_readiness(&active).unwrap(),
        FulfillmentReadiness::NotReady { ref reasons, .. }
            if reasons.iter().any(|reason| reason.obligation_id == "add-host")
                && reasons.iter().any(|reason| reason.obligation_id == "repair-fault")
    ));
}

#[test]
fn repaired_wake_advances_tutorial_guidance_from_fault_to_continuity() {
    let mut body = born();
    let proposal = body
        .propose(plans(&body), &host(), &boot())
        .unwrap()
        .clone();
    body.fail(
        &host(),
        &boot(),
        vec![conduit_body::WakeRejectionEvidence {
            reason_code: "execution.line-unavailable".into(),
            category: "Connectivity".into(),
            stage: "Body execution".into(),
            resource: "execution-line".into(),
            required: 1,
            available: 0,
            host_id: host(),
            boot_id: boot(),
            plan_id: Some(proposal.plan.plan_id.clone()),
            checked_plot_ids: proposal
                .plan
                .plots
                .iter()
                .map(|plot| plot.plot.checked_plot_id.clone())
                .collect(),
        }],
    )
    .unwrap();

    let repair =
        conduit_tutorial_plot::face(&body, 9, conduit_tutorial_plot::TutorialPlayback::Refused)
            .unwrap()
            .lower()
            .unwrap();
    assert!(
        repair
            .nodes
            .iter()
            .any(|node| node.text == "Inspect the real fault")
    );
    assert!(
        repair
            .actions
            .iter()
            .any(|action| action.id == "body.inspect-lifecycle")
    );

    start(&mut body);
    let purpose = conduit_tutorial_plot::purpose_state(&body).unwrap();
    assert!(purpose.obligations.iter().any(|obligation| {
        obligation.obligation_id == "repair-fault"
            && matches!(obligation.state, PurposeObligationState::Satisfied { .. })
    }));
    let repaired =
        conduit_tutorial_plot::face(&body, 10, conduit_tutorial_plot::TutorialPlayback::Playing)
            .unwrap()
            .lower()
            .unwrap();
    assert!(
        repaired
            .nodes
            .iter()
            .any(|node| node.text == "The same body woke again")
    );
    assert!(
        !repaired
            .nodes
            .iter()
            .any(|node| node.text == "Inspect the real fault")
    );
}

fn host() -> HostId {
    "host/here".into()
}

#[test]
fn invitation_transfer_methods_share_one_revision_bound_semantic_identity() {
    let transfer_uri =
        "https://example.invalid/workspace/#body-invitation=header.payload.signature";
    let semantic = conduit_body_invitation_plot::InvitationFace {
        invitation_id: "invitation/one",
        body_id: "body/one",
        body_name: "Orifina",
        expires_at_millis: 42,
        transfer_uri,
        clipboard_available: true,
        share_available: false,
    }
    .view(12)
    .unwrap();
    let view = semantic.lower().unwrap();
    assert_eq!(view.revision, 12);
    for identity in [
        "invitation.show-qr",
        "invitation.copy-link",
        "invitation.dismiss",
    ] {
        assert!(view.actions.iter().any(|action| action.id == identity));
    }
    assert!(
        !view
            .actions
            .iter()
            .any(|action| action.id == "invitation.share")
    );
    let link_nodes: Vec<_> = view
        .nodes
        .iter()
        .filter(|node| node.key == "invitation-link")
        .collect();
    assert_eq!(link_nodes.len(), 1);
    assert_eq!(link_nodes[0].value, transfer_uri);
}

#[test]
fn explicit_fulfillment_is_terminal_attributable_and_inspectable_after_restore() {
    let mut body = born();
    body.fulfill(
        &host(),
        &boot(),
        AuthorityGrantId::from("grant/operator-finish"),
        "operator/alice".into(),
    )
    .unwrap();

    assert!(matches!(
        body.evidence().body.state,
        BodyState::Fulfilled { .. }
    ));
    assert!(body.evidence().membership.fulfilled_sign_id.is_some());
    let last = body.evidence().records.last().unwrap();
    assert!(matches!(
        &last.kind,
        conduit_body::BodyBiographyRecordKind::Fulfilled {
            authority_grant_id,
            attribution,
            settled_obligations,
            ..
        } if authority_grant_id.as_str() == "grant/operator-finish"
            && attribution == "operator/alice"
            && settled_obligations.len() == 1
            && settled_obligations[0].obligation_id == "obligation/workspace-runtime-empty"
    ));

    assert_eq!(
        body.admit_plot(0, plot("notes"), &host(), &boot()),
        Err(BodyLifecycleSessionError::Lifecycle(
            conduit_body::BodyLifecycleError::Fulfilled
        ))
    );
    assert_eq!(
        body.fulfill(
            &host(),
            &boot(),
            AuthorityGrantId::from("grant/operator-finish"),
            "operator/alice".into(),
        ),
        Err(BodyLifecycleSessionError::Lifecycle(
            conduit_body::BodyLifecycleError::Fulfilled
        ))
    );
    let restored: BodyBiographyEvidence =
        serde_json::from_str(&serde_json::to_string(body.evidence()).unwrap()).unwrap();
    let restored = BodyLifecycleSession::open(restored).unwrap();
    assert!(matches!(
        restored.evidence().body.state,
        BodyState::Fulfilled { .. }
    ));
}

#[test]
fn fulfillment_refuses_until_the_current_play_is_retired() {
    let mut body = born();
    let play = start(&mut body);
    let before = body.evidence().clone();
    assert_eq!(
        body.fulfill(
            &host(),
            &boot(),
            AuthorityGrantId::from("grant/operator-finish"),
            "operator/alice".into(),
        ),
        Err(BodyLifecycleSessionError::NotLulled)
    );
    assert_eq!(body.evidence(), &before);
    body.lull(&host(), &boot(), Some(&play)).unwrap();
    body.fulfill(
        &host(),
        &boot(),
        AuthorityGrantId::from("grant/operator-finish"),
        "operator/alice".into(),
    )
    .unwrap();
}
fn boot() -> BootId {
    "boot/one".into()
}
fn plot(name: &str) -> ResidentPlot {
    ResidentPlot::new(
        format!("source/{name}").into(),
        format!("checked/{name}").into(),
    )
}
fn born() -> BodyLifecycleSession {
    let plot = plot("morse");
    let body = Body::born(
        plot.source_document_id,
        plot.checked_plot_id,
        1,
        "sign/birth".into(),
    )
    .unwrap();
    let mut membership = BodyMembership::new(body.body_id.clone()).unwrap();
    let mut evidence =
        BodyBiographyEvidence::born(body.clone(), membership.clone(), "Roseau".into()).unwrap();
    let part = PartId::bind(&body.body_id, "here", 1).unwrap();
    let proof = MembershipProofId::bind("proof/here").unwrap();
    let admitted = membership
        .admit(
            &body.body_id,
            membership.revision,
            part.clone(),
            proof.clone(),
            "sign/admit".into(),
        )
        .unwrap();
    let present = membership
        .observe_present(
            &body.body_id,
            membership.revision,
            &part,
            AuthenticatedHostObservation {
                host_id: host(),
                boot_id: boot(),
                offer_generation: OfferGeneration(1),
                proof_id: proof,
                sequence: 1,
            },
            "sign/present".into(),
        )
        .unwrap();
    evidence
        .append_membership_events(membership, &[(admitted, 2), (present, 3)])
        .unwrap();
    BodyLifecycleSession::open(evidence).unwrap()
}
fn advertisement(host_id: HostId, boot_id: BootId, generation: u64) -> HostAdvertisement {
    HostAdvertisement {
        declared_name: None,
        protocol_version: PROTOCOL_VERSION,
        host_id,
        boot_id,
        offer_generation: OfferGeneration(generation),
        profile: HostProfileId::from("test/current-offers@1"),
        bases: vec![],
        resources: vec![],
        capabilities: vec![],
        planner_capabilities: vec![],
    }
}
fn plans(body: &BodyLifecycleSession) -> Vec<BodyPlotPlan> {
    body.evidence()
        .body
        .workset
        .plots()
        .iter()
        .map(|plot| BodyPlotPlan {
            plot: plot.clone(),
            plan: seal_plan(
                PlotIdentity {
                    source_document_id: plot.source_document_id.clone(),
                    checked_plot_id: plot.checked_plot_id.clone(),
                    expanded_plot_id: ExpandedPlotId::from("expanded/fixture"),
                },
                vec![],
            ),
        })
        .collect()
}
fn start(body: &mut BodyLifecycleSession) -> BodyPlayIdentity {
    let proposal = body.propose(plans(body), &host(), &boot()).unwrap().clone();
    let play = BodyPlayIdentity::bind(&proposal.plan, 1);
    let sign = |sequence| bind_sign(&host(), &boot(), Some(&play.active_play_id), sequence).sign_id;
    let wake = proposal
        .wake
        .body_plan_ready(&proposal.plan, sign(0))
        .unwrap()
        .body_play_started(&proposal.plan, &play, sign(1))
        .unwrap();
    body.started(&host(), &boot(), play.clone(), wake).unwrap();
    play
}

fn persist_archives(body: &mut BodyLifecycleSession) {
    let Some(head) = body.pending_archives().last() else {
        return;
    };
    head.validate_as_head_of(body.evidence()).unwrap();
    let digest = head.digest;
    body.acknowledge_archives(digest).unwrap();
}

#[test]
fn current_host_offers_require_exact_membership_and_are_reconciled_after_boot_loss() {
    let body = born();
    let mut offers = CurrentHostOffers::new();
    offers
        .observe(body.evidence(), advertisement(host(), boot(), 1))
        .unwrap();
    assert_eq!(offers.hosts().len(), 1);
    assert_eq!(
        offers.observe(
            body.evidence(),
            advertisement(host(), "boot/stale".into(), 1)
        ),
        Err(CurrentHostOfferError::NotCurrentMember)
    );
    assert_eq!(
        offers.observe(body.evidence(), advertisement(host(), boot(), 2)),
        Err(CurrentHostOfferError::NotCurrentMember)
    );
    let resumed = BodyLifecycleSession::resume_here(
        body.evidence().clone(),
        &host(),
        &"boot/restarted".into(),
        conduit_core::OfferGeneration(3),
    )
    .unwrap();
    offers.reconcile(resumed.evidence());
    assert!(offers.hosts().is_empty());
    offers
        .observe(
            resumed.evidence(),
            advertisement(host(), "boot/restarted".into(), 3),
        )
        .unwrap();
    assert_eq!(offers.hosts().len(), 1);
}

#[test]
fn birth_to_play_to_lull_retains_identity_and_a_later_wake_gets_a_fresh_play() {
    let mut body = born();
    let identity = body.evidence().body_id.clone();
    let first = start(&mut body);
    assert_eq!(
        body.realization().unwrap().wake.lifecycle,
        WakeLifecycle::Playing
    );
    body.lull(&host(), &boot(), Some(&first)).unwrap();
    assert_eq!(body.evidence().body.state, BodyState::Lulled);
    let retained: BodyBiographyEvidence =
        serde_json::from_str(&serde_json::to_string(body.evidence()).unwrap()).unwrap();
    let mut restored = BodyLifecycleSession::open(retained).unwrap();
    let second = start(&mut restored);
    assert_eq!(restored.evidence().body_id, identity);
    assert_ne!(first.wake_id, second.wake_id);
    assert_ne!(first.active_play_id, second.active_play_id);
    restored.evidence().validate().unwrap();
}

#[test]
fn missing_workload_and_stale_boot_refuse_before_publishing_a_wake() {
    let mut body = born();
    let before = body.evidence().clone();
    assert!(body.propose(vec![], &host(), &boot()).is_err());
    assert_eq!(
        body.propose(plans(&body), &host(), &"boot/stale".into()),
        Err(BodyLifecycleSessionError::StaleHost)
    );
    assert_eq!(body.evidence(), &before);
    assert!(body.realization().is_none());
}

#[test]
fn quantitative_pre_play_refusal_survives_into_the_body_biography() {
    let mut body = born();
    let proposal = body
        .propose(plans(&body), &host(), &boot())
        .unwrap()
        .clone();
    let rejection = conduit_body::WakeRejectionEvidence {
        reason_code: "lowering.capacity".into(),
        category: "Capacity".into(),
        stage: "Body lowering".into(),
        resource: "nodes".into(),
        required: 33,
        available: 32,
        host_id: host(),
        boot_id: boot(),
        plan_id: Some(proposal.plan.plan_id.clone()),
        checked_plot_ids: proposal
            .plan
            .plots
            .iter()
            .map(|plot| plot.plot.checked_plot_id.clone())
            .collect(),
    };
    body.fail(&host(), &boot(), vec![rejection.clone()])
        .unwrap();
    assert!(body.realization().is_none());
    let wake = body.evidence().wakes.last().unwrap();
    assert_eq!(wake.lifecycle, conduit_body::WakeLifecycle::Failed);
    assert_eq!(wake.plans.len(), 1);
    assert_eq!(wake.plans[0].plan_id, proposal.plan.plan_id);
    assert_eq!(
        wake.plans[0].state,
        conduit_body::WakePlanState::AwaitingPlay
    );
    assert_eq!(wake.rejections, vec![rejection]);
}

#[test]
fn refusal_evidence_cannot_claim_unrelated_host_plan_or_plot_provenance() {
    let mut body = born();
    let proposal = body
        .propose(plans(&body), &host(), &boot())
        .unwrap()
        .clone();
    let valid = conduit_body::WakeRejectionEvidence {
        reason_code: "lowering.capacity".into(),
        category: "Capacity".into(),
        stage: "Body lowering".into(),
        resource: "nodes".into(),
        required: 33,
        available: 32,
        host_id: host(),
        boot_id: boot(),
        plan_id: Some(proposal.plan.plan_id.clone()),
        checked_plot_ids: proposal
            .plan
            .plots
            .iter()
            .map(|plot| plot.plot.checked_plot_id.clone())
            .collect(),
    };
    for forged in [
        conduit_body::WakeRejectionEvidence {
            host_id: "host/other".into(),
            ..valid.clone()
        },
        conduit_body::WakeRejectionEvidence {
            plan_id: Some("plan/other".into()),
            ..valid.clone()
        },
        conduit_body::WakeRejectionEvidence {
            checked_plot_ids: vec!["plot/other".into()],
            ..valid.clone()
        },
    ] {
        assert_eq!(
            body.fail(&host(), &boot(), vec![forged]),
            Err(BodyLifecycleSessionError::StalePlay)
        );
        assert!(body.realization().is_some());
    }
}

#[test]
fn awake_snapshots_do_not_resurrect_a_play_and_stale_terminal_identity_cannot_lull_it() {
    let mut body = born();
    let play = start(&mut body);
    let before = body.evidence().clone();
    assert!(matches!(
        BodyLifecycleSession::open(before.clone()),
        Err(BodyLifecycleSessionError::UnreconciledWake)
    ));
    assert_eq!(
        body.lull(&host(), &boot(), None),
        Err(BodyLifecycleSessionError::StalePlay)
    );
    let mut stale = play;
    stale.play_sequence += 1;
    assert_eq!(
        body.lull(&host(), &boot(), Some(&stale)),
        Err(BodyLifecycleSessionError::StalePlay)
    );
    assert_eq!(body.evidence(), &before);
}

#[test]
fn workload_edits_are_revision_checked_and_cannot_mutate_an_active_plan() {
    let mut body = born();
    assert_eq!(
        body.admit_plot(1, plot("clock"), &host(), &boot()),
        Err(BodyLifecycleSessionError::StaleWorkload)
    );
    body.admit_plot(0, plot("clock"), &host(), &boot()).unwrap();
    assert_eq!(body.evidence().body.workload_revision, 1);
    assert_eq!(body.evidence().body.workset.len(), 2);
    start(&mut body);
    let before = body.evidence().clone();
    assert_eq!(
        body.admit_plot(1, plot("text"), &host(), &boot()),
        Err(BodyLifecycleSessionError::NotLulled)
    );
    assert_eq!(body.evidence(), &before);
}

#[test]
fn repeated_refused_starts_compact_history_without_exhausting_the_body() {
    let mut body = born();
    let identity = body.evidence().body_id.clone();
    for _ in 0..64 {
        body.propose(plans(&body), &host(), &boot()).unwrap();
        body.lull(&host(), &boot(), None).unwrap();
        persist_archives(&mut body);
        body.evidence().validate().unwrap();
    }
    assert_eq!(body.evidence().body_id, identity);
    assert_eq!(body.evidence().body.state, BodyState::Lulled);
    assert!(
        body.evidence()
            .compaction
            .as_ref()
            .is_some_and(|summary| summary.wakes > 0)
    );
}

#[test]
fn repeated_started_plays_compact_without_growing_the_retained_window() {
    let mut body = born();
    let identity = body.evidence().body_id.clone();
    for _ in 0..32 {
        let play = start(&mut body);
        body.lull(&host(), &boot(), Some(&play)).unwrap();
        persist_archives(&mut body);
        body.evidence().validate().unwrap();
        assert!(body.evidence().body.sign_ids.len() <= conduit_body::MAX_BODY_SIGNS);
        assert!(body.evidence().wakes.len() <= conduit_body::MAX_BODY_BIOGRAPHY_WAKES);
        assert!(body.evidence().records.len() <= conduit_body::MAX_BODY_BIOGRAPHY_RECORDS);
    }
    let mut restored = BodyLifecycleSession::open(
        serde_json::from_str(&serde_json::to_string(body.evidence()).unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(restored.evidence().body_id, identity);
    let summary = restored.evidence().compaction.as_ref().unwrap();
    assert!(summary.wakes > 0);
    assert!(summary.records >= summary.wakes * 5);
    let play = start(&mut restored);
    let realization = restored.realization().unwrap();
    let startup = restored
        .evidence()
        .startup_for_play(&realization.plan, &play)
        .unwrap();
    assert!(!startup.eligible(conduit_body::StartupScope::Body));
    assert!(startup.eligible(conduit_body::StartupScope::Wake));
}

#[test]
fn sealed_history_is_body_bound_chained_and_corruption_explicit() {
    let mut body = born();
    while body.pending_archives().is_empty() {
        body.propose(plans(&body), &host(), &boot()).unwrap();
        body.lull(&host(), &boot(), None).unwrap();
    }
    let first = body.pending_archives()[0].clone();
    first.validate_as_head_of(body.evidence()).unwrap();
    let first_digest = first.digest;
    body.acknowledge_archives(first_digest).unwrap();

    while body.pending_archives().is_empty() {
        body.propose(plans(&body), &host(), &boot()).unwrap();
        body.lull(&host(), &boot(), None).unwrap();
    }
    let second = body.pending_archives()[0].clone();
    assert_eq!(second.previous_digest, Some(first_digest));
    second.validate_as_head_of(body.evidence()).unwrap();
    let page = conduit_body::BodyBiographyArchiveSegment::load_page(
        body.evidence(),
        vec![second.clone(), first.clone()],
    )
    .unwrap();
    assert_eq!(page.segments.len(), 2);
    assert_eq!(page.next_digest, None);

    let mut corrupt = second.clone();
    corrupt.records[0].sequence += 1;
    assert_eq!(
        corrupt.validate(),
        Err(conduit_body::BodyBiographyError::InvalidEvidence)
    );
    let mut foreign = second;
    foreign.body_id = Body::born(
        "source/foreign".into(),
        "checked/foreign".into(),
        99,
        "sign/foreign".into(),
    )
    .unwrap()
    .body_id;
    assert_eq!(
        foreign.validate_as_head_of(body.evidence()),
        Err(conduit_body::BodyBiographyError::InvalidEvidence)
    );
}

#[test]
fn ten_thousand_wakes_keep_one_body_and_a_bounded_active_window() {
    let mut body = born();
    let identity = body.evidence().body_id.clone();
    let mut sealed_segments = 0u64;
    for cycle in 0..10_000 {
        body.propose(plans(&body), &host(), &boot()).unwrap();
        body.lull(&host(), &boot(), None).unwrap();
        if let Some(head) = body.pending_archives().last() {
            head.validate_as_head_of(body.evidence()).unwrap();
            sealed_segments += body.pending_archives().len() as u64;
            let digest = head.digest;
            body.acknowledge_archives(digest).unwrap();
        }
        if cycle == 2_000 || cycle == 6_000 {
            body.admit_plot(
                body.evidence().body.workload_revision,
                plot("soak-companion"),
                &host(),
                &boot(),
            )
            .unwrap();
        }
        if cycle == 4_000 || cycle == 8_000 {
            body.remove_plot(
                body.evidence().body.workload_revision,
                &plot("soak-companion"),
                &host(),
                &boot(),
            )
            .unwrap();
        }
        assert!(body.evidence().body.sign_ids.len() <= conduit_body::MAX_BODY_SIGNS);
        assert!(body.evidence().wakes.len() <= conduit_body::MAX_BODY_BIOGRAPHY_WAKES);
        assert!(body.evidence().records.len() <= conduit_body::MAX_BODY_BIOGRAPHY_RECORDS);
    }
    assert_eq!(body.evidence().body_id, identity);
    assert!(sealed_segments > 1_000);
    assert_eq!(body.evidence().body.workload_revision, 4);
    body.evidence().validate().unwrap();
}

#[test]
fn repeated_plot_changes_roll_over_without_rebirth_or_active_growth() {
    let mut body = born();
    let identity = body.evidence().body_id.clone();
    let companion = plot("rolling-companion");
    let mut archived_plot_events = 0usize;
    for cycle in 0..200 {
        let revision = body.evidence().body.workload_revision;
        if cycle % 2 == 0 {
            body.admit_plot(revision, companion.clone(), &host(), &boot())
                .unwrap();
        } else {
            body.remove_plot(revision, &companion, &host(), &boot())
                .unwrap();
        }
        for segment in body.pending_archives() {
            segment.validate().unwrap();
            archived_plot_events += segment.body_events.len();
            assert!(segment.membership_events.is_empty());
        }
        persist_archives(&mut body);
        assert!(body.evidence().body.sign_ids.len() <= conduit_body::MAX_BODY_SIGNS);
        assert!(body.evidence().records.len() <= conduit_body::MAX_BODY_BIOGRAPHY_RECORDS);
    }
    assert_eq!(body.evidence().body_id, identity);
    assert_eq!(body.evidence().body.workload_revision, 200);
    assert!(archived_plot_events >= 100);
    body.evidence().validate().unwrap();
}

#[test]
fn repeated_host_continuity_rolls_membership_history_into_exact_segments() {
    let initial = born();
    let identity = initial.evidence().body_id.clone();
    let mut evidence = initial.evidence().clone();
    let mut current_boot = boot();
    let mut archived_membership_events = 0usize;
    for cycle in 0..100 {
        let next_boot = BootId::from(format!("boot/continuity-{cycle}"));
        let mut resumed = BodyLifecycleSession::resume_here(
            evidence,
            &host(),
            &next_boot,
            conduit_core::OfferGeneration(1),
        )
        .unwrap();
        for segment in resumed.pending_archives() {
            segment.validate().unwrap();
            archived_membership_events += segment.membership_events.len();
            assert!(segment.body_events.is_empty());
        }
        persist_archives(&mut resumed);
        assert!(resumed.evidence().membership.events.len() <= conduit_body::MAX_MEMBERSHIP_EVENTS);
        assert!(resumed.evidence().records.len() <= conduit_body::MAX_BODY_BIOGRAPHY_RECORDS);
        evidence = resumed.evidence().clone();
        current_boot = next_boot;
    }
    assert_eq!(evidence.body_id, identity);
    assert_eq!(
        evidence.membership.parts[0]
            .current
            .as_ref()
            .unwrap()
            .boot_id,
        current_boot
    );
    assert!(archived_membership_events >= 64);
    evidence.validate().unwrap();
}

#[test]
fn fresh_boot_reconciles_lost_local_play_as_failure_and_retains_the_same_body() {
    let mut body = born();
    let play = start(&mut body);
    let retained: BodyBiographyEvidence =
        serde_json::from_str(&serde_json::to_string(body.evidence()).unwrap()).unwrap();
    assert!(
        BodyLifecycleSession::resume_here(
            retained.clone(),
            &host(),
            &boot(),
            conduit_core::OfferGeneration(1)
        )
        .is_err()
    );
    assert!(
        BodyLifecycleSession::resume_here(
            retained.clone(),
            &"host/stranger".into(),
            &"boot/fresh".into(),
            conduit_core::OfferGeneration(1)
        )
        .is_err()
    );
    let resumed = BodyLifecycleSession::resume_here(
        retained,
        &host(),
        &"boot/fresh".into(),
        conduit_core::OfferGeneration(1),
    )
    .unwrap();
    assert_eq!(resumed.evidence().body_id, body.evidence().body_id);
    assert_eq!(resumed.evidence().body.state, BodyState::Lulled);
    assert!(resumed.realization().is_none());
    assert_eq!(resumed.evidence().wakes[0].lifecycle, WakeLifecycle::Failed);
    assert_eq!(
        resumed.evidence().wakes[0].plans[0].active_play_id.as_ref(),
        Some(&play.active_play_id)
    );
    assert_eq!(
        resumed.evidence().membership.parts[0]
            .current
            .as_ref()
            .unwrap()
            .boot_id,
        BootId::from("boot/fresh")
    );
    resumed.evidence().validate().unwrap();
}

#[test]
fn foreground_selection_changes_neither_body_evidence_nor_running_realization() {
    let mut body = born();
    body.admit_plot(0, plot("notes"), &host(), &boot()).unwrap();
    assert_eq!(body.foreground(), Some(&plot("morse")));
    let play = start(&mut body);
    let before = body.evidence().clone();
    let realization = body.realization().cloned();
    body.select_plot(&plot("notes")).unwrap();
    assert_eq!(body.foreground(), Some(&plot("notes")));
    assert_eq!(body.evidence(), &before);
    assert_eq!(body.realization(), realization.as_ref());
    assert_eq!(body.realization().unwrap().play.as_ref(), Some(&play));
    let mut stale = plot("notes");
    stale.source_document_id = "source/unreviewed".into();
    assert_eq!(
        body.select_plot(&stale),
        Err(BodyLifecycleSessionError::UninstalledPlot)
    );
    assert_eq!(body.foreground(), Some(&plot("notes")));
}

#[test]
fn removing_plots_retains_the_body_and_membership_and_reconciles_foreground() {
    let mut body = born();
    let identity = body.evidence().body_id.clone();
    let membership = body.evidence().membership.clone();
    body.admit_plot(0, plot("notes"), &host(), &boot()).unwrap();
    body.select_plot(&plot("notes")).unwrap();
    let play = start(&mut body);
    let before = body.evidence().clone();
    assert_eq!(
        body.remove_plot(1, &plot("notes"), &host(), &boot()),
        Err(BodyLifecycleSessionError::NotLulled)
    );
    assert_eq!(body.evidence(), &before);
    body.lull(&host(), &boot(), Some(&play)).unwrap();
    body.remove_plot(1, &plot("notes"), &host(), &boot())
        .unwrap();
    assert_eq!(body.foreground(), Some(&plot("morse")));
    body.remove_plot(2, &plot("morse"), &host(), &boot())
        .unwrap();
    assert_eq!(body.foreground(), None);
    assert!(body.evidence().body.workset.is_empty());
    assert_eq!(body.evidence().body.state, BodyState::Lulled);
    assert_eq!(body.evidence().body_id, identity);
    assert_eq!(body.evidence().membership, membership);
    assert_eq!(body.evidence().body.workload_revision, 3);
    let restored: BodyBiographyEvidence =
        serde_json::from_str(&serde_json::to_string(body.evidence()).unwrap()).unwrap();
    assert!(
        BodyLifecycleSession::open(restored)
            .unwrap()
            .evidence()
            .body
            .workset
            .is_empty()
    );
}

#[test]
fn stale_or_absent_removal_preserves_current_workload_and_evidence() {
    let mut body = born();
    let before = body.evidence().clone();
    assert_eq!(
        body.remove_plot(1, &plot("morse"), &host(), &boot()),
        Err(BodyLifecycleSessionError::StaleWorkload)
    );
    assert_eq!(
        body.remove_plot(0, &plot("morse"), &host(), &"boot/stale".into()),
        Err(BodyLifecycleSessionError::StaleHost)
    );
    assert!(
        body.remove_plot(0, &plot("missing"), &host(), &boot())
            .is_err()
    );
    assert_eq!(body.evidence(), &before);
    assert_eq!(body.foreground(), Some(&plot("morse")));
}

#[test]
fn library_projects_the_current_workset_and_preserves_exact_indices_when_filtered() {
    use conduit_plot_library::{LibraryAvailability, LibraryEntry, LibraryRefusal, PlotLibrary};
    let body = born();
    let library = PlotLibrary::new(vec![
        LibraryEntry {
            plot: plot("morse"),
            title: "Morse".into(),
            search_text: "keyboard light".into(),
            availability: LibraryAvailability::Available,
            graceful_fallback: None,
        },
        LibraryEntry {
            plot: plot("notes"),
            title: "Notes".into(),
            search_text: "keyboard text".into(),
            availability: LibraryAvailability::needs_capability(
                "Needs a text model realization.".into(),
            )
            .unwrap(),
            graceful_fallback: Some(conduit_plot_library::LibraryFallback {
                title: "Keyboard Notes".into(),
                availability: LibraryAvailability::Available,
            }),
        },
    ])
    .unwrap();
    let view = library
        .face(&body, 7, "keyboard text")
        .unwrap()
        .lower()
        .unwrap();
    assert_eq!(view.revision, 7);
    assert!(
        !view
            .actions
            .iter()
            .any(|action| action.id == "library.use.1")
    );
    assert!(
        !view
            .actions
            .iter()
            .any(|action| action.id.starts_with("library.remove"))
    );
    let view = library.face(&body, 8, "").unwrap().lower().unwrap();
    assert!(
        view.actions
            .iter()
            .any(|action| action.id == "library.remove.0")
    );
    assert!(matches!(
        library.face(&body, 9, &"x".repeat(129)),
        Err(LibraryRefusal::SearchBound)
    ));
}

#[test]
fn library_keeps_reviewed_plots_visible_when_the_body_is_at_capacity() {
    use conduit_body::MAX_BODY_PLOTS;
    use conduit_plot_library::{LibraryAvailability, LibraryEntry, PlotLibrary};

    let mut body = born();
    for index in 1..MAX_BODY_PLOTS {
        body.admit_plot(
            body.evidence().body.workload_revision,
            plot(&format!("resident-{index}")),
            &host(),
            &boot(),
        )
        .unwrap();
        persist_archives(&mut body);
    }
    let library = PlotLibrary::new(vec![
        LibraryEntry {
            plot: plot("morse"),
            title: "Morse".into(),
            search_text: "resident".into(),
            availability: LibraryAvailability::Available,
            graceful_fallback: None,
        },
        LibraryEntry {
            plot: plot("another"),
            title: "Another reviewed plot".into(),
            search_text: "candidate".into(),
            availability: LibraryAvailability::Available,
            graceful_fallback: None,
        },
    ])
    .unwrap();

    let semantic = library.face(&body, 10, "candidate").unwrap();
    let encoded = format!("{semantic:?}");
    assert!(encoded.contains("Body at capacity"));
    assert!(encoded.contains("Remove a plot before adding another"));
    let lowered = semantic.lower().unwrap();
    assert!(
        !lowered
            .actions
            .iter()
            .any(|action| action.id == "library.use.1")
    );

    let resident = library
        .face(&body, 11, "resident")
        .unwrap()
        .lower()
        .unwrap();
    assert!(
        resident
            .actions
            .iter()
            .any(|action| action.id == "library.use.0")
    );
    assert!(
        resident
            .actions
            .iter()
            .any(|action| action.id == "library.remove.0")
    );
}
