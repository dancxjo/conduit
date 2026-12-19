#![cfg(feature = "plot-catalog")]

use conduit_body::{
    Body, BodyFaceSelector, BodyMaskChainPlan, BodyMaskTopology, BodyPlan, BodyPlotPlan,
    BodyWorkset, ResidentPlot,
};
use conduit_core::{
    bind_active_play, kind_id, port_id, ArtifactId, Back, BackOfferBuilder, BootId, CapabilityId,
    CapabilityLimits, ExecutionProfileId, HostAdvertisement, HostId, HostProfileId,
    ImplementationId, Kind, KindIdentity, OfferGeneration, PlanId, PortDescriptor, PortDirection,
    PortTemporal, SignId, PROTOCOL_VERSION,
};
use conduit_face::{
    install_mask_plot_value_aliases, AdmittedMaskPlotRoutes, Face, FaceBasis, FaceRole,
    FaceSubject, FaceText, ManifestationLifecycle, MaskPlot, MaskPlotError,
    MaskRouteAdmissionError, MaskShow, MaskShowError, PlannedMaskPlot, SealedMaskPlotRoute,
    FACE_INTERACTION_VALUE_KIND, FACE_VALUE_KIND, SHOW_VALUE_KIND,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    KindSignature, ProfileCatalog, StartupCatalog,
};

fn port(
    name: &str,
    kind: &str,
    direction: PortDirection,
    temporal: PortTemporal,
) -> PortDescriptor {
    PortDescriptor {
        port_id: port_id(name),
        value_kind: kind_id(kind),
        direction,
        temporal,
        abnormal_kind: None,
    }
}

fn kind(name: &str, inputs: Vec<PortDescriptor>, outputs: Vec<PortDescriptor>) -> Kind {
    Kind {
        startup_parameters: if name.starts_with("face/") {
            conduit_core::data_label_startup_front()
        } else {
            vec![]
        },
        shorthand: None,
        kind_id: kind_id(name),
        kind_contract_revision: KindIdentity::from(format!("conduit.test/{name}@1")),
        inputs,
        outputs,
        configuration: if name.starts_with("face/") {
            conduit_core::data_label_configuration()
        } else {
            vec![]
        },
        semantic_laws: Default::default(),
        limits: CapabilityLimits {
            max_active_instances: 4,
            max_queue_items: 4,
            max_queue_bytes: 64 * 1024,
        },
    }
}

