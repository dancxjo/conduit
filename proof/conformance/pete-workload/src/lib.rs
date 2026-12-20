//! Fixed deterministic topology proving Pete workload planning and projection.

#[cfg(test)]
#[path = "authored_energy.rs"]
mod authored_energy;

#[cfg(test)]
#[path = "authored_memory.rs"]
mod authored_memory;

#[cfg(test)]
mod tests {
    use conduit_ai::{
        TemporalEvidenceIdentities, TemporalEvidenceIdentity, TemporalEvidenceSelection,
        TemporalRetrievalIntent,
    };
    use conduit_body::{Body, BodyPlan, BodyPlayIdentity, BodyPlotPlan, BodyWorkset};
    use conduit_composite::{
        KernelCompositeBoundary, KernelCompositeDefinition, KernelCompositeFrontBinding,
        KernelCompositeHost, KernelOperationRegistry,
    };
    use conduit_core::{
        ArtifactId, BootId, CapabilityId, CapabilityLimits, ExecutionProfileId, FailureReason,
        HostAdvertisement, HostCallContractId, HostCallRequirement, HostId, HostProfileId,
        ImplementationId, ImplementationOffer, OfferGeneration, Plan, SignId, TemporalInstant,
        TemporalScale, ValuePayload,
    };
    use conduit_face::{
        Face, FaceBasis, FaceDisclosure, FaceDisclosureLevel, FaceRole, FaceSubject, FaceText,
    };
    use conduit_human::{
        body_self_experience, inspect_current_experience_item, BodySelfObservation,
        CurrentExperience, ExperienceCertainty, ExperienceLimits, ExperienceSourceRef,
        ExperienceTemporalPolicy, ExperienceTemporalRole, SourceAvailability, SourceObservation,
        MAXIMUM_BODY_SELF_STATE_BYTES,
    };
    use conduit_pete::{
        reviewed_pete_workload, BoundedAutobiography, CapabilityCondition, ExperienceCandidate,
        ExperienceKind, ExperienceProvenance, HomeostasisHostAdapter, HomeostasisKernelFactory,
        HomeostasisPowerProjection, HomeostasisPowerProjectionFactory, HomeostaticInputs,
        MemoryQueryRefusal, PeteWorkloadRole, PowerCondition, PressureCondition,
        ReviewedPeteWorkload, SafetyCondition, Sensitivity, ThermalCondition,
        HOMEOSTASIS_ASSEMBLY_IMPLEMENTATION, HOMEOSTASIS_ASSEMBLY_KIND, HOMEOSTASIS_IMPLEMENTATION,
        HOMEOSTASIS_POLICY_REVISION, HOMEOSTASIS_POWER_PROJECTION_CALL,
        HOMEOSTASIS_POWER_PROJECTION_IMPLEMENTATION, HOMEOSTASIS_POWER_PROJECTION_KIND,
        HOMEOSTASIS_REDUCE_KIND, HOMEOSTATIC_STATE_KIND,
    };
    use conduit_pete::{
        MAXIMUM_MEMORY_RESULT_WIRE_BYTES, PETE_MEMORY_PROJECT_CALL,
        PETE_MEMORY_PROJECT_IMPLEMENTATION, PETE_MEMORY_PROJECT_KIND, PETE_MEMORY_STORE_CALL,
        PETE_MEMORY_STORE_IMPLEMENTATION, PETE_MEMORY_STORE_KIND,
    };
    use conduit_planner::{
        default_expanded_placements, plan_expanded_canonical, plan_expanded_canonical_with_options,
        PlanningOptions,
    };
    use conduit_plot::rust_binding::BoundedSequence;
    use conduit_plot::{CompositeFrontTerminal, ExpandedAuthoringPlot};
    use conduit_std_host::StdHost;

