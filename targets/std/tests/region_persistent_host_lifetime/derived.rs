//! Fixed numeric production Backs between controlled typed endpoints. The
//! scheduler sees only the checked graph, never worker assignments from Source.
use super::*;
use conduit_ai::{
    fixed_numeric_catalog::{fixed_numeric_type, install_fixed_numeric_catalogs},
    fixed_numeric_codec::FixedF32VectorCodec,
    fixed_numeric_operations_back::fixed_tanh_offer,
    operation_owners::fixed_numeric::FixedNumericOperationFactory,
};
use conduit_composite::{
    KernelOperationBudget, KernelOperationFactory, KernelOperationRegistry, PreparedWorkerBack,
};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    HostedValueStore, PortId as Port, ValueRef, ValueStorage,
};
use conduit_plan_lowering::lowering::FIXED_KERNEL_STORAGE_PORTS_PER_NODE as PORTS;
use conduit_plot::{KindSignature, ProfileCatalog, StartupCatalog};
use conduit_std_host::StdHost;
use std::sync::OnceLock;

const SOURCE: &str = r#"plot independent-vectors {
    left: fixture/left
    right: fixture/right
    a: numeric/tanh4
    b: numeric/tanh4
    c: numeric/tanh4
    d: numeric/tanh4
    first: fixture/first
    second: fixture/second
    left.value >> a.value
    a.result >> b.value
    b.result >> first.value
    right.value >> c.value
    c.result >> d.value
    d.result >> second.value
}"#;
const INPUT: [[f32; 4]; 2] = [[0., 0.125, -0.5, 1.], [-2., 0.75, 0.25, -1.]];
type Observed<const OUT: usize = 4> = Arc<OnceLock<[f32; OUT]>>;
struct Endpoint<const IN: usize, const OUT: usize> {
    implementation: ImplementationId,
    input: Option<[f32; IN]>,
    observed: Observed<OUT>,
}
struct Boundary<const OUT: usize> {
    value: Option<ValueRef>,
    codec: FixedF32VectorCodec<OUT>,
    observed: Observed<OUT>,
    pending: Option<[f32; OUT]>,
}
impl<const OUT: usize> StepBack<PORTS> for Boundary<OUT> {
    fn step(&mut self, io: &mut StepIo<PORTS>, input: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if let Some(value) = self.value {
            if !io.output_ready(Port(0)) {
                return StepOutcome::Await;
            }
            io.send(Port(0), value).unwrap();
        } else {
            let Some(bytes) = input.input(Port(0)) else {
                return StepOutcome::Await;
            };
            let mut result = [0.; OUT];
            self.codec.decode(bytes, &mut result).unwrap();
            io.consume(Port(0)).unwrap();
            self.pending = Some(result);
        }
        StepOutcome::Complete
    }
    fn step_committed(&mut self) {
        if let Some(result) = self.pending.take() {
            self.observed.set(result).expect("one terminal per sink");
        }
    }
}
impl<const IN: usize, const OUT: usize> KernelOperationFactory for Endpoint<IN, OUT> {
    fn implementation_id(&self) -> &ImplementationId {
        &self.implementation
    }
    fn budget(&self, _: &PlannedGear) -> Result<KernelOperationBudget, String> {
        Ok(KernelOperationBudget {
            value_items: 1,
            value_bytes: 16384,
            maximum_value_bytes: 16384,
            host_requests: 0,
            sign_items: 32,
        })
    }
    fn prepare(
        &self,
        _: &PlannedGear,
        _: &mut HostedValueStore,
    ) -> Result<Box<dyn StepBack<PORTS> + Send>, String> {
        Err("worker endpoint only".into())
    }
    fn prepare_worker(
        &self,
        gear: &PlannedGear,
        values: &mut HostedValueStore,
    ) -> Result<PreparedWorkerBack, String> {
        assert_eq!(gear.inputs.is_empty(), self.input.is_some());
        let codec = FixedF32VectorCodec::<OUT>::prepare(&fixed_numeric_type(&format!(
            "NumericF32Vector{OUT}"
        ))?)
        .unwrap();
        let value = self.input.as_ref().map(|input| {
            let mut encoder = FixedF32VectorCodec::<IN>::prepare(
                &fixed_numeric_type(&format!("NumericF32Vector{IN}")).unwrap(),
            )
            .unwrap();
            values.store(encoder.encode(input).unwrap()).unwrap()
        });
        let bytes = codec.allocation_capacity();
        PreparedWorkerBack::new(
            Box::new(Boundary {
                value,
                codec,
                observed: self.observed.clone(),
                pending: None,
            }),
            bytes,
        )
    }
}