fn catalogs() -> (StartupCatalog, ProfileCatalog) {
    let definitions = vec![
        kind(
            "face/layout",
            vec![port(
                "face",
                FACE_VALUE_KIND,
                PortDirection::Input,
                PortTemporal::Value,
            )],
            vec![port(
                "scene",
                "graphics/scene@1",
                PortDirection::Output,
                PortTemporal::Value,
            )],
        ),
        kind(
            "face/composite",
            vec![port(
                "scene",
                "graphics/scene@1",
                PortDirection::Input,
                PortTemporal::Value,
            )],
            vec![port(
                "frame",
                "graphics/frame@1",
                PortDirection::Output,
                PortTemporal::Value,
            )],
        ),
        kind(
            "display/show",
            vec![port(
                "frame",
                "graphics/frame@1",
                PortDirection::Input,
                PortTemporal::Value,
            )],
            vec![port(
                "show",
                SHOW_VALUE_KIND,
                PortDirection::Output,
                PortTemporal::Value,
            )],
        ),
        kind(
            "display/input",
            vec![],
            vec![port(
                "interaction",
                FACE_INTERACTION_VALUE_KIND,
                PortDirection::Output,
                PortTemporal::Flow { closes: true },
            )],
        ),
        kind(
            "web/dom",
            vec![port(
                "face",
                FACE_VALUE_KIND,
                PortDirection::Input,
                PortTemporal::Value,
            )],
            vec![port(
                "show",
                SHOW_VALUE_KIND,
                PortDirection::Output,
                PortTemporal::Value,
            )],
        ),
        kind(
            "web/stream-dom",
            vec![port(
                "face",
                FACE_VALUE_KIND,
                PortDirection::Input,
                PortTemporal::Flow { closes: true },
            )],
            vec![port(
                "show",
                SHOW_VALUE_KIND,
                PortDirection::Output,
                PortTemporal::Flow { closes: true },
            )],
        ),
        kind(
            "web/mixed-dom",
            vec![port(
                "face",
                FACE_VALUE_KIND,
                PortDirection::Input,
                PortTemporal::Flow { closes: true },
            )],
            vec![port(
                "show",
                SHOW_VALUE_KIND,
                PortDirection::Output,
                PortTemporal::Value,
            )],
        ),
        kind(
            "web/input",
            vec![],
            vec![port(
                "interaction",
                FACE_INTERACTION_VALUE_KIND,
                PortDirection::Output,
                PortTemporal::Flow { closes: true },
            )],
        ),
        kind(
            "face/aural",
            vec![port(
                "face",
                FACE_VALUE_KIND,
                PortDirection::Input,
                PortTemporal::Value,
            )],
            vec![port(
                "text",
                "value/text",
                PortDirection::Output,
                PortTemporal::Value,
            )],
        ),
        kind(
            "speech/synthesize",
            vec![port(
                "text",
                "value/text",
                PortDirection::Input,
                PortTemporal::Value,
            )],
            vec![port(
                "audio",
                "audio/pcm@1",
                PortDirection::Output,
                PortTemporal::Value,
            )],
        ),
        kind(
            "audio/play",
            vec![port(
                "audio",
                "audio/pcm@1",
                PortDirection::Input,
                PortTemporal::Value,
            )],
            vec![port(
                "show",
                SHOW_VALUE_KIND,
                PortDirection::Output,
                PortTemporal::Value,
            )],
        ),
        kind(
            "audio/listen",
            vec![],
            vec![port(
                "interaction",
                FACE_INTERACTION_VALUE_KIND,
                PortDirection::Output,
                PortTemporal::Flow { closes: true },
            )],
        ),
    ];
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    for definition in definitions {
        startup
            .insert(KindSignature {
                kind: definition.kind_id.as_str().into(),
                startup_parameters: if definition.kind_id.as_str().starts_with("face/") {
                    vec![conduit_plot::StartupParameterSignature {
                        name: "label".into(),
                        value_type: "Text".into(),
                        default: None,
                    }]
                } else {
                    vec![]
                },
            })
            .unwrap();
        profiles.insert_kind(definition).unwrap();
    }
    install_mask_plot_value_aliases(&mut startup).unwrap();
    startup
        .insert_value_kind_alias("Text", kind_id("value/text"))
        .unwrap();
    (startup, profiles)
}

fn admit(source: &str, name: &str) -> MaskPlot {
    let (startup, profiles) = catalogs();
    let syntax = parse_syntax_document(source);
    assert!(syntax.diagnostics.is_empty(), "{:?}", syntax.diagnostics);
    let checked = check_syntax_document(&syntax, &startup).unwrap();
    let expanded = expand_canonical_plot_for_authoring(&checked, name, &profiles).unwrap();
    MaskPlot::admit(&expanded).unwrap()
}

