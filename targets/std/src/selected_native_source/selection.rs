//! Select a native provider against the exact fragment or containing Body Play.
use super::*;
use conduit_body::{BodyPlan, BodyPlayIdentity, Wake};
use conduit_plan_lowering::{lowering::LoweredPlanFragment, selected_operation::*};

enum PlayScope<'a> {
    Fragment(&'a ActivePlayIdentity),
    Body {
        wake: &'a Wake,
        plan: &'a BodyPlan,
        play: &'a BodyPlayIdentity,
    },
}
impl InitializedNativeSource {
    pub(crate) fn matches(&self, gear: &PlannedGear) -> bool {
        let d = &self.definition;
        let offer = &d.base.capabilities[0];
        gear.capability_id == offer.capability_id
            && gear.kind_id == d.kind.kind_id
            && gear.implementation_id == offer.implementation.implementation_id
            && gear.artifact_id == offer.implementation.artifact_id
    }
    pub(crate) fn has_image_backing(&self) -> bool {
        self._image_memory.is_some()
            && (matches!(self.provider, NativeProvider::Immediate(_)) || self.backing.is_some())
    }

    pub(crate) fn body_preparation_backing_bound(
        &self,
        body: &BodyPlan,
        gear: &PlannedGear,
    ) -> Result<usize, String> {
        if !self.matches(gear) || !self.has_image_backing() {
            return Err("Body native Source requires independently reserved worker backing".into());
        }
        let definition = &self.definition;
        let grant = &definition.grant;
        let identities = [
            &grant.host_id.0,
            &grant.boot_id.0,
            &definition.base.provider_instance_id.0,
            &body.plan_id.0,
            &grant.grant_id.0,
            &grant.contract_id.0,
            &grant.capability_id.0,
            &gear.implementation_id.0,
            &grant.host_call_contract_id.0,
            &grant.subject_kind.0,
            &definition.base.resources[0].pool_id.0,
            &definition.resource_generation.0,
        ];
        // Preparation temporarily owns the issued scope, grant, claim and table
        // identity. Charge each borrowed identity for each of those owners.
        let base = BaseCapabilityTable::single_operation_storage_bytes()
            .checked_add(definition.output_bytes as usize)
            .and_then(|n| n.checked_add(4 * 128))
            .ok_or("Body native source backing overflow")?;
        identities.into_iter().try_fold(base, |bytes, identity| {
            identity
                .capacity()
                .checked_mul(4)
                .and_then(|extra| bytes.checked_add(extra))
                .ok_or_else(|| "Body native source identity backing overflow".into())
        })
    }