fn setup(seen: &[Observed; 2]) -> (StdHost, conduit_plot::CheckedPlot, KernelOperationRegistry) {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    install_fixed_numeric_catalogs(&mut startup, &mut profile).unwrap();
    setup_with(
        SOURCE,
        startup,
        profile,
        fixed_tanh_offer::<4>().unwrap(),
        &INPUT,
        seen,
    )
}
fn setup_with<const IN: usize, const OUT: usize>(
    source_text: &str,
    mut startup: StartupCatalog,
    mut profile: ProfileCatalog,
    offer: CapabilityOffer,
    inputs: &[[f32; IN]; 2],
    seen: &[Observed<OUT>; 2],
) -> (StdHost, conduit_plot::CheckedPlot, KernelOperationRegistry) {
    let registry = endpoints(inputs, seen);
    let mut capabilities = vec![offer];
    for (name, _, source) in ENDPOINTS {
        let width = if source { IN } else { OUT };
        let ty = fixed_numeric_type(&format!("NumericF32Vector{width}")).unwrap();
        let port = PortDescriptor {
            port_id: port_id("value"),
            value_kind: ty.profile().unwrap().value_kind().clone(),
            direction: if source {
                PortDirection::Output
            } else {
                PortDirection::Input
            },
            temporal: PortTemporal::Value,
            abnormal_kind: None,
        };
        let mut laws = conduit_plot::pure_expression_semantic_laws();
        laws.push(KindSemanticLaw::ValueContracts(vec![FrontValueContract {
            location: if source {
                FrontValueLocation::Output(port.port_id.clone())
            } else {
                FrontValueLocation::Input(port.port_id.clone())
            },
            contract: CheckedValueContract::new(
                port.value_kind.clone(),
                conduit_plot::maximum_prepared_canonical_value_bytes(&ty).unwrap(),
                vec![],
            )
            .unwrap(),
        }]));
        let kind = Kind {
            kind_id: kind_id(name),
            kind_contract_revision: name.into(),
            inputs: if source { vec![] } else { vec![port.clone()] },
            outputs: if source { vec![port] } else { vec![] },
            semantic_laws: laws,
            limits: CapabilityLimits {
                max_active_instances: 1,
                max_queue_items: 1,
                max_queue_bytes: 16384,
            },
            startup_parameters: vec![],
            configuration: vec![],
            shorthand: None,
        };
        startup
            .insert(KindSignature {
                kind: name.into(),
                startup_parameters: vec![],
            })
            .unwrap();
        profile.insert_kind(kind.clone()).unwrap();
        capabilities.push(
            BackOfferBuilder::new(
                kind,
                Back {
                    capability_id: name.into(),
                    execution_profile_id: "fixture/typed".into(),
                    implementation_id: name.into(),
                    artifact_id: name.into(),
                    host_calls: vec![],
                    resource_requirements: vec![],
                    authority_requirements: vec![],
                },
            )
            .build(),
        );
    }
    let plot = conduit_plot::parse_with_startup(source_text, &startup, &profile).unwrap();
    let read = |path| std::fs::read_to_string(path).unwrap().trim().to_string();
    let host = StdHost::from_advertisement(HostAdvertisement {
        declared_name: None,
        protocol_version: PROTOCOL_VERSION,
        host_id: read("/proc/sys/kernel/hostname").into(),
        boot_id: read("/proc/sys/kernel/random/boot_id").into(),
        offer_generation: OfferGeneration(1),
        profile: "test/region-numeric".into(),
        bases: vec![],
        resources: vec![],
        planner_capabilities: vec![],
        capabilities,
    })
    .unwrap();
    (host, plot, registry)
}