fn host_for(
    expanded: &conduit_plot::ExpandedCanonicalPlot,
    profiles: &ProfileCatalog,
    host_id: &str,
) -> HostAdvertisement {
    let capabilities = expanded
        .gears
        .iter()
        .map(|gear| {
            BackOfferBuilder::new(
                profiles.canonical_kind(&gear.kind_id).unwrap().clone(),
                Back {
                    capability_id: CapabilityId::from(format!("cap/{}", gear.gear_id.as_str())),
                    execution_profile_id: ExecutionProfileId::from("mask/test@1"),
                    implementation_id: ImplementationId::from(format!(
                        "implementation/{}",
                        gear.gear_id.as_str()
                    )),
                    artifact_id: ArtifactId::from(format!("artifact/{}", gear.gear_id.as_str())),
                    host_calls: vec![],
                    resource_requirements: vec![],
                    authority_requirements: vec![],
                },
            )
            .build()
        })
        .collect();
    HostAdvertisement {
        declared_name: None,
        protocol_version: PROTOCOL_VERSION,
        host_id: HostId::from(host_id),
        boot_id: BootId::from(format!(
            "boot/{}",
            host_id.strip_prefix("host/").unwrap_or(host_id)
        )),
        offer_generation: OfferGeneration(1),
        profile: HostProfileId::from("mask/test@1"),
        bases: vec![],
        resources: vec![],
        capabilities,
        planner_capabilities: vec![],
    }
}

fn body_plan_for(planned_masks: &[PlannedMaskPlot]) -> BodyPlan {
    let residents = planned_masks
        .iter()
        .map(|planned| {
            ResidentPlot::new(
                planned.mask.plot_identity.source_document_id.clone(),
                planned.mask.plot_identity.checked_plot_id.clone(),
            )
        })
        .collect::<Vec<_>>();
    let body = Body::born_with_plots(
        BodyWorkset::from_plots(residents.clone()).unwrap(),
        1,
        SignId::from("sign/mask-body-born"),
    )
    .unwrap();
    let wake = body.wake(1, SignId::from("sign/mask-body-woke")).unwrap().1;
    let plots = residents
        .into_iter()
        .zip(planned_masks)
        .map(|(plot, planned)| BodyPlotPlan {
            plot,
            plan: planned.plan.clone(),
        })
        .collect();
    let topologies = planned_masks
        .iter()
        .map(|planned| {
            let first = planned
                .plan
                .fragments
                .iter()
                .flat_map(|fragment| &fragment.placements)
                .next()
                .unwrap()
                .placement_id
                .clone();
            BodyMaskTopology {
                face: BodyFaceSelector {
                    plot: Some(ResidentPlot::new(
                        planned.mask.plot_identity.source_document_id.clone(),
                        planned.mask.plot_identity.checked_plot_id.clone(),
                    )),
                    source_placement_id: None,
                },
                chains: vec![BodyMaskChainPlan {
                    plan: planned.plan.clone(),
                    stage_placement_ids: vec![first],
                }],
            }
        })
        .collect();
    BodyPlan::seal_with_masks(&wake, plots, topologies).unwrap()
}

fn plan_mask(source: &str, name: &str) -> PlannedMaskPlot {
    plan_mask_with_host(source, name).0
}

fn plan_mask_with_host(source: &str, name: &str) -> (PlannedMaskPlot, HostAdvertisement) {
    plan_mask_with_host_on(source, name, "host/mask-test")
}

fn plan_mask_with_host_on(
    source: &str,
    name: &str,
    host_id: &str,
) -> (PlannedMaskPlot, HostAdvertisement) {
    let (startup, profiles) = catalogs();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authoring = expand_canonical_plot_for_authoring(&checked, name, &profiles).unwrap();
    let mask = MaskPlot::admit(&authoring)
        .or_else(|_| MaskPlot::admit_flow(&authoring))
        .unwrap();
    let host = host_for(&authoring.expanded, &profiles, host_id);
    let placements = conduit_planner::default_expanded_placements(
        &authoring.expanded,
        core::slice::from_ref(&host),
    )
    .unwrap();
    let connection_bases = std::collections::BTreeMap::new();
    let line_candidates = std::collections::BTreeMap::new();
    let boundary_limits = authoring
        .front
        .inputs()
        .iter()
        .map(|port| (PortDirection::Input, port))
        .chain(
            authoring
                .front
                .outputs()
                .iter()
                .map(|port| (PortDirection::Output, port)),
        )
        .map(|(direction, port)| {
            (
                conduit_planner::ForeBoundaryKey {
                    direction,
                    front_port_id: port.port_id.clone(),
                    track: conduit_core::ConnectionTrack::Payload,
                },
                conduit_planner::ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: 64 * 1024,
                },
            )
        })
        .collect();
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &authoring,
        core::slice::from_ref(&host),
        &placements,
        &[],
        conduit_planner::PlanningOptions {
            connection_bases: &connection_bases,
            line_candidates: &line_candidates,
            connection_item_capacity: 1,
            connection_byte_capacity: 64 * 1024,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundary_limits,
    )
    .unwrap();
    (
        PlannedMaskPlot::admit(&mask, &plan)
            .or_else(|_| PlannedMaskPlot::admit_flow(&mask, &plan))
            .unwrap(),
        host,
    )
}

