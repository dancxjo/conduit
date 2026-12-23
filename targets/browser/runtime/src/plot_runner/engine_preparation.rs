//! Admission and finite storage preparation for the browser production kernel.

use super::*;
use crate::installed_browser::MAXIMUM_BROWSER_STORED_VALUE_BYTES;

fn empty_slots<T>(count: usize) -> Vec<Option<T>> {
    core::iter::repeat_with(|| None).take(count).collect()
}

#[path = "engine_preparation/envelope.rs"]
mod envelope;
pub(super) use envelope::validate_envelope;

pub(super) fn prepare_scheduler(
    fragment: &PlanFragment,
    lowered: &LoweredPlanFragment,
) -> Result<TourScheduler, String> {
    prepare_partition_scheduler(&[(fragment, lowered)])
}

pub(in crate::plot_runner) struct ApplicationPreparation<'a> {
    pub plan: &'a conduit_body::BodyPlan,
    pub active_play_id: &'a conduit_core::ActivePlayId,
    pub body_evidence: Option<&'a conduit_body::BodyBiographyEvidence>,
    pub source: &'a str,
    pub foreground_checked_plot_id: &'a str,
    pub wallpaper: Option<&'a crate::installed_browser::ambient_wallpaper::PreparedWallpaper>,
}

/// Compose already-lowered exact partitions without synthesizing a plan.
pub(in crate::plot_runner) fn prepare_partition_scheduler(
    partitions: &[(&PlanFragment, &LoweredPlanFragment)],
) -> Result<TourScheduler, String> {
    prepare_body_scheduler(partitions, None, None)
}

