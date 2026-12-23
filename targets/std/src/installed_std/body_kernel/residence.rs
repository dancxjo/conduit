//! Exact Root-supplied State and selected JSON file custody for one Body Play.
use super::*;
use crate::body_execution::residence::ResidenceContext;
use conduit_plan_lowering::lowering::{LoweredPlanFragment, LoweredState};

#[cfg(target_os = "linux")]
mod recording;
#[cfg(target_os = "linux")]
pub(super) use recording::prepare_recording;

pub(super) const RECORDING_IMPLEMENTATION: &str = "std/file-environment-recording-publish@1";

pub(super) struct BodyResidences<'a> {
    states: Vec<Option<crate::state_value::InstalledDurableStateHost>>,
    #[cfg(target_os = "linux")]
    json: Option<super::super::json_snapshot_host::JsonSnapshotHost<'a>>,
    _lifetime: core::marker::PhantomData<&'a ()>,
}
pub(super) fn supports(operation: &LoweredHostCall) -> bool {
    matches!(
        operation.contract_id.as_str(),
        conduit_std_offers::STATE_VALUE_DURABLE_RECOVER_HOST_CALL
            | conduit_std_offers::STATE_VALUE_DURABLE_COMMIT_HOST_CALL
            | conduit_std_offers::JSON_SNAPSHOT_PUBLISH_CALL
            | conduit_std_offers::JSON_SNAPSHOT_READ_CALL
    )
}
/// This initial residence profile has one exact local partition, preserving
/// the original State ordinal/slot and its ordinary validation path.
pub(super) fn prepare_state(
    fragment: &PlanFragment,
    state: &LoweredState,
    context: ResidenceContext<'_, '_>,
    values: &mut HostedValueStore,
) -> Result<InstalledBack, String> {
    let play = conduit_core::bind_active_play(
        &fragment.plan_id,
        &fragment.host_id,
        &fragment.boot_id,
        context.play_sequence,
    );
    #[cfg(target_os = "linux")]
    {
        let placement = fragment
            .placements
            .iter()
            .find(|gear| gear.gear_id == state.contract.gear_id)
            .ok_or("Body State placement absent")?;
        Ok(InstalledBack::DurableState(Box::new(
            crate::state_value::prepare_body_durable_state(
                fragment,
                state,
                &play,
                context.body.as_str(),
                values,
                context
                    .owner
                    .software_for(placement)
                    .ok_or("Body State offer witness absent")?,
                context
                    .owner
                    .configuration_for(placement)
                    .ok_or("Body State Source witness absent")?,
            )?,
        )))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (state, play, values);
        Err("Body file residence requires Linux".into())
    }
}
impl<'a> BodyResidences<'a> {
    pub(super) fn prepare(
        fragments: &[&PlanFragment],
        partitions: &[LoweredPlanFragment],
        context: Option<ResidenceContext<'a, '_>>,
        #[cfg(target_os = "linux")] recording_host: Option<
            super::super::json_snapshot_host::JsonSnapshotHost<'a>,
        >,
    ) -> Result<Self, String> {
        let count = if context.is_some() {
            fragments.iter().map(|f| f.placements.len()).sum()
        } else {
            0
        };
        let mut states = (0..count).map(|_| None).collect::<Vec<_>>();
        #[cfg(target_os = "linux")]
        let mut json = recording_host;
        #[cfg(not(target_os = "linux"))]
        if fragments.iter().flat_map(|f| &f.placements).any(|p| {
            matches!(
                p.implementation_id.as_str(),
                conduit_std_offers::JSON_SNAPSHOT_PUBLISH_IMPLEMENTATION
                    | conduit_std_offers::JSON_SNAPSHOT_READ_IMPLEMENTATION
            )
        }) {
            return Err("selected Body JSON residence requires Linux".into());
        }
        let mut state_count = 0usize;
        for (fragment, part) in fragments.iter().zip(partitions) {
            for state in &part.states {
                let context = context.ok_or("Body State has no explicit residence")?;
                let placement = fragment
                    .placements
                    .iter()
                    .find(|p| p.gear_id == state.contract.gear_id)
                    .ok_or("Body State placement absent")?;
                if placement.implementation_id.as_str()
                    != conduit_std_offers::STATE_VALUE_DURABLE_STD_IMPLEMENTATION
                {
                    return Err("Body residence supports only exact durable State".into());
                }
                let binding = crate::state_value::DurableStateBinding {
                    body: context.body.as_str().into(),
                    state: state.contract.state_id.clone(),
                    value_kind: state.contract.value_kind.clone(),
                    maximum_value_bytes: state.contract.maximum_value_bytes,
                };
                states[usize::from(state.node.0)] = Some(
                    crate::state_value::InstalledDurableStateHost::open_selected(
                        {
                            #[cfg(target_os = "linux")]
                            {
                                context.owner.state_execution_root()
                            }
                            #[cfg(not(target_os = "linux"))]
                            {
                                context.selection.state_root
                            }
                        },
                        binding,
                    )
                    .map_err(|error| format!("open Body State residence: {error:?}"))?,
                );
                state_count += 1;
            }
            #[cfg(target_os = "linux")]
            if fragment.placements.iter().any(|p| {
                matches!(
                    p.implementation_id.as_str(),
                    conduit_std_offers::JSON_SNAPSHOT_PUBLISH_IMPLEMENTATION
                        | conduit_std_offers::JSON_SNAPSHOT_READ_IMPLEMENTATION
                )
            }) {
                if json.is_some() {
                    return Err("Body residence admits one selected JSON operation".into());
                }
                let selected = context
                    .and_then(|c| c.selection.json_snapshot)
                    .ok_or("Body JSON operation has no retained selection")?;
                json = super::super::json_snapshot_host::JsonSnapshotHost::prepare_for_base(
                    fragment,
                    &part.identity,
                    Some(selected),
                    selected.base_id().as_str(),
                )?;
            }
        }
        if let Some(context) = context {
            if state_count == 0 {
                return Err("Body residence has no exact durable State".into());
            }
            if let Some(expected) = context.selection.state_precondition {
                if state_count != 1 {
                    return Err("Body State precondition requires exactly one State".into());
                }
                states
                    .iter_mut()
                    .flatten()
                    .next()
                    .ok_or("Body State precondition has no selected State")?
                    .require_current(expected)
                    .map_err(|error| format!("Body State precondition: {error:?}"))?;
            }
            #[cfg(target_os = "linux")]
            if context.selection.json_snapshot.is_some() != json.is_some() {
                return Err("Body selected JSON residence has no exact operation".into());
            }
        }
        Ok(Self {
            states,
            #[cfg(target_os = "linux")]
            json,
            _lifetime: core::marker::PhantomData,
        })
    }
    pub(super) fn retained_backing_bytes(&self) -> Option<usize> {
        let mut bytes = self.states.capacity().checked_mul(core::mem::size_of::<
            Option<crate::state_value::InstalledDurableStateHost>,
        >())?;
        for state in self.states.iter().flatten() {
            bytes = bytes.checked_add(state.retained_backing_bytes()?)?;
        }
        #[cfg(target_os = "linux")]
        if self.json.is_some() {
            // Existing JSON profile is a qualified bound on the actual fixed
            // provider+metadata construction, independent of kernel values.
            bytes =
                bytes.checked_add(conduit_std_offers::JSON_SNAPSHOT_PREPARATION_BYTES as usize)?;
        }
        Some(bytes)
    }
    /// Snapshot call identities are shared by selected Text and JSON Backs.
    /// Dispatch only nodes whose exact provider was retained by this owner;
    /// a failure from that provider remains handled and must never fall back.
    pub(super) fn handles(&self, operation: &LoweredHostCall, request: HostCallRequest) -> bool {
        if !supports(operation) {
            return false;
        }
        if self
            .states
            .get(usize::from(request.node.0))
            .is_some_and(Option::is_some)
        {
            return true;
        }
        #[cfg(target_os = "linux")]
        if self
            .json
            .as_ref()
            .is_some_and(|host| host.contains_node(request.node))
        {
            return true;
        }
        false
    }
    pub(super) fn dispatch(
        &mut self,
        scheduler: &mut InstalledScheduler,
        operation: &LoweredHostCall,
        request: HostCallRequest,
    ) -> Result<(), String> {
        if let Some(host) = self
            .states
            .get_mut(usize::from(request.node.0))
            .and_then(Option::as_mut)
        {
            let outcome =
                super::super::durable_state_host::outcome(scheduler, operation, request, host)?;
            return scheduler
                .complete_host_call(request.node, request.request, outcome)
                .map_err(|error| format!("complete Body State operation: {error:?}"));
        }
        #[cfg(target_os = "linux")]
        if let Some(host) = self
            .json
            .as_mut()
            .filter(|host| host.contains_node(request.node))
        {
            let input = scheduler
                .host_value(request.input.value)
                .map_err(|error| format!("read Body JSON input: {error:?}"))?;
            let result = host.execute(request, input);
            return super::super::json_snapshot_host::complete(
                scheduler, operation, request, result,
            );
        }
        Err("Body residence Host Call has no exact prepared owner".into())
    }
}