fn route_for(body_plan: &BodyPlan, planned: &PlannedMaskPlot, name: &str) -> SealedMaskPlotRoute {
    SealedMaskPlotRoute {
        route_id: format!("route/{name}"),
        mask_plot: planned.mask.plot_identity.clone(),
        plan_id: body_plan.plan_id.clone(),
        child_mask_plan_id: None,
        owner_route_seal_id: None,
        placement_ids: planned
            .plan
            .fragments
            .iter()
            .flat_map(|fragment| &fragment.placements)
            .map(|placement| placement.placement_id.clone())
            .collect(),
        currently_available: true,
    }
}

#[test]
fn two_mask_plots_share_one_body_plan_identity_and_unsealed_masks_refuse() {
    let browser = plan_mask(
        "plot browser (\n >> face: Face\n interaction: FaceInteraction...| >>\n show: Show >>\n) {\n output: web/dom\n input: web/input\n face >> output.face\n output.show >> show\n input.interaction >> interaction\n}\n",
        "browser",
    );
    let spoken = plan_mask(
        "plot alternate-browser (\n >> face: Face\n interaction: FaceInteraction...| >>\n show: Show >>\n) {\n output: web/dom\n input: web/input\n face >> output.face\n output.show >> show\n input.interaction >> interaction\n}\n",
        "alternate-browser",
    );
    assert_ne!(browser.mask.plot_identity, spoken.mask.plot_identity);
    let body_plan = body_plan_for(&[browser.clone(), spoken.clone()]);
    let routes = vec![
        route_for(&body_plan, &browser, "browser"),
        route_for(&body_plan, &spoken, "spoken"),
    ];
    let admitted =
        AdmittedMaskPlotRoutes::new(&body_plan, &[browser.clone(), spoken.clone()], routes)
            .unwrap();
    assert_eq!(admitted.plan_id(), &body_plan.plan_id);
    assert!(admitted
        .routes()
        .iter()
        .all(|route| route.plan_id == body_plan.plan_id));

    let mut forged_body_plan = body_plan.clone();
    forged_body_plan.plan_id = PlanId::from("body-plan/forged");
    assert_eq!(
        AdmittedMaskPlotRoutes::new(
            &forged_body_plan,
            &[browser.clone(), spoken.clone()],
            admitted.routes().to_vec(),
        ),
        Err(MaskRouteAdmissionError::InvalidPlan)
    );

    let possible_but_unsealed = plan_mask(
        "plot late-browser (\n >> face: Face\n interaction: FaceInteraction...| >>\n show: Show >>\n) {\n output: web/dom\n input: web/input\n face >> output.face\n output.show >> show\n input.interaction >> interaction\n}\n",
        "late-browser",
    );
    assert_eq!(
        AdmittedMaskPlotRoutes::new(
            &body_plan,
            core::slice::from_ref(&possible_but_unsealed),
            vec![route_for(
                &body_plan,
                &possible_but_unsealed,
                "late-browser"
            )],
        ),
        Err(MaskRouteAdmissionError::UnsealedMaskPlot)
    );
}

#[path = "mask_plot/owner_face_ensemble.rs"]
mod owner_face_ensemble;