pub(in crate::plot_runner) fn prepare_body_scheduler(
    partitions: &[(&PlanFragment, &LoweredPlanFragment)],
    startup: Option<&conduit_body::BodyStartup>,
    application: Option<ApplicationPreparation<'_>>,
) -> Result<TourScheduler, String> {
    if partitions.is_empty()
        || partitions.len() > conduit_body::MAX_BODY_PLOTS
        || partitions.iter().any(|(fragment, part)| {
            part.identity.plan_id != fragment.plan_id
                || part.identity.fragment_id != fragment.fragment_id
                || part.nodes.len() != fragment.placements.len()
        })
    {
        return Err("browser partitions do not match their original Plans".into());
    }
    for (fragment, lowered) in partitions {
        if !lowered.fusions.is_empty() {
            return Err(
                "physical fusion is unsupported by the installed browser/WASM profile".into(),
            );
        }
        crate::installed_browser::typed_state::validate_partition(fragment, lowered)?;
    }
    let active_nodes = partitions
        .iter()
        .map(|(_, part)| part.nodes.len())
        .sum::<usize>();
    let active_cords = partitions
        .iter()
        .map(|(_, part)| part.cords.len())
        .sum::<usize>();
    if active_nodes > MAXIMUM_BROWSER_GEARS || active_cords > MAXIMUM_BROWSER_CORDS {
        return Err("Body exceeds the installed browser kernel tables".into());
    }
    let mut slot_capacities = Vec::new();
    // Data scratch reservations cover Data profile storage only. Generic
    // structured values are separately charged to the aggregate backing pool.
    let mut data_storage_bytes = 0_u64;
    let mut data_reserved_bytes = 0_u64;
    for (fragment, part) in partitions {
        for cord in &part.cords {
            let bound = cord.spec.maximum_value_bytes.max(1);
            slot_capacities.extend(core::iter::repeat_n(
                bound,
                usize::from(cord.spec.item_capacity),
            ));
            if bound > MAXIMUM_BROWSER_STORED_VALUE_BYTES as u32
                && part.nodes.iter().any(|node| {
                    (matches!(cord.spec.source, conduit_kernel::CordEndpoint::Local { node: source, .. } if source == node.node)
                        || matches!(cord.spec.sink, conduit_kernel::CordEndpoint::Local { node: target, .. } if target == node.node))
                        && fragment.placements.iter().any(|placement| {
                            placement.placement_id == node.placement_id
                                && crate::installed_browser::measurement_limits::queue_bound(placement.kind_id.as_str()).is_some()
                        })
                })
            {
                data_storage_bytes += u64::from(bound) * u64::from(cord.spec.item_capacity);
            }
        }
        for placement in &fragment.placements {
            if crate::installed_browser::measurement_limits::queue_bound(placement.kind_id.as_str())
                .is_some()
            {
                let selected =
                    factory(&placement.implementation_id).ok_or("missing browser Back")?;
                let offer = (selected.offer)();
                let requirement = offer
                    .resource_requirements
                    .iter()
                    .find(|item| {
                        item.class_id.as_str() == conduit_core::RUNTIME_MEMORY_RESOURCE_CLASS
                    })
                    .ok_or("Data Back lacks memory reservation")?;
                let binding = placement
                    .resources
                    .iter()
                    .find(|item| {
                        item.class_id.as_str() == conduit_core::RUNTIME_MEMORY_RESOURCE_CLASS
                            && item.pool_id.as_str() == "browser/runtime-memory"
                    })
                    .ok_or("Data Plan lacks selected memory reservation")?;
                if binding.units != requirement.units {
                    return Err("Data Plan memory reservation differs from installed Back".into());
                }
                data_reserved_bytes += u64::from(binding.units);
            }
            for call in &placement.host_calls {
                if call.maximum_output_bytes > 0 {
                    let bound = if crate::installed_browser::measurement_limits::queue_bound(
                        placement.kind_id.as_str(),
                    )
                    .is_some()
                    {
                        call.maximum_output_bytes
                    } else {
                        call.maximum_output_bytes
                            .min(MAXIMUM_BROWSER_STORED_VALUE_BYTES as u32)
                    };
                    slot_capacities.extend(core::iter::repeat_n(
                        bound,
                        usize::from(call.maximum_in_flight),
                    ));
                    if bound > MAXIMUM_BROWSER_STORED_VALUE_BYTES as u32
                        && crate::installed_browser::measurement_limits::queue_bound(
                            placement.kind_id.as_str(),
                        )
                        .is_some()
                    {
                        data_storage_bytes += u64::from(bound) * u64::from(call.maximum_in_flight);
                    }
                }
            }
        }
        for node in &part.nodes {
            for output in &node.outputs {
                let bound = part
                    .cords
                    .iter()
                    .filter(|cord| {
                        cord.spec.source
                            == conduit_kernel::CordEndpoint::local(node.node, output.port)
                    })
                    .map(|cord| cord.spec.maximum_value_bytes)
                    .max()
                    .unwrap_or(MAXIMUM_BROWSER_STORED_VALUE_BYTES as u32)
                    .max(1);
                // Outputs retain one value while routing, independently of queues.
                slot_capacities.push(bound);
                if bound > MAXIMUM_BROWSER_STORED_VALUE_BYTES as u32
                    && fragment.placements.iter().any(|placement| {
                        placement.placement_id == node.placement_id
                            && crate::installed_browser::measurement_limits::queue_bound(
                                placement.kind_id.as_str(),
                            )
                            .is_some()
                    })
                {
                    data_storage_bytes += u64::from(bound);
                }
            }
        }
    }
    if slot_capacities.is_empty() {
        slot_capacities.push(1);
    }
    let backing_bytes = slot_capacities
        .iter()
        .try_fold(0_u32, |sum, value| sum.checked_add(*value))
        .ok_or("browser storage reservation overflow")?;
    if slot_capacities.len() > usize::from(BROWSER_VALUE_ITEMS)
        || data_storage_bytes > data_reserved_bytes
        || u64::from(backing_bytes) + data_reserved_bytes
            > u64::from(crate::installed_browser::measurement_limits::MEMORY_POOL_BYTES)
    {
        return Err("Plan exceeds the prepared browser storage/memory reservation".into());
    }
    let mut values = HostedValueStore::new_with_slot_capacities(&slot_capacities, backing_bytes)
        .map_err(|error| format!("browser value store: {error:?}"))?;
    if values.reserved_storage_bytes() as u64 + data_reserved_bytes
        > u64::from(crate::installed_browser::measurement_limits::MEMORY_POOL_BYTES)
    {
        return Err("Plan exceeds the browser backing and scratch memory pool".into());
    }
    let prepared_storage = PreparedStorageWitness {
        identities: partitions
            .iter()
            .map(|(fragment, _)| (fragment.plan_id.clone(), fragment.fragment_id.clone()))
            .collect(),
        slot_capacities,
        reserved_storage_bytes: values.reserved_storage_bytes(),
        live_byte_quota: backing_bytes,
        data_memory_reservation: data_reserved_bytes,
        publication_value_budget: application
            .as_ref()
            .map(|context| {
                crate::patchbay_ingress::PatchbayValueStorageBudget::for_prepared_owner(
                    context.plan.plan_id.clone(),
                    context.active_play_id.clone(),
                    values.reserved_storage_bytes(),
                    data_reserved_bytes,
                )
            })
            .transpose()?,
    };
    if !prepared_storage.matches(partitions) {
        return Err("browser storage witness does not bind selected Plans".into());
    }
    let (mut scans, thermostat) = thermostat::prepare(partitions, application.as_ref())?;
    let mut operations = Vec::with_capacity(MAXIMUM_BROWSER_GEARS);
    let mut mappings = empty_slots(active_nodes);
    let mut audio_tones = empty_slots(active_nodes);
    let mut audio_gains = empty_slots(active_nodes);
    let mut snapshots = empty_slots(active_nodes);
    let mut selectors = empty_slots(active_nodes);
    let mut attempts = empty_slots(active_nodes);
    let mut comparisons = empty_slots(active_nodes);
    let mut timing = empty_slots(active_nodes);
    let mut keymaps = empty_slots(active_nodes);
    let mut saved_choices = empty_slots(active_nodes);
    let mut documents = empty_slots(active_nodes);
    let mut text_states = empty_slots(active_nodes);
    let mut deliveries = empty_slots(active_nodes);
    let mut histories = empty_slots(active_nodes);
    let mut replay_sources = empty_slots(active_nodes);
    let mut replay_controls = empty_slots(active_nodes);
    let mut template_stores = empty_slots(active_nodes);
    let mut structured_selectors = empty_slots(active_nodes);
    let mut pure_expressions = empty_slots(active_nodes);
    let mut measurement_windows = empty_slots(active_nodes);
    let mut measurement_hysteresis = empty_slots(active_nodes);
    let mut garden_steps = empty_slots(active_nodes);
    let mut stroke_captures = empty_slots(active_nodes);
    let mut applications = empty_slots(active_nodes);
    for (fragment, node) in partitions
        .iter()
        .flat_map(|(fragment, part)| part.nodes.iter().map(move |node| (*fragment, node)))
    {
        if usize::from(node.node.0) != operations.len() {
            return Err("browser partition nodes are not contiguous".into());
        }
        let placement = fragment
            .placements
            .iter()
            .find(|placement| placement.placement_id == node.placement_id)
            .ok_or_else(|| "lowered browser node has no planned placement".to_string())?;
        let installation = factory(&placement.implementation_id)
            .ok_or_else(|| "planned browser implementation is not installed".to_string())?;
        if matches!(
            placement.kind_id.as_str(),
            conduit_semantic_catalog::QUANTITY_MAP_KIND
                | conduit_semantic_catalog::NORMALIZED_DISTANCE_MAP_KIND
        ) {
            mappings[usize::from(node.node.0)] = Some(
                crate::installed_browser::prepare_quantity_mapping(placement)?,
            );
        }
        audio_tones[usize::from(node.node.0)] =
            crate::installed_browser::audio_tone::PreparedAudioTone::for_placement(placement)?;
        audio_gains[usize::from(node.node.0)] =
            crate::installed_browser::audio_gain::PreparedAudioGain::for_placement(placement)?;
        if placement
            .host_calls
            .iter()
            .any(|operation| resource_effect::matches(operation.contract_id.as_str()))
        {
            snapshots[usize::from(node.node.0)] = Some(Box::new(
                resource_effect::SnapshotState::prepare(placement)?,
            ));
        }
        let wallpaper = crate::installed_browser::ambient_wallpaper::prepare_for_body(
            placement,
            &mut values,
            application.as_ref().and_then(|context| context.wallpaper),
        )?;
        let home = crate::installed_browser::ambient_home::prepare_for_body(
            placement,
            &mut values,
            application.as_ref().and_then(|context| context.wallpaper),
        )?;
        let startup = crate::installed_browser::body_startup::prepare_for_body(
            placement,
            &mut values,
            startup,
        )?;
        operations.push(match wallpaper.or(home).or(startup) {
            Some(operation) => operation,
            None => match scans.remove(&placement.placement_id) {
                Some(back) => BrowserBack::installed_step(back),
                None if placement.kind_id.as_str() == conduit_semantic_catalog::KEYMAP_KIND => {
                    inputs::keymap_back(partitions, node.node, placement, &mut values)?
                }
                None => (installation.prepare)(placement, &mut values)?,
            },
        });
        comparisons[usize::from(node.node.0)] =
            crate::installed_browser::pattern_comparison::prepare_codec(placement)?;
        attempts[usize::from(node.node.0)] =
            crate::installed_browser::button_attempt::prepare_codec(placement)?;
        timing[usize::from(node.node.0)] =
            crate::installed_browser::timing::PreparedTiming::for_placement(placement)?;
        saved_choices[usize::from(node.node.0)] = inputs::saved_choice(placement)?;
        keymaps[usize::from(node.node.0)] =
            crate::installed_browser::keymap::PreparedKeymap::for_placement(placement)?;
        documents[usize::from(node.node.0)] =
            crate::installed_browser::body_document::Document::for_placement(placement)?;
        text_states[usize::from(node.node.0)] =
            crate::installed_browser::text_state::PreparedTextState::for_placement(placement)?
                .map(Box::new);
        deliveries[usize::from(node.node.0)] =
            crate::installed_browser::record_delivery::prepare_codec(placement)?;
        histories[usize::from(node.node.0)] =
            crate::installed_browser::historical::PreparedHistory::for_placement(placement)?;
        replay_sources[usize::from(node.node.0)] =
            crate::installed_browser::replay_source::PreparedReplaySource::for_placement(
                placement,
            )?
            .map(Box::new);
        replay_controls[usize::from(node.node.0)] =
            crate::installed_browser::replay_control::PreparedReplayControl::for_placement(
                placement,
            )?
            .map(Box::new);
        template_stores[usize::from(node.node.0)] =
            crate::installed_browser::template_storage::PreparedTemplateStore::for_placement(
                placement,
            )?
            .map(Box::new);
        structured_selectors[usize::from(node.node.0)] =
            crate::installed_browser::structured_selector::PreparedSelector::for_placement(
                placement,
            )?;
        pure_expressions[usize::from(node.node.0)] =
            crate::installed_browser::pure_expression::PreparedExpression::for_placement(
                placement,
            )?;
        measurement_windows[usize::from(node.node.0)] =
            crate::installed_browser::measurement_window::PreparedWindow::for_placement(placement)?
                .map(Box::new);
        measurement_hysteresis[usize::from(node.node.0)] =
            crate::installed_browser::measurement_hysteresis::PreparedHysteresis::for_placement(
                placement,
            )?
            .map(Box::new);
        garden_steps[usize::from(node.node.0)] =
            crate::installed_browser::garden_step::PreparedGardenStep::for_placement(placement)?
                .map(Box::new);
        stroke_captures[usize::from(node.node.0)] =
            crate::installed_browser::stroke_capture::PreparedStrokeCapture::for_placement(
                placement,
            )?
            .map(Box::new);
        if let Some(context) = application.as_ref() {
            applications[usize::from(node.node.0)] =
                super::super::application_state::PreparedApplication::prepare(
                    placement,
                    context.plan,
                    context.active_play_id,
                    context.body_evidence,
                    context.source,
                    context.foreground_checked_plot_id,
                )?
                .map(Box::new);
        }
        if placement.host_calls.iter().any(|operation| {
            operation.contract_id.as_str() == crate::installed_browser::pointer_selector::HOST_CALL
        }) {
            selectors[usize::from(node.node.0)] =
                Some(crate::installed_browser::pointer_selector::PreparedSelector::new(placement)?);
        }
    }
    // Stem's trusted Fore consumes the binding established by the selected
    // Back factory above; it cannot precede actual Back initialization.
    let stem_fore =
        super::stem::prepare(partitions, application.as_ref().map(|context| context.plan))?;
    while operations.len() < MAXIMUM_BROWSER_GEARS {
        operations.push(BrowserBack::inactive());
    }
    let backs = operations
        .try_into()
        .map_err(|_| "browser Back table exceeded its admitted bound")?;

    let inactive_node = NodeSpec {
        input_cords: [None; BROWSER_PORTS_PER_GEAR],
        maximum_step_fuel: 1,
    };
    let mut nodes = [inactive_node; MAXIMUM_BROWSER_GEARS];
    for (destination, spec) in nodes
        .iter_mut()
        .zip(partitions.iter().flat_map(|(_, part)| &part.node_specs))
    {
        *destination = *spec;
    }
    let inactive_cord = CordSpec::inactive();
    let mut cords = [inactive_cord; MAXIMUM_BROWSER_CORDS];
    for (destination, lowered_cord) in cords
        .iter_mut()
        .zip(partitions.iter().flat_map(|(_, part)| &part.cords))
    {
        *destination = lowered_cord.spec;
    }
    let mut routes = FixedRoutes::<BROWSER_ROUTE_SLOTS, BROWSER_ROUTE_TARGETS>::new(
        BROWSER_PORTS_PER_GEAR as u16,
    );
    for route in partitions.iter().flat_map(|(_, part)| &part.routes) {
        routes
            .install(
                route.source_node,
                route.source_port,
                route.range,
                &route.targets,
            )
            .map_err(debug_error)?;
    }
    routes.seal().map_err(debug_error)?;
    let mut bindings =
        FixedHostCallBindings::<BROWSER_HOST_CALL_BINDINGS>::new(BROWSER_HOST_CALLS_PER_GEAR);
    for operation in partitions.iter().flat_map(|(_, part)| &part.host_calls) {
        bindings
            .install(operation.node, operation.binding)
            .map_err(debug_error)?;
    }
    bindings.seal().map_err(debug_error)?;
    let sign_bytes = u32::from(BROWSER_SIGN_ITEMS)
        .checked_mul(
            u32::try_from(core::mem::size_of::<conduit_kernel::KernelEvent>())
                .map_err(|_| "browser Sign size overflow")?,
        )
        .ok_or("browser Sign budget overflow")?;
    let remote_sign_bytes = conduit_kernel::remote_sign_storage_bytes(BROWSER_SIGN_ITEMS)
        .ok_or("browser remote Sign budget overflow")?;
    let signs = HostedSignLog::new_with_remote_storage(
        BROWSER_SIGN_ITEMS,
        sign_bytes,
        BROWSER_SIGN_ITEMS,
        remote_sign_bytes,
    )
    .map_err(debug_error)?;
    let kernel = BrowserKernel::new_boxed_with_active_counts_and_host_calls(
        active_nodes,
        active_cords,
        nodes,
        cords,
        routes,
        bindings,
        backs,
        values,
        signs,
    )
    .map_err(debug_error)?;
    let mut scheduler = TourScheduler {
        stem_fore,
        failure: None,
        kernel,
        _prepared_storage: prepared_storage,
        mappings,
        audio_tones,
        audio_gains,
        selectors,
        timing,
        keymaps,
        saved_choices,
        documents,
        text_states,
        deliveries,
        histories,
        replay_sources,
        replay_controls,
        template_stores,
        structured_selectors,
        pure_expressions,
        measurement_windows,
        measurement_hysteresis,
        garden_steps,
        stroke_captures,
        applications,
        thermostat,
        patchbay_fore: super::patchbay_fore::prepare(partitions)?,
        attempts,
        comparisons,
        snapshots,
    };
    super::stem::inject(&mut scheduler)?;
    Ok(scheduler)
}