    #[test]
    fn one_body_spans_three_required_hosts_and_survives_optional_browser_loss() {
        let workload = reviewed_pete_workload().unwrap();
        let forebrain = proof_host(
            &workload,
            "proof/pete-forebrain",
            "proof/forebrain-boot",
            &[
                PeteWorkloadRole::HistoricalIndex,
                PeteWorkloadRole::Conversation,
                PeteWorkloadRole::Homeostasis,
            ],
        );
        let motherbrain = proof_host(
            &workload,
            "proof/pete-motherbrain",
            "proof/motherbrain-boot",
            &[PeteWorkloadRole::AutobiographicalMemory],
        );
        let brainstem = proof_host(
            &workload,
            "proof/pete-brainstem",
            "proof/brainstem-boot",
            &[PeteWorkloadRole::Situation],
        );
        let browser = proof_host(
            &workload,
            "proof/pete-optional-browser",
            "proof/browser-boot",
            &[PeteWorkloadRole::Conversation],
        );
        let initial_hosts = [
            forebrain.clone(),
            motherbrain.clone(),
            brainstem.clone(),
            browser,
        ];
        let body = Body::born_with_plots(
            workload.initial.clone(),
            21,
            SignId::from("proof/pete-body-born"),
        )
        .unwrap();
        let (_, wake) = body.wake(1, SignId::from("proof/pete-wake")).unwrap();
        let first = BodyPlan::seal(&wake, proof_plans(&workload, &initial_hosts, true)).unwrap();
        let wake = wake
            .body_plan_ready(&first, SignId::from("proof/pete-plan-a-ready"))
            .unwrap();
        let first_play = BodyPlayIdentity::bind(&first, 1);
        let wake = wake
            .body_play_started(
                &first,
                &first_play,
                SignId::from("proof/pete-play-a-started"),
            )
            .unwrap();
        assert_eq!(first.body_id, body.body_id);
        assert_eq!(first.plots.len(), 5);
        assert!(first.plots.iter().all(|plot| plot
            .plan
            .fragments
            .iter()
            .any(|fragment| !fragment.placements.is_empty())));
        assert_eq!(hosts_in(&first).len(), 4);
        assert!(hosts_in(&first).contains("proof/pete-forebrain"));
        assert!(hosts_in(&first).contains("proof/pete-motherbrain"));
        assert!(hosts_in(&first).contains("proof/pete-brainstem"));
        assert!(hosts_in(&first).contains("proof/pete-optional-browser"));

        let old_plan = first.clone();
        let required_hosts = [forebrain, motherbrain, brainstem];
        let wake = wake
            .became_unsatisfied(
                &first.plan_id,
                SignId::from("proof/pete-browser-offers-left"),
            )
            .unwrap();
        let replacement =
            BodyPlan::seal(&wake, proof_plans(&workload, &required_hosts, false)).unwrap();
        let wake = wake
            .body_plan_ready(&replacement, SignId::from("proof/pete-plan-b-ready"))
            .unwrap();
        let replacement_play = BodyPlayIdentity::bind(&replacement, 2);
        let _wake = wake
            .body_play_started(
                &replacement,
                &replacement_play,
                SignId::from("proof/pete-play-b-started"),
            )
            .unwrap();
        assert_eq!(replacement.body_id, first.body_id);
        assert_ne!(replacement.plan_id, first.plan_id);
        assert_eq!(replacement.plots.len(), 5);
        assert_eq!(hosts_in(&replacement).len(), 3);
        assert!(!hosts_in(&replacement).contains("proof/pete-optional-browser"));
        assert!(hosts_in(&replacement).contains("proof/pete-forebrain"));
        assert_eq!(first, old_plan, "the replaced Plan projection is immutable");
    }