#[test]
fn graphical_browser_and_spoken_masks_are_ordinary_plots_with_one_role_boundary() {
    let native = admit(
        "plot native-graphical (\n >> face: Face\n interaction: FaceInteraction...| >>\n show: Show >>\n) {\n layout: face/layout(\"Laid out Face\")\n compose: face/composite(\"Composed Face\")\n output: display/show\n input: display/input\n face >> layout.face\n layout.scene >> compose.scene\n compose.frame >> output.frame\n output.show >> show\n input.interaction >> interaction\n}\n",
        "native-graphical",
    );
    let browser = admit(
        "plot browser-graphical (\n >> face: Face\n interaction: FaceInteraction...| >>\n show: Show >>\n) {\n output: web/dom\n input: web/input\n face >> output.face\n output.show >> show\n input.interaction >> interaction\n}\n",
        "browser-graphical",
    );
    let spoken = admit(
        "plot spoken (\n voice-name: Text = \"calm\"\n >> face: Face\n interaction: FaceInteraction...| >>\n show: Show >>\n) {\n language: face/aural(\"Spoken Face\")\n voice: speech/synthesize\n output: audio/play\n input: audio/listen\n face >> language.face\n language.text >> voice.text\n voice.audio >> output.audio\n output.show >> show\n input.interaction >> interaction\n}\n",
        "spoken",
    );

    assert_eq!(native.plot_name, "native-graphical");
    assert_eq!(browser.plot_name, "browser-graphical");
    assert_eq!(spoken.plot_name, "spoken");
    assert_ne!(
        native.plot_identity.checked_plot_id,
        browser.plot_identity.checked_plot_id
    );
    assert_ne!(
        browser.plot_identity.checked_plot_id,
        spoken.plot_identity.checked_plot_id
    );
    for mask in [native, browser, spoken] {
        assert_eq!(mask.face_input.front_port_id.as_str(), "face");
        assert_eq!(
            mask.interaction_output.front_port_id.as_str(),
            "interaction"
        );
        assert_eq!(mask.show_output.front_port_id.as_str(), "show");
    }
}

#[test]
fn an_ordinary_plot_without_the_mask_role_boundary_is_not_a_mask() {
    let (startup, profiles) = catalogs();
    let syntax = parse_syntax_document(
        "plot tutorial (\n >> face: Face\n show: Show >>\n) {\n output: web/dom\n face >> output.face\n output.show >> show\n}\n",
    );
    let checked = check_syntax_document(&syntax, &startup).unwrap();
    let expanded = expand_canonical_plot_for_authoring(&checked, "tutorial", &profiles).unwrap();
    assert!(MaskPlot::admit(&expanded).is_err());
}

#[test]
fn the_old_presentation_named_fore_is_not_a_mask_alias() {
    let (startup, profiles) = catalogs();
    let syntax = parse_syntax_document(
        "plot legacy-mask (\n >> presentation: Face\n interaction: FaceInteraction...| >>\n show: Show >>\n) {\n output: web/dom\n input: web/input\n presentation >> output.face\n output.show >> show\n input.interaction >> interaction\n}\n",
    );
    let checked = check_syntax_document(&syntax, &startup).unwrap();
    let expanded = expand_canonical_plot_for_authoring(&checked, "legacy-mask", &profiles).unwrap();
    assert_eq!(
        MaskPlot::admit(&expanded),
        Err(MaskPlotError::MissingFaceInput)
    );
}

