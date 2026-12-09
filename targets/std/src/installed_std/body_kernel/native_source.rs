//! An actual retained immediate native owner beneath the ordinary Body kernel.
use super::*;
use crate::selected_native_source::return_slot::{NativeSourceReturnSlot, ReturningNativeSource};
use crate::selected_native_source::{
    InitializedNativeSource, NativeProvider, NativeSourceOperation,
};
use conduit_body::{BodyPlan, BodyPlayIdentity, Wake};
use conduit_core::{BaseRegistry, HostAdvertisement};
use conduit_plan_lowering::lowering::LoweredPlanFragment;
use std::borrow::BorrowMut;

pub(crate) struct NativeBodySource<'owner, 'context> {
    pub owners: [Option<NativeBodyOwner<'owner, 'context>>; 2],
    pub registry: &'context BaseRegistry,
    pub host: &'context HostAdvertisement,
    pub wake: &'context Wake,
    pub plan: &'context BodyPlan,
    pub play: &'context BodyPlayIdentity,
}
pub(crate) enum NativeBodyOwner<'owner, 'context> {
    Borrowed(&'owner mut InitializedNativeSource),
    Retained {
        source: &'context mut Option<InitializedNativeSource>,
        returned: &'context NativeSourceReturnSlot,
    },
}

impl NativeBodyOwner<'_, '_> {
    pub(crate) fn initialized(&self) -> Option<&InitializedNativeSource> {
        match self {
            Self::Borrowed(source) => Some(source),
            Self::Retained { source, .. } => source.as_ref(),
        }
    }
}

pub(super) enum BodyNativeProvider<'a> {
    Borrowed(&'a mut NativeProvider),
    Retained(ReturningNativeSource),
}

impl Borrow<NativeProvider> for BodyNativeProvider<'_> {
    fn borrow(&self) -> &NativeProvider {
        match self {
            Self::Borrowed(provider) => provider,
            Self::Retained(provider) => provider.borrow(),
        }
    }
}

impl BorrowMut<NativeProvider> for BodyNativeProvider<'_> {
    fn borrow_mut(&mut self) -> &mut NativeProvider {
        match self {
            Self::Borrowed(provider) => provider,
            Self::Retained(provider) => provider.borrow_mut(),
        }
    }
}

pub(super) type NativeSourceRoute<'a> = SourceRoute<BodyNativeProvider<'a>>;

pub(crate) struct SourceRoute<P: BorrowMut<NativeProvider>> {
    pub(crate) source: NativeSourceOperation<P>,
    image_backed: bool,
    budget: super::super::factory::BackBudget,
    cancellation: Option<conduit_kernel::scheduler::HostCallCancellation>,
}
impl<P: BorrowMut<NativeProvider>> SourceRoute<P> {
    pub(super) fn image_backing_bytes(&self) -> Option<usize> {
        if !self.image_backed {
            return None;
        }
        core::mem::size_of::<Option<Self>>().checked_add(self.source.retained_backing_bytes()?)
    }
    pub(super) fn node(&self) -> conduit_kernel::NodeId {
        self.source.node
    }
    pub(super) fn input_bytes(&self) -> u32 {
        self.source.input_bytes()
    }
    pub(super) fn budget(&self) -> &super::super::factory::BackBudget {
        &self.budget
    }
    pub(super) fn matches_call(
        &self,
        node: conduit_kernel::NodeId,
        call: conduit_kernel::HostCallId,
    ) -> bool {
        node == self.source.node && call == conduit_kernel::HostCallId(0)
    }
}
pub(super) fn prepare<'a>(
    native: Option<NativeBodySource<'a, '_>>,
    fragments: &[&PlanFragment],
    partitions: &[conduit_plan_lowering::lowering::LoweredPlanFragment],
) -> Result<[Option<NativeSourceRoute<'a>>; 2], String> {
    let mut routes = [None, None];
    if let Some(native) = native {
        for (route, owner) in routes.iter_mut().zip(native.owners) {
            if let Some(owner) = owner {
                *route = prepare_one(
                    owner,
                    native.registry,
                    native.host,
                    (native.wake, native.plan, native.play),
                    fragments,
                    partitions,
                )?;
            }
        }
    }
    if let [Some(first), Some(second)] = &routes {
        if first.node() == second.node() {
            return Err("Body native Sources cannot own the same placement".into());
        }
    }
    Ok(routes)
}

fn prepare_one<'a>(
    owner: NativeBodyOwner<'a, '_>,
    registry: &BaseRegistry,
    host: &HostAdvertisement,
    body: (&Wake, &BodyPlan, &BodyPlayIdentity),
    fragments: &[&PlanFragment],
    partitions: &[conduit_plan_lowering::lowering::LoweredPlanFragment],
) -> Result<Option<NativeSourceRoute<'a>>, String> {
    let Some(initialized) = owner.initialized() else {
        return Ok(None);
    };
    let Some(selected) = select_route(initialized, fragments, partitions)? else {
        return Ok(None);
    };
    let source = match owner {
        NativeBodyOwner::Borrowed(owner) => owner.prepare_body_using(
            registry,
            host,
            selected.fragment,
            &selected.lowered,
            body,
            BodyNativeProvider::Borrowed,
        ),
        NativeBodyOwner::Retained { source, returned } => {
            returned.require_available()?;
            InitializedNativeSource::prepare_body_with_owner(
                source,
                registry,
                host,
                selected.fragment,
                &selected.lowered,
                body,
                |owner| BodyNativeProvider::Retained(returned.retain(owner)),
            )
        }
    }?
    .ok_or("Body native owner lost its selected placement")?;
    Ok(Some(selected.install(source)))
}