    #[test]
    fn second_episode_retrieves_first_and_provider_loss_stays_explicit() {
        let workload = reviewed_pete_workload().unwrap();
        let body =
            Body::born_with_plots(workload.initial, 21, SignId::from("proof/pete-body-born"))
                .unwrap();
        let body_identity = body.body_id.as_str().to_owned();
        let mut memory = BoundedAutobiography::new(4).unwrap();
        memory
            .retain(
                ExperienceCandidate {
                    identity: "experience/pete/episode-a/resistor-change".into(),
                    kind: ExperienceKind::HumanStatement,
                    content: b"I changed the resistor.".to_vec(),
                    provenance: vec![ExperienceProvenance {
                        source_identity: "sign/human/episode-a/utterance".into(),
                        event_at_millis: 1_000,
                        recorded_at_millis: 1_001,
                        body_identity: body_identity.clone(),
                        host_identity: Some("proof/pete-motherbrain".into()),
                        boot_identity: Some("proof/motherbrain-boot".into()),
                        plan_identity: Some("proof/pete-plan-a".into()),
                        play_identity: Some("proof/pete-play-a".into()),
                    }],
                    sensitivity: Sensitivity::LocalPrivate,
                    supersedes: None,
                    explicit_remember: true,
                },
                true,
            )
            .unwrap();

        let selected = memory
            .select_temporal(2_000, &TemporalRetrievalIntent::LatestEvidence, true)
            .unwrap();
        assert_eq!(
            selected,
            TemporalEvidenceSelection::selected(
                TemporalEvidenceIdentities::new(
                    BoundedSequence::try_from_iter([TemporalEvidenceIdentity::new(
                        "experience/pete/episode-a/resistor-change".into(),
                    )
                    .unwrap(),])
                    .unwrap(),
                )
                .unwrap(),
            )
            .unwrap()
        );
        let retained = memory.records(true).unwrap();
        assert_eq!(retained[0].candidate.provenance[0].event_at_millis, 1_000);
        assert_eq!(
            retained[0].candidate.provenance[0].recorded_at_millis,
            1_001
        );
        assert_eq!(
            retained[0].candidate.provenance[0].body_identity,
            body_identity
        );

        memory.set_provider_available(false);
        assert_eq!(
            memory.select_temporal(2_100, &TemporalRetrievalIntent::LatestEvidence, true),
            Err(MemoryQueryRefusal::ProviderUnavailable)
        );
        assert_eq!(body.body_id.as_str(), body_identity);
    }

