//! Borrowed closed cooperative Tick/startup footprint before materialization.
mod fore;
mod materialization;
pub(super) mod residence;
mod startup;
use super::*;
use crate::{
    body_execution::BodyRunRequest,
    kernel_preparation::{ImageMemoryLease, KernelResourceLedger},
};
use conduit_core::{HostAdvertisement, PortDirection};
use conduit_kernel::{HostedSignLog, ValueRef};
use conduit_plan_lowering::fragment_set::{
    lower_local_fragment_set_layout_from_plans, FragmentSetLayout,
};
use core::mem::size_of;

pub(crate) struct TickPreparationLayout {
    pub(crate) peak_bytes: usize,
    pub(crate) lowering_bytes: usize,
    pub(crate) value_bytes: usize,
    pub(crate) clock_identity_bytes: usize,
}
fn add(total: &mut usize, bytes: usize) -> Result<(), String> {
    *total = total
        .checked_add(bytes)
        .ok_or("selected Tick preparation backing overflow")?;
    Ok(())
}
fn array<T>(count: usize) -> Result<usize, String> {
    count
        .checked_mul(size_of::<T>())
        .ok_or_else(|| "selected Tick vector backing overflow".into())
}
pub(crate) fn bounds() -> FragmentSetBounds {
    FragmentSetBounds {
        fragments: conduit_body::MAX_BODY_PLOTS as u16,
        nodes: MAX_NODES as u16,
        cords: MAX_CORDS as u16,
        queue_slots: MAX_QUEUE_SLOTS as u16,
        value_bytes: 16 * 1024 * 1024,
        sign_items: 4096,
        sign_bytes: 4 * 1024 * 1024,
    }
}
impl TickPreparationLayout {
    pub(crate) fn prepare_delegated<T: TimerAdapter>(
        request: &BodyRunRequest<'_>,
        scope: conduit_body::PreparedBodyFragment<'_>,
        host: &HostAdvertisement,
        ledger: &KernelResourceLedger,
        timer: &T,
        selected_playback: Option<&crate::hosted_audio::HostedPlaybackSelection>,
    ) -> Result<Self, String> {
        let plots = scope.single_fragment_residents();
        if plots.clone().count() != request.plan.plots.len() {
            return Err("delegated kernel requires one local fragment per resident Plot".into());
        }
        let mut layout = Self::prepare_resident_scope(
            request,
            scope,
            host,
            ledger,
            timer,
            selected_playback,
            [None, None],
            None,
        )?;
        let extra = crate::body_execution::delegated_preparation_backing_bytes(
            request.plan,
            scope.play(),
            host,
        )?;
        add(&mut layout.peak_bytes, extra)?;
        Ok(layout)
    }
    /// Budget the original resident partitions while retaining the sealed
    /// Body context for Source, Face, and lifecycle backing.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_resident_scope<T: TimerAdapter>(
        request: &BodyRunRequest<'_>,
        scope: conduit_body::PreparedBodyFragment<'_>,
        host: &HostAdvertisement,
        ledger: &KernelResourceLedger,
        timer: &T,
        selected_playback: Option<&crate::hosted_audio::HostedPlaybackSelection>,
        native: [Option<&crate::selected_native_source::InitializedNativeSource>; 2],
        interaction: Option<&BodyLiveForeQueue>,
    ) -> Result<Self, String> {
        let anchor = scope.fragment();
        if !core::ptr::eq(scope.plan(), request.plan)
            || anchor.host_id != host.host_id
            || anchor.boot_id != host.boot_id
            || anchor.offer_generation != host.offer_generation
        {
            return Err("resident layout requires the original current Body scope".into());
        }
        Self::prepare_local_plots(
            request,
            scope.single_fragment_residents(),
            host,
            ledger,
            timer,
            false,
            selected_playback,
            native,
            interaction,
            None,
            &[],
        )
    }

    #[cfg(test)]
    pub(crate) fn prepare<T: TimerAdapter>(
        request: &BodyRunRequest<'_>,
        host: &HostAdvertisement,
        ledger: &KernelResourceLedger,
        timer: &T,
        has_output: bool,
    ) -> Result<Self, String> {
        Self::prepare_with_playback(request, host, ledger, timer, has_output, None, None, None)
    }
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_with_playback<T: TimerAdapter>(
        request: &BodyRunRequest<'_>,
        host: &HostAdvertisement,
        ledger: &KernelResourceLedger,
        timer: &T,
        has_output: bool,
        playback: Option<&crate::hosted_audio::HostedPlaybackSelection>,
        native: Option<&crate::selected_native_source::InitializedNativeSource>,
        interaction: Option<&BodyLiveForeQueue>,
    ) -> Result<Self, String> {
        Self::prepare_with_residence(
            request,
            host,
            ledger,
            timer,
            has_output,
            playback,
            [native, None],
            interaction,
            None,
            &[],
        )
    }
    /// Only dimensions and borrowed identities are read here. No Plan validation
    /// clone, lowering, timer observation, Fore payload or value slot is built.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_with_residence<T: TimerAdapter>(
        request: &BodyRunRequest<'_>,
        host: &HostAdvertisement,
        ledger: &KernelResourceLedger,
        timer: &T,
        has_output: bool,
        selected_playback: Option<&crate::hosted_audio::HostedPlaybackSelection>,
        native: [Option<&crate::selected_native_source::InitializedNativeSource>; 2],
        interaction: Option<&BodyLiveForeQueue>,
        residence: Option<crate::body_execution::BodyExecutionResidence<'_>>,
        inputs: &[ExternalForeInput],
    ) -> Result<Self, String> {
        Self::prepare_local_plots(
            request,
            request.plan.plots.iter(),
            host,
            ledger,
            timer,
            has_output,
            selected_playback,
            native,
            interaction,
            residence,
            inputs,
        )
    }

    // The Body context supplies authority and identity. The selected resident
    // partitions supply the kernel storage and Fore inventory.
    #[allow(clippy::too_many_arguments)]
    fn prepare_local_plots<'a, T: TimerAdapter>(
        request: &BodyRunRequest<'_>,
        plots: impl Iterator<Item = &'a conduit_body::BodyPlotPlan> + Clone,
        host: &HostAdvertisement,
        ledger: &KernelResourceLedger,
        timer: &T,
        has_output: bool,
        selected_playback: Option<&crate::hosted_audio::HostedPlaybackSelection>,
        native: [Option<&crate::selected_native_source::InitializedNativeSource>; 2],
        interaction: Option<&BodyLiveForeQueue>,
        residence: Option<crate::body_execution::BodyExecutionResidence<'_>>,
        inputs: &[ExternalForeInput],
    ) -> Result<Self, String> {
        let n = plots.clone().count();
        if request.keyboard.is_some()
            || request.plan.body_time_requirement.is_some()
            || !request.plan.mask_topologies.is_empty()
            || n == 0
            || n > conduit_body::MAX_BODY_PLOTS
        {
            return Err("selected IMAGE funded profile supports finite Tick/startup only".into());
        }
        ledger.preflight_image_shape(plots.clone().flat_map(|part| &part.plan.fragments))?;
        if let Some(queue) = interaction {
            fore::validate_interaction(plots.clone(), request.control, queue)?;
        }
        let first = &plots
            .clone()
            .next()
            .ok_or("resident layout has no Plot")?
            .plan;
        let mut plans = [first; conduit_body::MAX_BODY_PLOTS];
        let mut reservations = [(first, false); conduit_body::MAX_BODY_PLOTS];
        let mut items = 0u16;
        let mut value_quota = 0u32;
        let mut maximum = 1u32;
        let mut signs = 32u16;
        let mut requests = 0usize;
        let mut tick_vectors = 0usize;
        let mut maximum_deliveries = 0u16;
        let mut fore_count = 0usize;
        for (index, part) in plots.clone().enumerate() {
            plans[index] = &part.plan;
            reservations[index] = (&part.plan, false);
            if part.plan.fragments.len() != 1 {
                return Err("funded Tick requires one local fragment per Plot".into());
            }
            for gear in &part.plan.fragments[0].placements {
                if !matches!(
                    gear.implementation_id.as_str(),
                    conduit_std_offers::TICK_IMPLEMENTATION
                        | conduit_std_offers::TIME_EVERY_IMPLEMENTATION
                        | conduit_std_offers::BODY_WAKE_IMPLEMENTATION
                        | conduit_std_offers::STARTUP_CHIME_IMPLEMENTATION
                        | conduit_std_offers::SILENT_STARTUP_CHIME_IMPLEMENTATION
                        | conduit_std_offers::AMBIENT_CLOCK_FACE_IMPLEMENTATION
                        | conduit_std_offers::AMBIENT_WALLPAPER_FACE_IMPLEMENTATION
                        | conduit_std_offers::AMBIENT_HOME_FACE_IMPLEMENTATION
                        | conduit_std_offers::QUANTITY_OBSERVATION_FACE_IMPLEMENTATION
                        | conduit_std_offers::REPORTED_GENERATION_FACE_IMPLEMENTATION
                        | conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_IMPLEMENTATION
                        | conduit_std_offers::AMBIENT_HOME_SOURCE_IMPLEMENTATION
                        | conduit_std_offers::AMBIENT_CLOCK_SOURCE_IMPLEMENTATION
                        | conduit_std_offers::AMBIENT_WALLPAPER_SOURCE_IMPLEMENTATION
                        | conduit_std_offers::ENVIRONMENT_RECORDING_HISTORY_IMPLEMENTATION
                        | conduit_std_offers::ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION
                        | conduit_std_offers::SOURCE_CHECK_IMPLEMENTATION
                ) && !(residence.is_some() && residence::supports_back(gear))
                    && !(gear.implementation_id.as_str()
                        == super::super::patchbay_interaction_factory::IMPLEMENTATION
                        && interaction.is_some_and(|queue| {
                            queue.matches_plan(&part.plan, request.control)
                                && queue.port().placement_id == gear.placement_id
                        }))
                {
                    return Err(
                        "selected IMAGE receipt has no owned accounting for this Back".into(),
                    );
                }
                let source = if matches!(
                    gear.implementation_id.as_str(),
                    conduit_std_offers::AMBIENT_HOME_SOURCE_IMPLEMENTATION
                        | conduit_std_offers::AMBIENT_CLOCK_SOURCE_IMPLEMENTATION
                        | conduit_std_offers::AMBIENT_WALLPAPER_SOURCE_IMPLEMENTATION
                        | conduit_std_offers::ENVIRONMENT_RECORDING_HISTORY_IMPLEMENTATION
                        | conduit_std_offers::ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION
                        | conduit_std_offers::SOURCE_CHECK_IMPLEMENTATION
                ) {
                    Some(
                        native
                            .into_iter()
                            .flatten()
                            .find(|source| source.matches(gear))
                            .ok_or("IMAGE requires the exact initialized native Source")?,
                    )
                } else {
                    None
                };
                let budget = match source {
                    Some(source) => source.budget(&part.plan.fragments[0], gear)?,
                    None if residence.is_some() && residence::supports_back(gear) => {
                        residence::budget(gear)?
                    }
                    None => super::super::preparation::back_budget(gear)?,
                };
                items = items
                    .checked_add(budget.value_items)
                    .ok_or("Tick value item budget overflow")?;
                value_quota = value_quota
                    .checked_add(budget.value_bytes)
                    .filter(|n| *n <= 16 * 1024 * 1024)
                    .ok_or("Tick value byte budget overflow")?;
                maximum = maximum.max(budget.maximum_value_bytes);
                signs = signs
                    .checked_add(budget.sign_items)
                    .ok_or("Tick Sign budget overflow")?;
                requests = requests
                    .checked_add(budget.host_requests)
                    .ok_or("Tick request budget overflow")?;
                let backing = if let Some(source) = source {
                    source
                        .body_preparation_backing_bound(request.plan, gear)?
                        .checked_add(size_of::<Option<native_source::NativeSourceRoute<'_>>>())
                        .ok_or("Body native source backing overflow")?
                } else if conduit_std_offers::AmbientFaceProjection::for_implementation(
                    gear.implementation_id.as_str(),
                )
                .is_some()
                    || gear.implementation_id.as_str()
                        == conduit_std_offers::QUANTITY_OBSERVATION_FACE_IMPLEMENTATION
                    || gear.implementation_id.as_str()
                        == conduit_std_offers::REPORTED_GENERATION_FACE_IMPLEMENTATION
                    || gear.implementation_id.as_str()
                        == conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_IMPLEMENTATION
                {
                    super::super::face_contribution_route::InstalledFaceRoute::preparation_backing_bound(
                        request.plan,
                        part,
                        &part.plan.fragments[0],
                        gear,
                    )?
                } else if let Some(selected) = residence.filter(|_| residence::supports_back(gear))
                {
                    residence::backing_bytes(request, gear, selected)?
                } else {
                    startup::backing_bytes(gear, &budget, selected_playback)?
                };
                add(&mut tick_vectors, backing)?;
            }
            for port in &part.plan.fragments[0].fore_ports {
                if let Some(queue) = interaction.filter(|queue| queue.port() == port) {
                    items = items
                        .checked_add(port.item_capacity)
                        .ok_or("Tick Fore value items overflow")?;
                    value_quota = value_quota
                        .checked_add(port.byte_capacity)
                        .ok_or("Tick Fore value bytes overflow")?;
                    maximum = maximum.max(port.byte_capacity);
                    signs = signs
                        .checked_add(
                            queue
                                .maximum_items()
                                .checked_add(1)
                                .ok_or("Tick Fore Sign overflow")?,
                        )
                        .ok_or("Tick Fore Sign overflow")?;
                    continue;
                }
                if residence.is_some()
                    && port.direction == PortDirection::Input
                    && port.selected_line.is_none()
                {
                    items = items
                        .checked_add(port.item_capacity)
                        .ok_or("residence Fore value items overflow")?;
                    value_quota = value_quota
                        .checked_add(port.byte_capacity)
                        .ok_or("residence Fore value bytes overflow")?;
                    maximum = maximum.max(port.byte_capacity);
                    signs = signs
                        .checked_add(
                            port.item_capacity
                                .checked_add(1)
                                .ok_or("residence Fore Signs overflow")?,
                        )
                        .ok_or("residence Fore Signs overflow")?;
                    continue;
                }
                if !has_output
                    || port.direction != PortDirection::Output
                    || port.selected_line.is_some()
                {
                    return Err("funded Tick accepts only acknowledged local output Fores".into());
                }
                maximum_deliveries =
                    maximum_deliveries.max(fore::output_items(port, interaction, residence));
                fore_count = fore_count
                    .checked_add(1)
                    .ok_or("Tick Fore count overflow")?;
            }
        }
        let plans = &plans[..n];
        let lowered = lower_local_fragment_set_layout_from_plans(
            plans,
            if residence.is_some() {
                super::super::preparation::state_storage_profile().with_body_state_residence()
            } else {
                FIXED_KERNEL_STORAGE_PROFILE
            },
            bounds(),
        )
        .map_err(|_| "selected Tick lowering footprint is unsupported")?;
        if lowered.nodes == 0 {
            return Err("funded IMAGE requires actual installed Back".into());
        }
        for _ in 0..fore_count {
            signs = signs
                .checked_add(
                    maximum_deliveries
                        .checked_mul(3)
                        .and_then(|n| n.checked_add(1))
                        .ok_or("Tick Fore Sign overflow")?,
                )
                .ok_or("Tick Fore Sign overflow")?;
        }
        let value_bytes =
            HostedValueStore::canonical_storage_bytes((0..items.max(1)).map(|_| maximum))
                .map_err(|_| "Tick value storage footprint is invalid")?;
        let clock_identity_bytes = timer
            .monotonic_identity_backing_bound(&host.host_id, &host.boot_id)
            .ok_or("selected timer has no finite clock identity preparation bound")?;
        let mut peak = ImageMemoryLease::owned_backing_bytes();
        // Initial lowering and the later exact resource reservation lowering
        // are separately funded while retained kernel identities coexist.
        add(&mut peak, lowered.peak_owned_bytes)?;
        add(&mut peak, lowered.peak_owned_bytes)?;
        add(&mut peak, lowered.retained_owned_bytes)?;
        add(&mut peak, size_of::<InstalledScheduler>())?;
        add(&mut peak, size_of::<KernelTables>())?;
        add(&mut peak, value_bytes)?;
        add(&mut peak, array::<u32>(usize::from(items.max(1)))?)?;
        add(&mut peak, tick_vectors)?;
        add(
            &mut peak,
            HostedSignLog::canonical_storage_bytes(signs, if fore_count == 0 { 0 } else { signs })
                .ok_or("Tick Sign storage footprint invalid")?,
        )?;
        add(&mut peak, array::<HostCallRequest>(requests)?)?;
        add(&mut peak, array::<KernelEvent>(usize::from(signs))?)?;
        add(
            &mut peak,
            array::<crate::body_execution::ObservedKernelEvent>(usize::from(signs))?,
        )?;
        // The reference observation vector coexists until prepared clock ownership replaces it.
        add(
            &mut peak,
            array::<crate::body_execution::ObservedKernelEvent>(usize::from(signs))?,
        )?;
        add(
            &mut peak,
            array::<conduit_core::MonotonicClockIdentity>(usize::from(signs))?,
        )?;
        add(&mut peak, array::<(u32, u64)>(usize::from(signs))?)?;
        add(
            &mut peak,
            clock_identity_bytes
                .checked_mul(usize::from(signs) + 2)
                .ok_or("Tick clock backing overflow")?,
        )?;
        add(&mut peak, diagnostic::CAPACITY)?;
        add(&mut peak, diagnostic::CAPACITY)?;
        metadata(&mut peak, &lowered, n)?;
        fore::backing(&mut peak, plots, interaction, residence)?;
        if let Some(selected) = residence {
            residence::prepare_bound(&mut peak, request, selected, inputs)?;
        }
        lifecycle_backing(&mut peak, request, host)?;
        add(
            &mut peak,
            residence::reservation_backing(ledger, &reservations[..n], residence.is_some())?,
        )?;
        Ok(Self {
            peak_bytes: peak,
            lowering_bytes: lowered.peak_owned_bytes,
            value_bytes,
            clock_identity_bytes,
        })
    }
}
fn metadata(bytes: &mut usize, layout: &FragmentSetLayout, parts: usize) -> Result<(), String> {
    let nodes = usize::from(layout.nodes);
    add(bytes, array::<Option<String>>(MAX_NODES)?)?;
    add(
        bytes,
        array::<Option<super::super::typed_record_back::TypedRecordHost>>(nodes)?,
    )?;
    add(
        bytes,
        array::<Option<super::super::image_text_back::ImageTextHost>>(nodes)?,
    )?;
    add(
        bytes,
        array::<Option<super::super::image_text_record_back::ImageTextRecordHost>>(nodes)?,
    )?;
    add(
        bytes,
        array::<Option<super::super::text_state_back::TextStateHost>>(nodes)?,
    )?;
    add(
        bytes,
        array::<super::super::data_text_host::DataTextGenerationHosts<'_>>(parts)?,
    )?;
    add(
        bytes,
        "value/text"
            .len()
            .checked_mul(parts)
            .ok_or("Tick data metadata overflow")?,
    )?;
    add(bytes, array::<LoweredFragmentActivations>(parts)?)?;
    // Fragment/Plan reference lists plus one table binding reference list.
    add(bytes, array::<&conduit_core::PlanFragment>(parts)?)?;
    add(bytes, array::<&conduit_core::Plan>(parts)?)?;
    add(
        bytes,
        array::<&conduit_plan_lowering::lowering::LoweredPlanFragment>(parts)?,
    )?;
    Ok(())
}
fn lifecycle_backing(
    bytes: &mut usize,
    request: &BodyRunRequest<'_>,
    host: &HostAdvertisement,
) -> Result<(), String> {
    // PlanReady and Started each own a Wake clone; the intermediate and final
    // copies can coexist during the second transition. Immutable worksets share.
    let prior = memory::wake_bytes(request.wake)?;
    add(bytes, prior)?;
    add(bytes, prior)?;
    // Existing finite lifecycle ceilings bound growth of the two cloned vectors.
    let signs = conduit_body::MAX_WAKE_SIGNS;
    let plans = conduit_body::MAX_WAKE_PLANS;
    for _ in 0..2 {
        add(bytes, array::<conduit_core::SignId>(signs)?)?;
        add(bytes, array::<conduit_body::WakeLifecycleEvent>(signs)?)?;
        add(bytes, array::<conduit_body::WakePlan>(plans)?)?;
    }
    let plan_id = request.plan.plan_id.0.len();
    let active_id = "body-play/sha256:".len() + 64;
    // Each transition creates an event/sign and PlanReady adds a plan row.
    for _ in 0..2 {
        add(bytes, plan_id)?;
        add(bytes, 64)?;
        add(bytes, 64)?;
    }
    add(bytes, plan_id)?;
    add(bytes, active_id)?;
    add(bytes, active_id)?;
    // The validation of Started compares a separately derived expected Play.
    add(bytes, request.plan.body_id.as_str().len())?;
    add(bytes, request.plan.wake_id.as_str().len())?;
    add(bytes, plan_id)?;
    add(bytes, active_id)?;
    // A borrowed BodyPlan seal comparison temporarily owns its canonical ID.
    add(bytes, "body-plan/sha256:".len() + 64)?;
    // Bound actual prospective Play and three scoped SignIdentity values.
    add(bytes, request.plan.body_id.as_str().len())?;
    add(bytes, request.plan.wake_id.as_str().len())?;
    add(bytes, plan_id)?;
    add(bytes, active_id)?;
    for _ in 0..3 {
        add(bytes, host.host_id.0.len())?;
        add(bytes, host.boot_id.0.len())?;
        add(bytes, 64)?;
        add(bytes, active_id)?;
    }
    // Wake validation and lifecycle derivation produce one hexadecimal identity
    // at a time. Keep all four validation call results conservatively funded.
    add(bytes, 4 * 64)?;
    Ok(())
}
