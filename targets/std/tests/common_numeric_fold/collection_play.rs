//! Fixture boundary for running one complete checked collection Plan.
use conduit_composite::{
    KernelCompositeBoundary, KernelCompositeDefinition, KernelCompositeFrontBinding,
    KernelCompositeHost, KernelCompositeSignStorage, KernelCompositeStatus,
    KernelCompositeTerminal, KernelEachBack, KernelFoldBack, KernelOperationBudget,
    KernelOperationFactory, KernelOperationRegistry,
};
use conduit_core::*;
use conduit_kernel::{
    scheduler::{RemoteIngressOutcome, StepBack},
    HostedValueStore,
};
use conduit_plan_lowering::lowering::FIXED_KERNEL_STORAGE_PORTS_PER_NODE;
use conduit_plot::CompositeFrontTerminal;
use conduit_std_host::flow_activation::{
    install_local_collection_operations, install_planned_activation, standard_child_registry,
    PreparedValuePairFactory, StdActivationHost,
};
use std::sync::Mutex;

struct PreparedCoordinator<T> {
    placement: PlannedGear,
    budget: KernelOperationBudget,
    back: Mutex<Option<T>>,
}

impl<T: StepBack<FIXED_KERNEL_STORAGE_PORTS_PER_NODE> + Send + 'static> KernelOperationFactory
    for PreparedCoordinator<T>
{
    fn implementation_id(&self) -> &ImplementationId {
        &self.placement.implementation_id
    }

    fn budget(&self, placement: &PlannedGear) -> Result<KernelOperationBudget, String> {
        if placement != &self.placement {
            return Err("fixture coordinator requires its exact prepared placement".into());
        }
        Ok(self.budget)
    }

    fn prepare(
        &self,
        placement: &PlannedGear,
        _: &mut HostedValueStore,
    ) -> Result<Box<dyn StepBack<FIXED_KERNEL_STORAGE_PORTS_PER_NODE> + Send>, String> {
        self.budget(placement)?;
        let back = self
            .back
            .lock()
            .unwrap()
            .take()
            .ok_or("coordinator already handed off")?;
        Ok(Box::new(back))
    }
}

fn install<T: StepBack<FIXED_KERNEL_STORAGE_PORTS_PER_NODE> + Send + 'static>(
    registry: &mut KernelOperationRegistry,
    placement: &PlannedGear,
    input: u32,
    output: u32,
    back: T,
) {
    registry
        .install(PreparedCoordinator {
            placement: placement.clone(),
            budget: KernelOperationBudget {
                value_items: 2,
                value_bytes: input + output,
                maximum_value_bytes: input.max(output),
                host_requests: 0,
                sign_items: 16,
            },
            back: Mutex::new(Some(back)),
        })
        .unwrap();
}