    #[test]
    fn standing_homeostasis_play_revises_experience_and_presenter_without_action() {
        let workload = reviewed_pete_workload().unwrap();
        let resident = workload
            .resident_plots
            .iter()
            .find(|item| item.role == PeteWorkloadRole::Homeostasis)
            .unwrap();
        let host = proof_host(
            &workload,
            "proof/pete-forebrain",
            "proof/forebrain-boot",
            &[PeteWorkloadRole::Homeostasis],
        );
        let placements =
            default_expanded_placements(&resident.expanded, std::slice::from_ref(&host)).unwrap();
        let plan = plan_expanded_canonical_with_options(
            &resident.expanded,
            &[host],
            &placements,
            &["conduit.base/local@1".into()],
            PlanningOptions {
                connection_bases: &Default::default(),
                line_candidates: &Default::default(),
                connection_item_capacity: 1,
                connection_byte_capacity: 8_192,
                authority_grants: &[],
                protected_resource_grants: &[],
                line_offers: &[],
            },
        )
        .unwrap();
        assert!(plan.fragments[0].placements.iter().any(|placement| {
            placement.kind_id.as_str() == HOMEOSTASIS_ASSEMBLY_KIND
                && placement.configuration.iter().any(|entry| {
                    entry.key == "policy-revision"
                        && entry.value
                            == conduit_core::ConfigurationValue::Text(
                                HOMEOSTASIS_POLICY_REVISION.into(),
                            )
                })
        }));
        let workset = BodyWorkset::from_plots([resident.plot.clone()]).unwrap();
        let body =
            Body::born_with_plots(workset, 21, SignId::from("proof/pete-body-born")).unwrap();
        let (body, wake) = body.wake(1, SignId::from("proof/pete-wake")).unwrap();
        let body_plan = BodyPlan::seal(
            &wake,
            vec![BodyPlotPlan {
                plot: resident.plot.clone(),
                plan: plan.clone(),
            }],
        )
        .unwrap();
        let play = BodyPlayIdentity::bind(&body_plan, 1);

        let revisions = [
            inputs(99, 300, false, 300, false, true),
            inputs(100, 90, true, 850, true, false),
            inputs(101, 90, true, 850, false, false),
        ];
        for (revision, source_inputs) in revisions.iter().enumerate() {
            let reduced_at = at(100 + revision as u64);
            let canonical_state =
                execute_homeostasis(&resident.authoring, &plan, source_inputs, &reduced_at, None);
            let reduction_sign = SignId::from(format!("proof/homeostasis/reduction/{revision}"));
            let observation = BodySelfObservation {
                state_kind: conduit_core::kind_id(HOMEOSTATIC_STATE_KIND),
                canonical_state,
                observation_sign_id: reduction_sign.clone(),
                observed_at: reduced_at,
                certainty: ExperienceCertainty::Certain,
                source_refs: source_refs(source_inputs),
            };
            let item = body_self_experience(
                format!("self/homeostasis/{revision}"),
                &observation,
                ExperienceTemporalRole::Current,
            )
            .unwrap();
            let mut experience = current_experience(100 + revision as u64);
            experience.try_admit(item).unwrap();
            assert_eq!(experience.items().len(), 1);
            let subject = format!("self/homeostasis/{revision}");
            let mut basis_signs = vec![reduction_sign];
            basis_signs.extend(source_refs(source_inputs).into_iter().filter_map(|source| {
                match source {
                    ExperienceSourceRef::Sign(sign) => Some(sign),
                    _ => None,
                }
            }));
            let face = Face::new_with_semantics(
                4,
                FaceBasis {
                    body_id: None,
                    wake_id: None,
                    source_document_id: None,
                    checked_plot_id: None,
                    expanded_plot_id: None,
                    plan_id: None,
                    active_play_id: None,
                    sign_ids: basis_signs,
                },
                vec![FaceSubject {
                    identity: subject.clone(),
                    role: FaceRole::Info,
                    name: "Homeostatic state".into(),
                }],
                vec![],
                vec![],
                vec![FaceText {
                    subject: subject.clone(),
                    text: "Pete's current structured self-state.".into(),
                }],
                vec![],
                vec![FaceDisclosure {
                    subject: subject.clone(),
                    level: FaceDisclosureLevel::Primary,
                }],
            )
            .unwrap();
            let trace = inspect_current_experience_item(&experience, &subject).unwrap();
            assert!(face
                .subjects
                .iter()
                .any(|candidate| candidate.identity == subject));
            assert!(trace.item.sources.iter().all(|source| match source {
                ExperienceSourceRef::Sign(sign_id) => face.basis.sign_ids.contains(sign_id),
                _ => true,
            }));
            let manifestation = conduit_face::render_linear_face(&face).unwrap();
            assert!(format!("{manifestation:?}").contains("structured self-state"));
        }
        assert_eq!(body.body_id, body_plan.body_id);
        assert_eq!(play.body_id, body.body_id);
        assert_eq!(play.plan_id, body_plan.plan_id);
    }

    pub(super) fn at(ticks: u64) -> TemporalInstant {
        TemporalInstant {
            ticks,
            scale: TemporalScale::Milliseconds,
            clock_basis: "proof/pete-homeostasis".into(),
            resolution_ticks: 1,
            uncertainty_ticks: 0,
        }
    }

    fn observed<T>(source: &str, value: T, ticks: u64) -> SourceObservation<T> {
        SourceObservation {
            source_identity: source.into(),
            subject_identity: source.into(),
            availability: SourceAvailability::Present,
            value: Some(value),
            observation_sign_id: Some(SignId::from(format!("sign/{source}/{ticks}"))),
            observed_at: Some(at(ticks)),
            freshness_limit_ticks: 5,
            uncertainty_permille: 0,
            calibration_profile_identity: Some(format!("calibration/{source}@1")),
        }
    }

    pub(super) fn inputs(
        ticks: u64,
        reserve: u16,
        charging: bool,
        pressure: u16,
        inhibited: bool,
        capability: bool,
    ) -> HomeostaticInputs {
        HomeostaticInputs {
            power: observed(
                "create/battery",
                PowerCondition {
                    reserve_permille: reserve,
                    charging,
                },
                ticks,
            ),
            thermal: observed(
                "motherbrain/thermal",
                ThermalCondition {
                    milli_celsius: 60_000,
                },
                ticks,
            ),
            compute_pressure: observed(
                "motherbrain/compute",
                PressureCondition {
                    pressure_permille: pressure,
                },
                ticks,
            ),
            storage_pressure: observed(
                "motherbrain/storage",
                PressureCondition {
                    pressure_permille: 300,
                },
                ticks,
            ),
            motion_safety: observed(
                "brainstem/safety",
                SafetyCondition {
                    motion_available: true,
                    inhibited,
                },
                ticks,
            ),
            important_capability: observed(
                "provider/model",
                CapabilityCondition {
                    available: capability,
                },
                ticks,
            ),
        }
    }