#[test]
fn same_checked_numeric_source_uses_only_admitted_lanes_and_exact_typed_cuts() {
    let mut reference = None;
    for lanes in [1, 2, 4] {
        let seen: [Observed; 2] = Default::default();
        let (mut host, plot, mut registry) = setup(&seen);
        let config = RegionServiceConfig::new(lanes);
        let mut service = InitializedRegionService::initialize(&mut host, config).unwrap();
        let hosts = std::slice::from_ref(service.advertisement().unwrap());
        let placements = conduit_planner::default_placements(&plot, hosts).unwrap();
        let draft = conduit_planner::plan_with_connection_limits(
            &plot,
            hosts,
            &placements,
            &["conduit.base/local@1".into()],
            1,
            16384,
        )
        .unwrap();
        // A freshly sealed digest cannot substitute for receiver-first dependencies.
        for reverse in [false, true] {
            let mut bad = draft.clone();
            if reverse {
                bad.fragments[0].startup_order.reverse();
            } else {
                bad.fragments[0].startup_dependencies.clear();
            }
            let bad = conduit_core::seal_plan_with_activation_entries(
                conduit_core::PlotIdentity {
                    source_document_id: bad.source_document_id,
                    checked_plot_id: bad.checked_plot_id,
                    expanded_plot_id: bad.expanded_plot_id,
                },
                bad.completion_policy,
                bad.realization_backs,
                bad.activations,
                bad.fragments,
            );
            assert!(verify_plan(&bad));
            assert!(service
                .prepare_pure_regions(bad, 4096, &registry)
                .unwrap_err()
                .contains("InvalidPartition"));
            assert!(service.prepared_plan().is_none());
        }
        for owner in FixedNumericOperationFactory::for_plan(&draft, &Default::default()).unwrap() {
            registry.install(owner).unwrap();
        }
        let scratch = 4096;
        let before = service.current_resource_observations().unwrap();
        let too_large = config.worker_memory_bytes - config.stack_bytes + 1;
        assert!(service
            .prepare_pure_regions(draft.clone(), too_large, &registry)
            .unwrap_err()
            .contains("storage profile"));
        // Stack plus scratch alone fits, but leaves no kernel or Back space.
        let short = service
            .prepare_pure_regions(draft.clone(), too_large - 1, &registry)
            .unwrap_err();
        assert!(short.contains("fixed kernel, stack and scratch"), "{short}");
        assert!(service.active_play().is_none());
        assert!(service.prepared_plan().is_none());
        for (old, fresh) in before
            .iter()
            .zip(service.current_resource_observations().unwrap())
        {
            assert_eq!(old.unreserved_units, fresh.unreserved_units);
        }
        service
            .prepare_pure_regions(draft.clone(), scratch, &registry)
            .unwrap();
        let selected = service.prepared_plan().unwrap().clone();
        assert!(verify_plan(&selected));
        assert_ne!(selected.plan_id, draft.plan_id);
        let fragment = &selected.fragments[0];
        assert_eq!(fragment.placements, draft.fragments[0].placements);
        assert_eq!(fragment.connections, draft.fragments[0].connections);
        assert_eq!(
            fragment.startup_dependencies,
            draft.fragments[0].startup_dependencies
        );
        assert_eq!(fragment.execution_regions.len(), lanes as usize);
        let lane = |id| {
            fragment
                .execution_regions
                .iter()
                .position(|r| r.admitted_placements.contains(id))
                .unwrap()
        };
        let cuts = fragment
            .connections
            .iter()
            .filter(|c| lane(&c.source_placement_id) != lane(&c.sink_placement_id))
            .count();
        assert_eq!(cuts, if lanes == 4 { 2 } else { 0 });
        for dep in &fragment.startup_dependencies {
            assert!(lane(&dep.prerequisite_placement_id) <= lane(&dep.dependent_placement_id));
        }
        assert_eq!(service.prepared_transfer_bytes().unwrap() > 0, cuts != 0);
        assert!(service
            .current_resource_observations()
            .unwrap()
            .iter()
            .all(|o| o.unreserved_units == 0));
        assert!(seen.iter().all(|s| s.get().is_none()));
        let mut execution = service.into_execution().unwrap();
        let play = execution.active_play().clone();
        for _ in 0..16 {
            advance(&mut execution);
            if execution.round_state().is_some_and(|r| r.is_drained()) {
                break;
            }
        }
        assert!(execution.round_state().unwrap().is_drained());
        let receipt = execution.shutdown();
        retired(&receipt, &selected, &play);
        check_delivery(&receipt, cuts);
        let mut total = 0;
        for worker in &receipt.workers {
            let memory = worker.memory.as_ref().unwrap();
            assert_eq!(memory.scratch_bytes, scratch as usize);
            assert!(memory.total_admitted_bytes <= config.worker_memory_bytes as usize);
            total += memory.total_admitted_bytes;
        }
        let results = seen.map(|slot| *slot.get().unwrap());
        for (actual, input) in results.iter().flatten().zip(INPUT.into_iter().flatten()) {
            assert!((actual - input.tanh().tanh()).abs() < 1e-6);
        }
        let identity = (
            selected.source_document_id.clone(),
            selected.checked_plot_id.clone(),
            selected.expanded_plot_id.clone(),
            results.map(|v| v.map(f32::to_bits)),
        );
        assert_eq!(&identity, reference.get_or_insert(identity.clone()));
        println!(
            "workers={lanes} cuts={cuts} managed_worker_bytes={total} source={} plan={} play={}",
            selected.source_document_id.as_str(),
            selected.plan_id.as_str(),
            play.active_play_id.as_str()
        );
    }
}