#[test]
fn a_standing_mask_requires_matching_closing_face_and_show_flows() {
    let source = "plot standing (
        >> face: Face...|
        interaction: FaceInteraction...| >>
        show: Show...| >>
    ) {
        render: web/stream-dom
        actions: web/input
        face >> render.face
        render.show >> show
        actions.interaction >> interaction
    }";
    let planned = plan_mask(source, "standing");
    assert_eq!(
        PlannedMaskPlot::admit_flow(&planned.mask, &planned.plan),
        Ok(planned.clone())
    );
    assert_eq!(
        PlannedMaskPlot::admit(&planned.mask, &planned.plan),
        Err(MaskPlotError::MissingPlannedBoundary),
    );

    let occurrence = |revision, text: &str| {
        Face::new(
            revision,
            FaceBasis {
                body_id: None,
                wake_id: None,
                source_document_id: None,
                checked_plot_id: None,
                expanded_plot_id: None,
                plan_id: None,
                active_play_id: None,
                sign_ids: vec![],
            },
            vec![FaceSubject {
                identity: "plot/conversation".into(),
                role: FaceRole::Plot,
                name: "Conversation".into(),
            }],
            vec![],
            vec![],
            vec![FaceText {
                subject: "plot/conversation".into(),
                text: text.into(),
            }],
        )
        .unwrap()
    };
    let first = occurrence(1, "First reply");
    let next = occurrence(2, "Follow-up");
    let placement = planned.show_placement();
    let play = bind_active_play(
        &planned.plan.plan_id,
        &placement.host_id,
        &placement.boot_id,
        1,
    );
    let prepare = |face: &Face, sign| {
        MaskShow::prepared_in_flow(
            &planned,
            face,
            play.clone(),
            "plot/conversation".into(),
            "show/standing".into(),
            SignId::from(sign),
        )
        .unwrap()
    };
    let first_show = prepare(&first, "sign/first-reply");
    let next_show = prepare(&next, "sign/follow-up");
    first_show.validate(&first).unwrap();
    next_show.validate(&next).unwrap();
    assert_eq!(
        first_show.show.active_play_id,
        next_show.show.active_play_id
    );
    assert_ne!(first_show.show_id, next_show.show_id);
    assert_eq!(first_show.validate(&next), Err(MaskShowError::StalePlan));
    let retained: MaskShow =
        serde_json::from_slice(&serde_json::to_vec(&next_show).unwrap()).unwrap();
    assert_eq!(retained, next_show);
    retained.validate(&next).unwrap();

    let mixed = source
        .replace("show: Show...| >>", "show: Show >>")
        .replace("web/stream-dom", "web/mixed-dom");
    let (startup, profiles) = catalogs();
    let checked = check_syntax_document(&parse_syntax_document(&mixed), &startup).unwrap();
    let mixed = expand_canonical_plot_for_authoring(&checked, "standing", &profiles).unwrap();
    assert_eq!(
        MaskPlot::admit_flow(&mixed),
        Err(MaskPlotError::MissingShowOutput)
    );
}