pub(crate) fn prepare_owned(
    slot: &mut Option<InitializedNativeSource>,
    registry: &BaseRegistry,
    host: &HostAdvertisement,
    body: (&Wake, &BodyPlan, &BodyPlayIdentity),
    fragments: &[&PlanFragment],
    partitions: &[LoweredPlanFragment],
) -> Result<Option<SourceRoute<InitializedNativeSource>>, String> {
    let Some(owner) = slot.as_ref() else {
        return Ok(None);
    };
    let Some(selected) = select_route(owner, fragments, partitions)? else {
        return Ok(None);
    };
    let source = InitializedNativeSource::prepare_owned_body(
        slot,
        registry,
        host,
        selected.fragment,
        &selected.lowered,
        body,
    )?
    .ok_or("Body native owner lost its selected placement")?;
    Ok(Some(selected.install(source)))
}

#[allow(dead_code)]
pub(crate) fn prepare_returning(
    slot: &mut Option<InitializedNativeSource>,
    returned: &crate::selected_native_source::return_slot::NativeSourceReturnSlot,
    registry: &BaseRegistry,
    host: &HostAdvertisement,
    body: (&Wake, &BodyPlan, &BodyPlayIdentity),
    fragments: &[&PlanFragment],
    partitions: &[LoweredPlanFragment],
) -> Result<
    Option<SourceRoute<crate::selected_native_source::return_slot::ReturningNativeSource>>,
    String,
> {
    let Some(owner) = slot.as_ref() else {
        return Ok(None);
    };
    let Some(selected) = select_route(owner, fragments, partitions)? else {
        return Ok(None);
    };
    let source = InitializedNativeSource::prepare_returning_body(
        slot,
        returned,
        registry,
        host,
        selected.fragment,
        &selected.lowered,
        body,
    )?
    .ok_or("Body native owner lost its selected placement")?;
    Ok(Some(selected.install(source)))
}

struct SelectedRoute<'a> {
    fragment: &'a PlanFragment,
    lowered: LoweredPlanFragment,
    node: conduit_kernel::NodeId,
    image_backed: bool,
    budget: super::super::factory::BackBudget,
}

impl SelectedRoute<'_> {
    fn install<P: BorrowMut<NativeProvider>>(
        self,
        mut source: NativeSourceOperation<P>,
    ) -> SourceRoute<P> {
        // The operation keeps its fragment and Body identities. Only the
        // scheduler's numeric node changes after verified combined lowering.
        source.node = self.node;
        SourceRoute {
            source,
            budget: self.budget,
            image_backed: self.image_backed,
            cancellation: None,
        }
    }
}