// Relate local Sign sequence and dense worker Cord to the original Plan.
// An offered value alone does not establish sink admission or source release.
fn check_delivery(receipt: &RegionServiceRetirement, cuts: usize) {
    use conduit_kernel::{KernelEventKind as Event, RemoteCordDirection};
    let mut admitted = Vec::new();
    let mut delivered = Vec::new();
    let mut completed = Vec::new();
    for worker in &receipt.workers {
        for event in &worker.local_signs {
            if event.kind == Event::BackCompleted {
                completed.push(worker.original_nodes[usize::from(event.node.0)].0);
            }
            if !matches!(
                event.kind,
                Event::RemoteValueDelivered | Event::RemoteInputAdmitted
            ) {
                continue;
            }
            let (_, identity) = worker
                .remote_signs
                .iter()
                .find(|(sequence, _)| *sequence == event.sequence)
                .unwrap();
            let original = worker.original_cords[usize::from(identity.cord.0)];
            assert_eq!(identity.endpoint.0, original.0);
            let delivery = (original.0, identity.sequence);
            if event.kind == Event::RemoteValueDelivered {
                assert_eq!(identity.direction, RemoteCordDirection::Egress);
                delivered.push(delivery);
            } else {
                assert_eq!(identity.direction, RemoteCordDirection::Ingress);
                admitted.push(delivery);
            }
        }
    }
    completed.sort_unstable();
    let nodes = receipt.plan.as_ref().unwrap().fragments[0].placements.len();
    assert_eq!(completed.len(), nodes);
    for (expected, node) in completed.into_iter().enumerate() {
        assert_eq!(usize::from(node), expected);
    }
    delivered.sort_unstable();
    admitted.sort_unstable();
    assert_eq!(delivered, admitted);
    assert_eq!(delivered.len(), cuts);
    assert!(delivered.windows(2).all(|p| p[0].0 != p[1].0));
}

#[path = "spectral_overlap.rs"]
mod spectral_overlap;

const ENDPOINTS: [(&str, usize, bool); 4] = [
    ("fixture/left", 0, true),
    ("fixture/right", 1, true),
    ("fixture/first", 0, false),
    ("fixture/second", 1, false),
];
fn endpoints<const IN: usize, const OUT: usize>(
    inputs: &[[f32; IN]; 2],
    seen: &[Observed<OUT>; 2],
) -> KernelOperationRegistry {
    let mut registry = KernelOperationRegistry::new();
    for (name, index, source) in ENDPOINTS {
        registry
            .install(Endpoint {
                implementation: name.into(),
                input: source.then_some(inputs[index]),
                observed: seen[index].clone(),
            })
            .unwrap();
    }
    registry
}