    pub(crate) fn budget(
        &self,
        fragment: &PlanFragment,
        gear: &PlannedGear,
    ) -> Result<crate::installed_std::factory::BackBudget, String> {
        let d = &self.definition;
        let mut budget = crate::installed_std::factory::BackBudget {
            value_items: 2,
            value_bytes: d
                .input_bytes
                .checked_add(d.output_bytes)
                .ok_or("native Source value bytes overflow")?,
            host_requests: 1,
            sign_items: 16,
            maximum_value_bytes: d.input_bytes.max(d.output_bytes),
        };
        // A consumer may still hold a queued observation while the next Host
        // Call completes. Charge each selected local Cord's finite occupancy
        // in addition to the producer's current input and prepared output.
        for cord in fragment.connections.iter().filter(|cord| {
            cord.source_placement_id == gear.placement_id && cord.selected_line.is_none()
        }) {
            let maximum_queued_bytes = u64::from(cord.item_capacity) * u64::from(d.output_bytes);
            let queued_bytes = u64::from(cord.byte_capacity).min(maximum_queued_bytes) as u32;
            budget.value_items = budget
                .value_items
                .checked_add(cord.item_capacity)
                .ok_or("native Source queue item custody overflow")?;
            budget.value_bytes = budget
                .value_bytes
                .checked_add(queued_bytes)
                .ok_or("native Source queue byte custody overflow")?;
        }
        Ok(budget)
    }
    pub(crate) fn prepare<'a>(
        &'a mut self,
        registry: &BaseRegistry,
        host: &HostAdvertisement,
        fragment: &PlanFragment,
        lowered: &LoweredPlanFragment,
        active: &ActivePlayIdentity,
    ) -> Result<Option<PreparedNativeSource<'a>>, String> {
        self.prepare_scoped(
            registry,
            host,
            fragment,
            lowered,
            PlayScope::Fragment(active),
        )
    }
    pub(crate) fn prepare_body<'a>(
        &'a mut self,
        registry: &BaseRegistry,
        host: &HostAdvertisement,
        fragment: &PlanFragment,
        lowered: &LoweredPlanFragment,
        context: (
            &conduit_body::Wake,
            &conduit_body::BodyPlan,
            &conduit_body::BodyPlayIdentity,
        ),
    ) -> Result<Option<PreparedNativeSource<'a>>, String> {
        self.prepare_body_using(registry, host, fragment, lowered, context, |provider| {
            provider
        })
    }

    pub(crate) fn prepare_body_using<'a, P: BorrowMut<NativeProvider>>(
        &'a mut self,
        registry: &BaseRegistry,
        host: &HostAdvertisement,
        fragment: &PlanFragment,
        lowered: &LoweredPlanFragment,
        context: (&Wake, &BodyPlan, &BodyPlayIdentity),
        retain: impl FnOnce(&'a mut NativeProvider) -> P,
    ) -> Result<Option<NativeSourceOperation<P>>, String> {
        self.prepare_scoped_using(
            registry,
            host,
            fragment,
            lowered,
            PlayScope::Body {
                wake: context.0,
                plan: context.1,
                play: context.2,
            },
            retain,
        )
    }

    fn prepare_scoped<'a>(
        &'a mut self,
        registry: &BaseRegistry,
        host: &HostAdvertisement,
        fragment: &PlanFragment,
        lowered: &LoweredPlanFragment,
        play: PlayScope<'_>,
    ) -> Result<Option<PreparedNativeSource<'a>>, String> {
        self.prepare_scoped_using(registry, host, fragment, lowered, play, |provider| provider)
    }

    fn prepare_scoped_using<'a, P: BorrowMut<NativeProvider>>(
        &'a mut self,
        registry: &BaseRegistry,
        host: &HostAdvertisement,
        fragment: &PlanFragment,
        lowered: &LoweredPlanFragment,
        play: PlayScope<'_>,
        retain: impl FnOnce(&'a mut NativeProvider) -> P,
    ) -> Result<Option<NativeSourceOperation<P>>, String> {
        let Some((node, operation)) = self.bind_scope(registry, host, fragment, lowered, play)?
        else {
            return Ok(None);
        };
        Ok(Some(NativeSourceOperation::new(
            node,
            operation,
            retain(&mut self.provider),
            self.definition.output_bytes as usize,
        )))
    }

    /// Bind before moving the original worker and its backing out of the Host.
    /// A refusal or unselected Source leaves the Host's slot intact.
    #[allow(dead_code)] // Consumed by the owned resident kernel preparation.
    pub(crate) fn prepare_owned_body(
        slot: &mut Option<Self>,
        registry: &BaseRegistry,
        host: &HostAdvertisement,
        fragment: &PlanFragment,
        lowered: &LoweredPlanFragment,
        context: (&Wake, &BodyPlan, &BodyPlayIdentity),
    ) -> Result<Option<NativeSourceOperation<Self>>, String> {
        Self::prepare_body_with_owner(slot, registry, host, fragment, lowered, context, |owner| {
            owner
        })
    }

    #[allow(dead_code)]
    pub(crate) fn prepare_returning_body(
        slot: &mut Option<Self>,
        returned: &return_slot::NativeSourceReturnSlot,
        registry: &BaseRegistry,
        host: &HostAdvertisement,
        fragment: &PlanFragment,
        lowered: &LoweredPlanFragment,
        context: (&Wake, &BodyPlan, &BodyPlayIdentity),
    ) -> Result<Option<NativeSourceOperation<return_slot::ReturningNativeSource>>, String> {
        returned.require_available()?;
        Self::prepare_body_with_owner(slot, registry, host, fragment, lowered, context, |owner| {
            returned.retain(owner)
        })
    }

    pub(crate) fn prepare_body_with_owner<P: BorrowMut<NativeProvider>>(
        slot: &mut Option<Self>,
        registry: &BaseRegistry,
        host: &HostAdvertisement,
        fragment: &PlanFragment,
        lowered: &LoweredPlanFragment,
        context: (&Wake, &BodyPlan, &BodyPlayIdentity),
        retain: impl FnOnce(Self) -> P,
    ) -> Result<Option<NativeSourceOperation<P>>, String> {
        let Some(owner) = slot.as_ref() else {
            return Ok(None);
        };
        let Some((node, operation)) = owner.bind_scope(
            registry,
            host,
            fragment,
            lowered,
            PlayScope::Body {
                wake: context.0,
                plan: context.1,
                play: context.2,
            },
        )?
        else {
            return Ok(None);
        };
        let output_bytes = owner.definition.output_bytes as usize;
        let owner = slot.take().expect("bound native owner is retained");
        Ok(Some(NativeSourceOperation::new(
            node,
            operation,
            retain(owner),
            output_bytes,
        )))
    }

    fn bind_scope(
        &self,
        registry: &BaseRegistry,
        host: &HostAdvertisement,
        fragment: &PlanFragment,
        lowered: &LoweredPlanFragment,
        play: PlayScope<'_>,
    ) -> Result<Option<(NodeId, BoundBaseOperation)>, String> {
        let d = &self.definition;
        let mut gears = fragment.placements.iter().filter(|gear| self.matches(gear));
        let Some(gear) = gears.next() else {
            return Ok(None);
        };
        if let NativeProvider::Worker(worker) = &self.provider {
            if !worker.ready_for_play() {
                return Err("native worker is not ready and quiescent for a child Play".into());
            }
        }
        if gears.next().is_some() {
            return Err("native Source slot supports exactly one placement".into());
        }
        if !registry.entries().iter().any(|entry| entry == &d.base)
            || host.host_id != d.grant.host_id
            || host.boot_id != d.grant.boot_id
            || fragment.offer_generation != host.offer_generation
            || gear.base.as_ref()
                != host
                    .bases
                    .iter()
                    .find(|base| base.provider_instance_id == d.base.provider_instance_id)
                    .map(|base| base.binding())
                    .as_ref()
            || gear.resources.len() != 1
            || gear.resources[0].pool_id != d.base.resources[0].pool_id
            || gear.resources[0].class_id != d.base.resources[0].class_id
            || gear.resources[0].units != 1
            || gear.authority.len() != 1
        {
            return Err("native Source selected a stale registry, offer, grant or resource".into());
        }
        let a = &gear.authority[0];
        let g = &d.grant;
        if a.grant_id != g.grant_id
            || a.contract_id != g.contract_id
            || a.host_call_contract_id != g.host_call_contract_id
            || a.subject_kind != g.subject_kind
            || a.host_id != g.host_id
            || a.boot_id != g.boot_id
            || a.capability_id != g.capability_id
        {
            return Err(
                "native Source Plan does not possess the independently installed grant".into(),
            );
        }
        let offer = &d.base.capabilities[0];
        let resident_ambient = matches!(self.provider, NativeProvider::Worker(_))
            && matches!(
                (
                    d.kind.kind_id.as_str(),
                    offer.implementation.implementation_id.as_str()
                ),
                (
                    conduit_semantic_catalog::AMBIENT_HOME_OBSERVE_KIND,
                    conduit_std_offers::AMBIENT_HOME_SOURCE_IMPLEMENTATION
                ) | (
                    conduit_semantic_catalog::AMBIENT_CLOCK_KIND,
                    conduit_std_offers::AMBIENT_CLOCK_SOURCE_IMPLEMENTATION
                ) | (
                    conduit_semantic_catalog::RESIDENT_WALLPAPER_KIND,
                    conduit_std_offers::AMBIENT_WALLPAPER_SOURCE_IMPLEMENTATION
                ) | (
                    conduit_semantic_catalog::ENVIRONMENT_RECORDING_HISTORY_KIND,
                    conduit_std_offers::ENVIRONMENT_RECORDING_HISTORY_IMPLEMENTATION
                ) | (
                    conduit_semantic_catalog::ENVIRONMENT_RECORDING_PAIR_HISTORY_KIND,
                    conduit_std_offers::ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION
                )
            )
            && offer.implementation.execution_profile_id.as_str() == NATIVE_SOURCE_WORKER_PROFILE;
        // This resident worker uses the nonwrapping Host Call request sequence.
        // Each Play has its own finite authority and only one request in flight.
        let maximum_operations = if resident_ambient { u32::MAX } else { 1 };
        let envelope: CapabilityEnvelopeId = "std/native-source/exact@1".into();
        let scope = BaseCapabilityScope {
            host_id: host.host_id.clone(),
            boot_id: host.boot_id.clone(),
            base_instance_id: d.base.provider_instance_id.clone(),
            base_provider_generation: d.base.provider_generation,
            plan_id: match play {
                PlayScope::Fragment(active) => &active.plan_id,
                PlayScope::Body { plan, .. } => &plan.plan_id,
            }
            .clone(),
            active_play_id: match play {
                PlayScope::Fragment(active) => &active.active_play_id,
                PlayScope::Body { play, .. } => &play.active_play_id,
            }
            .clone(),
            authority_grant_id: g.grant_id.clone(),
            authority_contract_id: g.contract_id.clone(),
            capability_id: g.capability_id.clone(),
            implementation_id: gear.implementation_id.clone(),
            operation_contract_id: g.host_call_contract_id.clone(),
            subject_kind: g.subject_kind.clone(),
            resource_pool_id: d.base.resources[0].pool_id.clone(),
            resource_generation_id: d.resource_generation.clone(),
            envelope_id: envelope.clone(),
            maximum_parameter_bytes: d.input_bytes,
            maximum_result_bytes: d.output_bytes,
            maximum_work_units: 1,
            maximum_in_flight: 1,
            maximum_operations,
        };
        let authority = BaseCapabilityAuthority {
            grant: g.clone(),
            base_instance_id: scope.base_instance_id.clone(),
            base_provider_generation: scope.base_provider_generation,
            resource_pool_id: scope.resource_pool_id.clone(),
            resource_generation_id: scope.resource_generation_id.clone(),
            operation_contract_id: scope.operation_contract_id.clone(),
            envelope_id: envelope,
            maximum_parameter_bytes: d.input_bytes,
            maximum_result_bytes: d.output_bytes,
            maximum_work_units: 1,
            maximum_in_flight: 1,
            maximum_operations,
        };
        let claim = BaseOperationClaim {
            host_id: scope.host_id.clone(),
            boot_id: scope.boot_id.clone(),
            base_instance_id: scope.base_instance_id.clone(),
            base_provider_generation: scope.base_provider_generation,
            plan_id: scope.plan_id.clone(),
            active_play_id: scope.active_play_id.clone(),
            implementation_id: scope.implementation_id.clone(),
            operation_contract_id: scope.operation_contract_id.clone(),
            subject_kind: scope.subject_kind.clone(),
            resource_pool_id: scope.resource_pool_id.clone(),
            resource_generation_id: scope.resource_generation_id.clone(),
            envelope_id: scope.envelope_id.clone(),
            parameter_bytes: d.input_bytes,
            work_units: 1,
        };
        let mut issuer = [0; 32];
        getrandom::fill(&mut issuer)
            .map_err(|error| format!("native Source issuer entropy: {error}"))?;
        let mut table = BaseCapabilityTable::new(
            host.host_id.clone(),
            host.boot_id.clone(),
            d.base.provider_instance_id.clone(),
            d.base.provider_generation,
            issuer,
            1,
        )
        .map_err(|error| format!("native Source table: {error:?}"))?;
        let handle = table
            .issue(CapabilityIssueRequest { scope, authority })
            .map_err(|error| format!("native Source possession: {error:?}"))?;
        let contract = SelectedOperationContract {
            kind: &d.kind,
            call: g.host_call_contract_id.as_str(),
            input_bytes: d.input_bytes,
            output_bytes: d.output_bytes,
            resource_bytes: d.resource_bytes,
        };
        let node = match play {
            PlayScope::Fragment(active) => bind_selected_configured_operation(
                &table,
                &claim,
                contract,
                &d.configuration,
                SelectedOperationPlan {
                    fragment,
                    lowered,
                    active,
                    placement_id: &gear.placement_id,
                },
            ),
            PlayScope::Body { wake, plan, play } => bind_body_selected_configured_operation(
                &table,
                &claim,
                contract,
                &d.configuration,
                SelectedBodyOperationPlan {
                    wake,
                    plan,
                    play,
                    fragment,
                    lowered,
                    placement_id: &gear.placement_id,
                },
            ),
        }
        .map_err(|error| format!("native Source selection: {error:?}"))?;
        let operation = BoundBaseOperation::bind(table, handle, claim)
            .map_err(|(_, _, _, error)| format!("native Source binding: {error:?}"))?;
        Ok(Some((node, operation)))
    }
}