fn select_route<'a>(
    owner: &InitializedNativeSource,
    fragments: &[&'a PlanFragment],
    partitions: &[LoweredPlanFragment],
) -> Result<Option<SelectedRoute<'a>>, String> {
    let mut selected = fragments.iter().enumerate().flat_map(|(index, fragment)| {
        fragment
            .placements
            .iter()
            .filter(|gear| owner.matches(gear))
            .map(move |gear| (index, *fragment, gear))
    });
    let Some((index, fragment, gear)) = selected.next() else {
        return Ok(None);
    };
    if selected.next().is_some() {
        return Err("Body native Source requires one exact retained owner".into());
    }
    let map = &partitions
        .get(index)
        .ok_or("Body native partition map is absent")?
        .identity;
    if map.plan_id != fragment.plan_id || map.fragment_id != fragment.fragment_id {
        return Err("Body native partition differs from its selected fragment".into());
    }
    let node = map
        .node_for_placement(&gear.placement_id)
        .ok_or("Body native node was not lowered")?;
    let budget = owner.budget(fragment, gear)?;
    let image_backed = owner.has_image_backing();
    let lowered = conduit_plan_lowering::lowering::lower_plan_fragment(fragment)
        .map_err(|e| format!("Body native lowering: {e:?}"))?;
    Ok(Some(SelectedRoute {
        fragment,
        lowered,
        node,
        image_backed,
        budget,
    }))
}
impl<P: BorrowMut<NativeProvider>> SourceRoute<P> {
    pub(super) fn begin(
        &mut self,
        request: HostCallRequest,
        scheduler: &mut InstalledScheduler,
        operations: &[LoweredHostCall],
        diagnostic_slot: &mut Option<diagnostic::Diagnostic>,
    ) -> Result<(), String> {
        let maximum = operations
            .iter()
            .find(|op| op.node == request.node && op.call == request.call)
            .ok_or_else(|| {
                diagnostic::error(
                    diagnostic_slot,
                    format_args!("Body native request has no exact Host Call"),
                )
            })?
            .binding
            .maximum_output_bytes;
        let input = scheduler.host_value(request.input.value).map_err(|e| {
            diagnostic::error(diagnostic_slot, format_args!("Body native input: {e:?}"))
        })?;
        let bytes = self
            .source
            .read(request, input)
            .map_err(|error| diagnostic::error(diagnostic_slot, format_args!("{error}")))?;
        let Some(bytes) = bytes else {
            return Ok(());
        };
        let value = scheduler.store_host_value(bytes).map_err(|e| {
            diagnostic::error(diagnostic_slot, format_args!("Body native output: {e:?}"))
        })?;
        scheduler
            .complete_host_call(
                request.node,
                request.request,
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: Some(BoundedValueRef::new(value, maximum).map_err(|e| {
                        diagnostic::error(diagnostic_slot, format_args!("Body native bound: {e:?}"))
                    })?),
                    failure: None,
                },
            )
            .map_err(|e| {
                diagnostic::error(
                    diagnostic_slot,
                    format_args!("Body native completion: {e:?}"),
                )
            })?;
        Ok(())
    }

    pub(super) fn cancel(
        &mut self,
        cancellation: conduit_kernel::scheduler::HostCallCancellation,
        scheduler: &mut InstalledScheduler,
        diagnostic_slot: &mut Option<diagnostic::Diagnostic>,
    ) -> Result<(), String> {
        self.source.cancel();
        if self.source.is_pending() {
            self.cancellation = Some(cancellation);
            return Ok(());
        }
        scheduler
            .complete_host_call(
                cancellation.node,
                cancellation.request,
                HostCallOutcome {
                    disposition: HostCallDisposition::Cancelled,
                    output: None,
                    failure: None,
                },
            )
            .map_err(|e| {
                diagnostic::error(
                    diagnostic_slot,
                    format_args!("Body native cancellation: {e:?}"),
                )
            })?;
        Ok(())
    }

    /// Poll once. The cancellation acknowledgement follows worker quiescence.
    pub(super) fn poll(
        &mut self,
        scheduler: &mut InstalledScheduler,
        operations: &[LoweredHostCall],
    ) -> Result<(), String> {
        let ready = self.source.poll()?;
        let completion = if let Some((request, bytes)) = ready {
            let maximum = operations
                .iter()
                .find(|op| op.node == request.node && op.call == request.call)
                .ok_or("Body native completion lost its exact operation")?
                .binding
                .maximum_output_bytes;
            let value = scheduler
            .store_host_value(bytes)
            .map_err(|error| {
                format!(
                    "Body native pending output for {:?}: {} bytes, admitted per-output maximum {maximum}: {error:?}",
                    request.request,
                    bytes.len()
                )
            })?;
            Some((
                request.node,
                request.request,
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: Some(
                        BoundedValueRef::new(value, maximum)
                            .map_err(|e| format!("Body native pending bound: {e:?}"))?,
                    ),
                    failure: None,
                },
            ))
        } else if !self.source.is_pending() {
            self.cancellation.take().map(|cancel| {
                (
                    cancel.node,
                    cancel.request,
                    HostCallOutcome {
                        disposition: HostCallDisposition::Cancelled,
                        output: None,
                        failure: None,
                    },
                )
            })
        } else {
            None
        };
        if let Some((node, request, outcome)) = completion {
            scheduler
                .complete_host_call(node, request, outcome)
                .map_err(|e| format!("Body native pending completion: {e:?}"))?;
        }
        Ok(())
    }
}

impl BodyKernel<'_> {
    pub(super) fn begin_native_source(&mut self, request: HostCallRequest) -> Result<bool, String> {
        let Some(native) = self
            .native_source
            .iter_mut()
            .flatten()
            .find(|s| s.matches_call(request.node, request.call))
        else {
            return Ok(false);
        };
        native.begin(
            request,
            &mut self.scheduler,
            &self.operations,
            &mut self.error_diagnostic,
        )?;
        Ok(true)
    }
    pub(super) fn cancel_native_source(
        &mut self,
        cancellation: conduit_kernel::scheduler::HostCallCancellation,
    ) -> Result<bool, String> {
        let Some(native) = self
            .native_source
            .iter_mut()
            .flatten()
            .find(|s| s.matches_call(cancellation.node, cancellation.call))
        else {
            return Ok(false);
        };
        native.cancel(
            cancellation,
            &mut self.scheduler,
            &mut self.error_diagnostic,
        )?;
        Ok(true)
    }

    pub(super) fn native_source_pending(&self) -> bool {
        self.native_source
            .iter()
            .flatten()
            .any(|n| n.source.is_pending())
    }

    pub(super) fn poll_native_source(&mut self) -> Result<(), String> {
        for route in self.native_source.iter_mut().flatten() {
            route.poll(&mut self.scheduler, &self.operations)?;
        }
        Ok(())
    }
}