    fn current_experience(ticks: u64) -> CurrentExperience {
        CurrentExperience::new(
            ExperienceLimits {
                maximum_items: 4,
                maximum_current_items: 4,
                maximum_recent_items: 4,
                maximum_stale_items: 4,
                maximum_historical_items: 4,
                maximum_items_per_domain: 4,
                maximum_model_derived_items: 4,
                maximum_selected_memory_items: 4,
                maximum_source_refs: 16,
                maximum_relationships: 4,
                maximum_item_bytes: MAXIMUM_BODY_SELF_STATE_BYTES,
                maximum_encoded_bytes: 16_384,
                maximum_conflict_alternatives: 2,
                maximum_identity_bytes: 128,
            },
            at(ticks),
            ExperienceTemporalPolicy::new(5, 20).unwrap(),
        )
        .unwrap()
    }

    fn source_refs(inputs: &HomeostaticInputs) -> Vec<ExperienceSourceRef> {
        [
            &inputs.power.source_identity,
            &inputs.thermal.source_identity,
            &inputs.compute_pressure.source_identity,
            &inputs.storage_pressure.source_identity,
            &inputs.motion_safety.source_identity,
            &inputs.important_capability.source_identity,
        ]
        .into_iter()
        .map(|source_id| ExperienceSourceRef::Source {
            source_id: source_id.clone(),
        })
        .chain(
            [
                &inputs.power.observation_sign_id,
                &inputs.thermal.observation_sign_id,
                &inputs.compute_pressure.observation_sign_id,
                &inputs.storage_pressure.observation_sign_id,
                &inputs.motion_safety.observation_sign_id,
                &inputs.important_capability.observation_sign_id,
            ]
            .into_iter()
            .flatten()
            .cloned()
            .map(ExperienceSourceRef::Sign),
        )
        .collect()
    }

    pub(super) fn resident_composite(
        authored: &ExpandedAuthoringPlot,
        plan: &Plan,
    ) -> KernelCompositeDefinition {
        let placements = &plan.fragments[0].placements;
        let bind = |binding: &conduit_plot::AuthoringFrontBinding,
                    descriptor: &conduit_core::PortDescriptor| {
            let target = placements
                .iter()
                .find(|placement| placement.gear_id == binding.gear_id)
                .unwrap();
            KernelCompositeFrontBinding {
                external_port: descriptor.clone(),
                internal_child: target.host_id.clone(),
                internal_placement_id: target.placement_id.clone(),
                internal_port_id: binding.gear_port_id.clone(),
                terminal: CompositeFrontTerminal::Independent,
            }
        };
        let boundary = KernelCompositeBoundary {
            input_fronts: authored
                .input_bindings
                .iter()
                .map(|binding| {
                    bind(
                        binding,
                        authored
                            .front
                            .inputs()
                            .iter()
                            .find(|port| port.port_id == binding.front_port_id)
                            .unwrap(),
                    )
                })
                .collect(),
            output_fronts: authored
                .output_bindings
                .iter()
                .map(|binding| {
                    bind(
                        binding,
                        authored
                            .front
                            .outputs()
                            .iter()
                            .find(|port| port.port_id == binding.front_port_id)
                            .unwrap(),
                    )
                })
                .collect(),
        };
        KernelCompositeDefinition {
            host_id: HostId::from("proof/pete-resident-composite"),
            boot_id: BootId::from("proof/pete-resident-composite-boot"),
            offer_generation: OfferGeneration(1),
            profile: HostProfileId::from("proof/pete-resident@1"),
            external_capability: conduit_core::capability_offer_from_parts! {
                semantic_contract: Default::default(),
                startup_parameters: vec![],
                shorthand: None,
                capability_id: CapabilityId::from("run"),
                kind_id: conduit_core::kind_id("proof/pete-homeostasis-composite"),
                kind_contract_revision: conduit_core::KindIdentity::from(
                    "proof/pete-homeostasis-composite@1",
                ),
                implementation: ImplementationOffer {
                    execution_profile_id: ExecutionProfileId::from("proof/pete-resident@1"),
                    implementation_id: ImplementationId::from("proof/pete-homeostasis-composite@1"),
                    artifact_id: ArtifactId::from("proof/pete-homeostasis-composite-artifact@1"),
                },
                inputs: authored.front.inputs().to_vec(),
                outputs: authored.front.outputs().to_vec(),
                host_calls: vec![],
                resource_requirements: vec![],
                authority_requirements: vec![],
                limits: CapabilityLimits {
                    max_active_instances: 1,
                    max_queue_items: 8,
                    max_queue_bytes: 131_072,
                },
            },
            internal_plan: plan.clone(),
            boundary,
            failure_translation: FailureReason::CompositeCapabilityFailed,
        }
    }