#[test]
fn the_ordinary_planner_seals_the_mask_plot_without_a_mask_planner() {
    let source = "plot browser-graphical (\n >> face: Face\n interaction: FaceInteraction...| >>\n show: Show >>\n) {\n output: web/dom\n input: web/input\n face >> output.face\n output.show >> show\n input.interaction >> interaction\n}\n";
    let (startup, profiles) = catalogs();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authoring =
        expand_canonical_plot_for_authoring(&checked, "browser-graphical", &profiles).unwrap();
    let mask = MaskPlot::admit(&authoring).unwrap();
    let host = host_for(&authoring.expanded, &profiles, "host/mask-test");
    let placements = conduit_planner::default_expanded_placements(
        &authoring.expanded,
        core::slice::from_ref(&host),
    )
    .unwrap();
    let connection_bases = std::collections::BTreeMap::new();
    let line_candidates = std::collections::BTreeMap::new();
    let boundary_limits = authoring
        .front
        .inputs()
        .iter()
        .map(|port| (PortDirection::Input, port))
        .chain(
            authoring
                .front
                .outputs()
                .iter()
                .map(|port| (PortDirection::Output, port)),
        )
        .map(|(direction, port)| {
            (
                conduit_planner::ForeBoundaryKey {
                    direction,
                    front_port_id: port.port_id.clone(),
                    track: conduit_core::ConnectionTrack::Payload,
                },
                conduit_planner::ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: 64 * 1024,
                },
            )
        })
        .collect();
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &authoring,
        &[host],
        &placements,
        &[],
        conduit_planner::PlanningOptions {
            connection_bases: &connection_bases,
            line_candidates: &line_candidates,
            connection_item_capacity: 1,
            connection_byte_capacity: 64 * 1024,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundary_limits,
    )
    .unwrap();
    let planned = PlannedMaskPlot::admit(&mask, &plan).unwrap();
    let body_plan = body_plan_for(core::slice::from_ref(&planned));
    let route = SealedMaskPlotRoute {
        route_id: "route/browser".into(),
        mask_plot: mask.plot_identity.clone(),
        plan_id: body_plan.plan_id.clone(),
        child_mask_plan_id: None,
        owner_route_seal_id: None,
        placement_ids: plan
            .fragments
            .iter()
            .flat_map(|fragment| &fragment.placements)
            .map(|placement| placement.placement_id.clone())
            .collect(),
        currently_available: true,
    };
    assert!(AdmittedMaskPlotRoutes::new(
        &body_plan,
        core::slice::from_ref(&planned),
        vec![route.clone()]
    )
    .is_ok());
    assert_eq!(
        AdmittedMaskPlotRoutes::new(
            &body_plan,
            core::slice::from_ref(&planned),
            vec![SealedMaskPlotRoute {
                placement_ids: vec![conduit_core::PlacementId::from("placement/invented")],
                ..route
            }],
        ),
        Err(MaskRouteAdmissionError::MissingPlacement)
    );

    assert_eq!(
        planned.plan.checked_plot_id,
        mask.plot_identity.checked_plot_id
    );
    assert_eq!(
        planned.plan.expanded_plot_id,
        mask.plot_identity.expanded_plot_id
    );
    assert_eq!(planned.show_placement().gear_id, mask.show_output.gear_id);

    let body = conduit_body::Body::born(
        mask.plot_identity.source_document_id.clone(),
        mask.plot_identity.checked_plot_id.clone(),
        1,
        SignId::from("sign/body-born"),
    )
    .unwrap();
    let (body, wake) = body.wake(1, SignId::from("sign/body-woke")).unwrap();
    let face = Face::new(
        1,
        FaceBasis {
            body_id: Some(body.body_id),
            wake_id: Some(wake.wake_id),
            source_document_id: Some(mask.plot_identity.source_document_id.clone()),
            checked_plot_id: Some(mask.plot_identity.checked_plot_id.clone()),
            expanded_plot_id: Some(mask.plot_identity.expanded_plot_id.clone()),
            plan_id: Some(PlanId::from("plan/application-face-source")),
            active_play_id: None,
            sign_ids: vec![SignId::from("sign/face")],
        },
        vec![FaceSubject {
            identity: "mask/plot".into(),
            role: FaceRole::Plot,
            name: "Browser graphical Mask Plot".into(),
        }],
        vec![],
        vec![],
        vec![FaceText {
            subject: "mask/plot".into(),
            text: "One ordinary Plot presents this Face".into(),
        }],
    )
    .unwrap();
    let terminal = planned.show_placement();
    let active_play = bind_active_play(&plan.plan_id, &terminal.host_id, &terminal.boot_id, 1);
    let show = MaskShow::prepared(
        &planned,
        &face,
        active_play,
        "mask/plot".into(),
        "browser/document".into(),
        SignId::from("sign/show-prepared"),
    )
    .unwrap()
    .transition(
        ManifestationLifecycle::Available,
        SignId::from("sign/show-available"),
    )
    .unwrap();
    show.validate(&face).unwrap();
    // This ordinary planner fixture is not a complete typed Mask topology.
    // A valid Face still reaches that unchanged plan admission refusal.
    assert_eq!(
        show.show.validate_against_mask_topology(&face, &plan),
        Err(conduit_face::ManifestationError::InvalidPlan)
    );
    // Keep the acknowledged identity and plan unchanged while corrupting the
    // content they bind. Neither shared checked validation nor the standalone
    // naked-Face topology entrance may trust that old identity.
    let mut tampered = face.clone();
    tampered.text[0].text.push_str(" tampered");
    assert_eq!(show.validate(&tampered), Err(MaskShowError::StaleFace));
    assert_eq!(
        show.show.validate_against_mask_topology(&tampered, &plan),
        Err(conduit_face::ManifestationError::InvalidFace)
    );
    let mut invalid_reference = face.clone();
    invalid_reference.text[0].subject = "missing/subject".into();
    assert_eq!(
        show.validate(&invalid_reference),
        Err(MaskShowError::StaleFace)
    );
    assert_eq!(
        show.show
            .validate_against_mask_topology(&invalid_reference, &plan),
        Err(conduit_face::ManifestationError::InvalidFace)
    );
    assert_eq!(show.mask_plot, mask.plot_identity);
    assert_eq!(
        show.face_plan_id,
        Some(PlanId::from("plan/application-face-source"))
    );
    assert_ne!(
        show.face_plan_id,
        Some(show.planned_mask.plan.plan_id.clone())
    );
    assert_eq!(show.planned_mask.plan.plan_id, plan.plan_id);
    assert_eq!(
        face.basis.plan_id.as_ref().unwrap().as_str(),
        "plan/application-face-source"
    );
    assert_ne!(
        face.basis.plan_id.as_ref(),
        Some(&show.planned_mask.plan.plan_id),
        "the application Plan that produced Face truth remains distinct from the Mask Plan that realized its Show"
    );

    let mut resting_basis = face.basis.clone();
    resting_basis.wake_id = None;
    resting_basis.source_document_id = None;
    resting_basis.checked_plot_id = None;
    resting_basis.expanded_plot_id = None;
    resting_basis.plan_id = None;
    resting_basis.active_play_id = None;
    resting_basis.sign_ids.clear();
    let resting = face.with_basis(resting_basis).unwrap();
    let next_play = bind_active_play(&plan.plan_id, &terminal.host_id, &terminal.boot_id, 2);
    let resting_show = MaskShow::prepared(
        &planned,
        &resting,
        next_play,
        "mask/plot".into(),
        "browser/document".into(),
        SignId::from("sign/resting-show-prepared"),
    )
    .unwrap();
    resting_show.validate(&resting).unwrap();
    assert_eq!(resting_show.face_plot, None);
    assert_eq!(resting_show.face_plan_id, None);
    assert_ne!(resting_show.show_id, show.show_id);
    assert_eq!(show.validate(&resting), Err(MaskShowError::StalePlan));
}

#[test]
fn seven_segment_source_is_an_ordinary_mask_with_one_role_boundary() {
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    install_mask_plot_value_aliases(&mut startup).unwrap();
    conduit_face::install_mask_mechanism_catalog(&mut startup, &mut profiles).unwrap();
    let syntax = parse_syntax_document(include_str!(
        "../../../plots/seven-segment-mask/main.conduit"
    ));
    assert!(syntax.diagnostics.is_empty());
    let checked = check_syntax_document(&syntax, &startup).unwrap();
    let expanded =
        expand_canonical_plot_for_authoring(&checked, "seven-segment", &profiles).unwrap();
    let mask = MaskPlot::admit(&expanded).unwrap();
    assert_eq!(mask.plot_name, "seven-segment");
    assert_eq!(mask.face_input.front_port_id.as_str(), "face");
    assert_eq!(
        mask.interaction_output.front_port_id.as_str(),
        "interaction"
    );
    assert_eq!(mask.show_output.front_port_id.as_str(), "show");
}

#[path = "mask_plot/wire.rs"]
mod wire;

#[path = "mask_plot/borrowed_validation.rs"]
mod borrowed_validation;