pub(super) fn prepare(
    plan: Plan,
    front: &CheckedFront,
    pair: PreparedValuePairFactory,
) -> KernelCompositeHost {
    let fragment = &plan.fragments[0];
    let mut registry = standard_child_registry().unwrap();
    registry.install(pair).unwrap();
    install_local_collection_operations(&mut registry).unwrap();
    let mut receipt_host = StdActivationHost::new(
        PreparationHostIdentity {
            host_id: fragment.host_id.clone(),
            boot_id: fragment.boot_id.clone(),
            offer_generation: fragment.offer_generation,
        },
        registry.clone(),
    );
    let mut receipts = prepare_plan_on_hosts(&plan, &mut [&mut receipt_host]).unwrap();
    assert!(verify_prepared_plan(&receipts, &plan));
    let parent = bind_active_play(&fragment.plan_id, &fragment.host_id, &fragment.boot_id, 0);
    for activation in &plan.activations {
        let activation_id = match activation {
            PlannedActivationEntry::Fold(fold) => &fold.activation_id,
            PlannedActivationEntry::Unary(each) => &each.activation_id,
            _ => panic!("normalization uses Fold and Each"),
        };
        assert!(verify_prepared_activation(&receipts, &plan, activation_id));
        match activation {
            PlannedActivationEntry::Fold(fold) => {
                let placement = fragment
                    .placements
                    .iter()
                    .find(|gear| gear.placement_id == fold.owner_placement_id)
                    .unwrap();
                let prepared = install_planned_activation(
                    &plan,
                    &mut receipts,
                    &fold.activation_id,
                    &mut receipt_host,
                )
                .unwrap()
                .into_fold()
                .unwrap();
                let mut back = KernelFoldBack::prepare(
                    prepared,
                    fold,
                    u32::from(fold.limits.maximum_items) * 128,
                )
                .unwrap();
                back.bind_parent_play(&parent.active_play_id).unwrap();
                install(
                    &mut registry,
                    placement,
                    fold.retained_item_bytes,
                    fold.retained_accumulator_bytes,
                    back,
                );
            }
            PlannedActivationEntry::Unary(each) => {
                let placement = fragment
                    .placements
                    .iter()
                    .find(|gear| gear.placement_id == each.owner_placement_id)
                    .unwrap();
                let prepared = install_planned_activation(
                    &plan,
                    &mut receipts,
                    &each.activation_id,
                    &mut receipt_host,
                )
                .unwrap()
                .into_unary()
                .unwrap();
                let mut back = KernelEachBack::prepare(
                    prepared,
                    each,
                    each.limits.maximum_items,
                    u32::from(each.limits.maximum_items) * 128,
                )
                .unwrap();
                back.bind_parent_play(&parent.active_play_id).unwrap();
                let fore = &each.selected_plan.fragments[0].fore_ports;
                let capacity = |direction| {
                    fore.iter()
                        .find(|port| port.direction == direction)
                        .unwrap()
                        .byte_capacity
                };
                install(
                    &mut registry,
                    placement,
                    capacity(PortDirection::Input),
                    capacity(PortDirection::Output),
                    back,
                );
            }
            _ => unreachable!(),
        }
        assert!(!verify_prepared_activation(&receipts, &plan, activation_id));
    }
    assert!(!verify_prepared_plan(&receipts, &plan));
    let bind = |port: &PortDescriptor| {
        let selected = fragment
            .fore_ports
            .iter()
            .find(|selected| {
                selected.front_port_id == port.port_id && selected.direction == port.direction
            })
            .unwrap();
        KernelCompositeFrontBinding {
            external_port: port.clone(),
            internal_child: fragment.host_id.clone(),
            internal_placement_id: selected.placement_id.clone(),
            internal_port_id: selected.gear_port_id.clone(),
            terminal: CompositeFrontTerminal::Independent,
        }
    };
    let boundary = KernelCompositeBoundary {
        input_fronts: front.inputs().iter().map(bind).collect(),
        output_fronts: front.outputs().iter().map(bind).collect(),
    };
    let profile = "fixture/collection-parent@1";
    let offer = BackOfferBuilder::new(
        Kind {
            kind_id: "fixture/collection-parent".into(),
            kind_contract_revision: profile.into(),
            startup_parameters: vec![],
            shorthand: None,
            inputs: front.inputs().to_vec(),
            outputs: front.outputs().to_vec(),
            configuration: vec![],
            semantic_laws: vec![KindSemanticLaw::ValueContracts(
                front.value_contracts().to_vec(),
            )],
            limits: CapabilityLimits {
                max_active_instances: 1,
                max_queue_items: 1,
                max_queue_bytes: 1024,
            },
        },
        Back {
            capability_id: profile.into(),
            execution_profile_id: profile.into(),
            implementation_id: profile.into(),
            artifact_id: profile.into(),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build();
    let definition = KernelCompositeDefinition {
        host_id: fragment.host_id.clone(),
        boot_id: fragment.boot_id.clone(),
        offer_generation: fragment.offer_generation,
        profile: profile.into(),
        boundary,
        external_capability: offer,
        internal_plan: plan,
        failure_translation: FailureReason::CompositeCapabilityFailed,
    };
    KernelCompositeHost::prepare_with_sign_storage(
        definition,
        &registry,
        KernelCompositeSignStorage {
            additional_local_items: 8192,
            additional_remote_items: 1024,
        },
    )
    .unwrap()
}

/// Admit each collection once and drain the exact parent output in sequence.
/// Return the number of parent scheduler calls through normal completion.
pub fn run(
    plan: Plan,
    front: &CheckedFront,
    pair: PreparedValuePairFactory,
    vectors: Vec<Vec<u8>>,
    mut observe: impl FnMut(u64, &[u8]),
) -> usize {
    let mut kernel = prepare(plan, front, pair);
    let [output] = front.outputs() else {
        panic!("one collection algorithm result");
    };
    let mut captured = ValuePayload {
        value_kind: output.value_kind.clone(),
        encoded: Vec::with_capacity(256),
    };
    kernel.start().unwrap();
    admit_collections(&mut kernel, front, vectors);
    for steps in 1..=32768 {
        let status = kernel.step().unwrap();
        assert!(kernel.next_host_request().is_none());
        if let Some(sequence) = kernel.output_into(&output.port_id, &mut captured).unwrap() {
            observe(sequence, &captured.encoded);
            assert_eq!(
                kernel.output_into(&output.port_id, &mut captured).unwrap(),
                Some(sequence)
            );
            kernel.complete_output(&output.port_id, sequence).unwrap();
        }
        if status == KernelCompositeStatus::Complete {
            if output.temporal == (PortTemporal::Flow { closes: true }) {
                assert_eq!(
                    kernel
                        .output_terminal_into(&output.port_id, &mut captured)
                        .unwrap(),
                    Some(KernelCompositeTerminal::Normal)
                );
            }
            return steps;
        }
    }
    panic!("composed collection algorithm exhausted its finite test step envelope");
}

pub(super) fn admit_collections(
    kernel: &mut KernelCompositeHost,
    front: &CheckedFront,
    vectors: Vec<Vec<u8>>,
) {
    assert_eq!(vectors.len(), front.inputs().len());
    for (input, encoded) in front.inputs().iter().zip(vectors) {
        let value = ValuePayload {
            value_kind: input.value_kind.clone(),
            encoded,
        };
        assert_eq!(
            kernel.admit_input(&input.port_id, 0, &value).unwrap(),
            RemoteIngressOutcome::Accepted { sequence: 0 }
        );
        kernel.close_input(&input.port_id).unwrap();
    }
}