    pub(super) fn execute_homeostasis(
        authored: &ExpandedAuthoringPlot,
        plan: &Plan,
        inputs: &HomeostaticInputs,
        reduced_at: &TemporalInstant,
        energy: Option<ValuePayload>,
    ) -> Vec<u8> {
        let placements = &plan.fragments[0].placements;
        let placement = placements
            .iter()
            .find(|gear| {
                matches!(
                    gear.kind_id.as_str(),
                    HOMEOSTASIS_ASSEMBLY_KIND | HOMEOSTASIS_REDUCE_KIND
                )
            })
            .unwrap();
        let projection = placements
            .iter()
            .find(|gear| gear.kind_id.as_str() == HOMEOSTASIS_POWER_PROJECTION_KIND)
            .map(HomeostasisPowerProjection::from_placement)
            .transpose()
            .unwrap();
        let definition = resident_composite(authored, plan);
        let mut adapter = HomeostasisHostAdapter::from_placement(placement).unwrap();
        let mut registry = KernelOperationRegistry::new();
        let factory = if placement.kind_id.as_str() == HOMEOSTASIS_ASSEMBLY_KIND {
            HomeostasisKernelFactory::authored_energy_assembly()
        } else {
            HomeostasisKernelFactory::default()
        };
        registry.install(factory).unwrap();
        if projection.is_some() {
            registry.install(HomeostasisPowerProjectionFactory).unwrap();
            registry
                .install(conduit_std_host::flow_activation::LocalExpressionFactory)
                .unwrap();
        }
        let mut host = KernelCompositeHost::prepare(definition, &registry).unwrap();
        host.start().unwrap();
        let types = conduit_pete::homeostasis_registered_types();
        let payload = |name: &str, encoded: Vec<u8>| ValuePayload {
            value_kind: types
                .iter()
                .find(|(candidate, _)| *candidate == name)
                .unwrap()
                .1
                .profile()
                .unwrap()
                .value_kind()
                .clone(),
            encoded,
        };
        for (port, value) in [
            (
                "power",
                payload(
                    "PetePowerObservation",
                    conduit_pete::encode_power_observation(&inputs.power).unwrap(),
                ),
            ),
            (
                "thermal",
                payload(
                    "PeteThermalObservation",
                    conduit_pete::encode_thermal_observation(&inputs.thermal).unwrap(),
                ),
            ),
            (
                "compute-pressure",
                payload(
                    "PeteComputePressureObservation",
                    conduit_pete::encode_pressure_observation(&inputs.compute_pressure, false)
                        .unwrap(),
                ),
            ),
            (
                "storage-pressure",
                payload(
                    "PeteStoragePressureObservation",
                    conduit_pete::encode_pressure_observation(&inputs.storage_pressure, true)
                        .unwrap(),
                ),
            ),
            (
                "motion-safety",
                payload(
                    "PeteMotionSafetyObservation",
                    conduit_pete::encode_safety_observation(&inputs.motion_safety).unwrap(),
                ),
            ),
            (
                "important-capability",
                payload(
                    "PeteImportantCapabilityObservation",
                    conduit_pete::encode_capability_observation(&inputs.important_capability)
                        .unwrap(),
                ),
            ),
            (
                "reduction-at",
                payload(
                    "PeteReductionInstant",
                    conduit_pete::encode_reduction_instant(reduced_at).unwrap(),
                ),
            ),
        ] {
            host.admit_input(&conduit_core::port_id(port), 0, &value)
                .unwrap();
        }
        if let Some(value) = energy {
            host.admit_input(&conduit_core::port_id("energy"), 0, &value)
                .unwrap();
        }
        for _ in 0..128 {
            host.step().unwrap();
            while let Some(request) = host.next_host_request() {
                let call = host.host_request_view(&request).unwrap().request.request;
                let obligation = host.host_request_obligation(&request).unwrap().clone();
                let request = host
                    .admit_host_request(
                        &request,
                        &obligation.host,
                        &obligation.resources,
                        &obligation.authorities,
                    )
                    .unwrap();
                let input = host.host_request_input(&request).unwrap().to_vec();
                let result = if obligation.requirement.contract_id.as_str()
                    == HOMEOSTASIS_POWER_PROJECTION_CALL
                {
                    Some(projection.as_ref().unwrap().project(&input).unwrap())
                } else {
                    adapter.handle(call, &input).unwrap()
                };
                match result {
                    Some(output) => host.complete_host_call_bytes(&request, &output).unwrap(),
                    None => host
                        .complete_host_call(
                            &request,
                            conduit_kernel::HostCallOutcome {
                                disposition: conduit_kernel::HostCallDisposition::Completed,
                                output: None,
                                failure: None,
                            },
                        )
                        .unwrap(),
                }
            }
            if let Some((_, output)) = host.output(&conduit_core::port_id("state")).unwrap() {
                return output.encoded;
            }
        }
        panic!("executable homeostasis Gear produced no state")
    }

    pub(super) fn proof_host(
        workload: &ReviewedPeteWorkload,
        host_id: &str,
        boot_id: &str,
        roles: &[PeteWorkloadRole],
    ) -> HostAdvertisement {
        let mut host = StdHost::new().advertisement().clone();
        host.host_id = HostId::from(host_id);
        host.boot_id = BootId::from(boot_id);
        host.capabilities = workload
            .resident_plots
            .iter()
            .filter(|item| workload.initial.contains(&item.plot) && roles.contains(&item.role))
            .flat_map(|item| &item.expanded.gears)
            .enumerate()
            .map(|(index, gear)| {
                if (gear.gear_id.as_str().starts_with("pete-homeostasis/") || gear.gear_id.as_str().starts_with("pete-memory/"))
                    && gear.kind_id.as_str().starts_with("conduitese/pure-expression/")
                {
                    let conduit_core::ConfigurationValue::Text(encoded) = &gear.configuration[0].value else {
                        panic!("expected the checked Body policy expression");
                    };
                    let program = conduit_plot::PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
                    return conduit_std_host::flow_activation::pure_expression_local_offer(&program).unwrap();
                }
                let host_call = match gear.kind_id.as_str() {
                    HOMEOSTASIS_POWER_PROJECTION_KIND => Some((HOMEOSTASIS_POWER_PROJECTION_CALL, 8_192)),
                    HOMEOSTASIS_ASSEMBLY_KIND | HOMEOSTASIS_REDUCE_KIND => Some(("conduit.pete/homeostasis-reduce-host@1", 8_192)),
                    PETE_MEMORY_PROJECT_KIND => Some((PETE_MEMORY_PROJECT_CALL, MAXIMUM_MEMORY_RESULT_WIRE_BYTES as u32)),
                    PETE_MEMORY_STORE_KIND => Some((PETE_MEMORY_STORE_CALL, MAXIMUM_MEMORY_RESULT_WIRE_BYTES as u32)),
                    _ => None,
                };
                conduit_core::capability_offer_from_parts! {
                    semantic_contract: gear.semantic_contract.clone(),
                    startup_parameters: gear.startup_parameters.clone(),
                    shorthand: gear.shorthand.clone(),
                    capability_id: CapabilityId::from(format!("proof/{host_id}/{index}")),
                    kind_id: gear.kind_id.clone(),
                    kind_contract_revision: gear.kind_contract_revision.clone(),
                    inputs: gear.inputs.clone(),
                    outputs: gear.outputs.clone(),
                    implementation: ImplementationOffer {
                        execution_profile_id: ExecutionProfileId::from("proof/pete-workload@1"),
                        implementation_id: match gear.kind_id.as_str() {
                            HOMEOSTASIS_POWER_PROJECTION_KIND => ImplementationId::from(HOMEOSTASIS_POWER_PROJECTION_IMPLEMENTATION),
                            HOMEOSTASIS_ASSEMBLY_KIND => ImplementationId::from(HOMEOSTASIS_ASSEMBLY_IMPLEMENTATION),
                            HOMEOSTASIS_REDUCE_KIND => ImplementationId::from(HOMEOSTASIS_IMPLEMENTATION),
                            PETE_MEMORY_PROJECT_KIND => ImplementationId::from(PETE_MEMORY_PROJECT_IMPLEMENTATION),
                            PETE_MEMORY_STORE_KIND => ImplementationId::from(PETE_MEMORY_STORE_IMPLEMENTATION),
                            _ => ImplementationId::from(format!("proof/{host_id}/{index}@1")),
                        },
                        artifact_id: ArtifactId::from("proof/pete-workload-fixture@1"),
                    },
                    host_calls: host_call.into_iter().map(|(contract, maximum_bytes)| HostCallRequirement {
                        contract_id: HostCallContractId::from(contract),
                        target_kind: None,
                        maximum_in_flight: 1,
                        maximum_input_bytes: maximum_bytes,
                        maximum_output_bytes: maximum_bytes,
                    }).collect(),
                    resource_requirements: Vec::new(),
                    authority_requirements: Vec::new(),
                    limits: CapabilityLimits {
                        max_active_instances: 8,
                        max_queue_items: 64,
                        max_queue_bytes: 1_048_576,
                    },
                }
            })
            .collect();
        host.capabilities
            .sort_by(|left, right| left.capability_id.cmp(&right.capability_id));
        host
    }

    fn proof_plans(
        workload: &ReviewedPeteWorkload,
        hosts: &[HostAdvertisement],
        use_browser: bool,
    ) -> Vec<BodyPlotPlan> {
        workload
            .resident_plots
            .iter()
            .filter(|item| workload.initial.contains(&item.plot))
            .map(|item| {
                let selected_host = hosts
                    .iter()
                    .find(|host| host.host_id.as_str() == selected_host_id(item.role, use_browser))
                    .unwrap();
                let placements = default_expanded_placements(
                    &item.expanded,
                    std::slice::from_ref(selected_host),
                )
                .unwrap();
                let plan = plan_expanded_canonical(
                    &item.expanded,
                    std::slice::from_ref(selected_host),
                    &placements,
                    &["conduit.base/local@1".into()],
                )
                .unwrap();
                BodyPlotPlan {
                    plot: item.plot.clone(),
                    plan,
                }
            })
            .collect()
    }

    fn selected_host_id(role: PeteWorkloadRole, use_browser: bool) -> &'static str {
        match role {
            PeteWorkloadRole::Situation => "proof/pete-brainstem",
            PeteWorkloadRole::AutobiographicalMemory => "proof/pete-motherbrain",
            PeteWorkloadRole::HistoricalIndex => "proof/pete-forebrain",
            PeteWorkloadRole::Conversation if use_browser => "proof/pete-optional-browser",
            PeteWorkloadRole::Conversation => "proof/pete-forebrain",
            PeteWorkloadRole::Homeostasis => "proof/pete-forebrain",
            PeteWorkloadRole::Navigation => {
                unreachable!("navigation is not in the initial workset")
            }
        }
    }

    fn hosts_in(plan: &BodyPlan) -> std::collections::BTreeSet<&str> {
        plan.plots
            .iter()
            .flat_map(|plot| &plot.plan.fragments)
            .flat_map(|fragment| &fragment.placements)
            .map(|placement| placement.host_id.as_str())
            .collect()
    }
}

#[cfg(test)]
mod learned_lifecycle;
