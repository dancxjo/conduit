//! Runtime possession for the discovered surface carried by the native Mask.

use alloc::format;
use conduit_core::{
    ActivePlayId, BaseCapabilityAuthority, BaseCapabilityScope, BaseCapabilityTable,
    BaseOperationClaim, BaseOperationLease, CapabilityEnvelopeId, CapabilityIssueRequest,
    CapabilityLifecycle, HostCallContractId, OfferedResourceCord, Plan, ResourceGenerationId,
    ResourcePortLifecycle,
};
use serde::Serialize;

use crate::native_surface_provider::NativeSurfaceProvider;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct NativeSurfacePossessionReceipt {
    pub connection_id: conduit_core::ConnectionId,
    pub resource_pool_id: conduit_core::ResourcePoolId,
    pub provider_instance_id: conduit_core::BaseInstanceId,
    pub provider_generation: u64,
    pub lifecycle: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeSurfacePossessionError {
    InvalidPlan,
    ClaimRefused,
    RetirementRefused,
}

use NativeSurfacePossessionError::{ClaimRefused, InvalidPlan, RetirementRefused};

// One exact renderer resource operation, retained until its Mask Play retires.
#[allow(dead_code)]
pub struct ActiveNativeSurfacePossession {
    table: BaseCapabilityTable,
    cord: conduit_core::AcceptedResourceCord,
    claim: BaseOperationClaim,
    lease: Option<BaseOperationLease>,
}

#[allow(dead_code)]
impl ActiveNativeSurfacePossession {
    pub fn begin(
        provider: &NativeSurfaceProvider,
        plan: &Plan,
        active_play_id: ActivePlayId,
        renderer: &conduit_core::PlacementId,
    ) -> Result<Self, NativeSurfacePossessionError> {
        let mut connections = plan
            .fragments
            .iter()
            .flat_map(|fragment| &fragment.connections)
            .filter(|connection| {
                connection.sink_placement_id == *renderer && connection.resource.is_some()
            });
        let connection = connections.next().ok_or(InvalidPlan)?;
        if connections.next().is_some() {
            return Err(InvalidPlan);
        }
        let resource = connection.resource.as_ref().ok_or(InvalidPlan)?;
        let source = plan
            .fragments
            .iter()
            .flat_map(|fragment| &fragment.placements)
            .find(|placement| placement.placement_id == connection.source_placement_id)
            .ok_or(InvalidPlan)?;
        let sink = plan
            .fragments
            .iter()
            .flat_map(|fragment| &fragment.placements)
            .find(|placement| placement.placement_id == connection.sink_placement_id)
            .ok_or(InvalidPlan)?;
        let base = source.base.as_ref().ok_or(InvalidPlan)?;
        let mut grants = sink
            .authority
            .iter()
            .filter(|grant| grant.host_call_contract_id.as_str() == "conduit.host/present@1");
        let authority = grants.next().ok_or(InvalidPlan)?;
        if grants.next().is_some() {
            return Err(InvalidPlan);
        }
        let binding = &resource.source_binding;
        // All owned strings come from this finite set plus fixed literals.
        // Bound them before copying into the issuer, accepted Cord and claim.
        if [
            plan.plan_id.as_str(),
            active_play_id.as_str(),
            sink.host_id.as_str(),
            sink.boot_id.as_str(),
            sink.implementation_id.as_str(),
            base.provider_instance_id.as_str(),
            authority.grant_id.as_str(),
            authority.contract_id.as_str(),
            authority.host_call_contract_id.as_str(),
            authority.subject_kind.as_str(),
            authority.host_id.as_str(),
            authority.boot_id.as_str(),
            authority.capability_id.as_str(),
            connection.connection_id.as_str(),
            connection.source_placement_id.as_str(),
            connection.sink_placement_id.as_str(),
            connection.sink_port_id.as_str(),
            resource.contract.port_id.as_str(),
            resource.contract.class_id.as_str(),
            binding.pool_id.as_str(),
            binding.class_id.as_str(),
        ]
        .iter()
        .any(|identity| identity.len() > 512)
            || binding.protected.is_some()
            || binding.compute.is_some()
            || binding.content.is_some()
        {
            return Err(InvalidPlan);
        }
        if base.provider_instance_id != provider.entry.provider_instance_id
            || base.provider_generation != provider.entry.provider_generation
            || !provider
                .entry
                .resources
                .iter()
                .any(|pool| pool.pool_id == binding.pool_id)
        {
            return Err(InvalidPlan);
        }
        let generation = ResourceGenerationId(format!(
            "{}/generation/{}",
            base.provider_instance_id.as_str(),
            base.provider_generation
        ));
        let envelope = CapabilityEnvelopeId::from("conduitos/native-mask/present@1");
        let scope = BaseCapabilityScope {
            host_id: sink.host_id.clone(),
            boot_id: sink.boot_id.clone(),
            base_instance_id: base.provider_instance_id.clone(),
            base_provider_generation: base.provider_generation,
            plan_id: plan.plan_id.clone(),
            active_play_id: active_play_id.clone(),
            authority_grant_id: authority.grant_id.clone(),
            authority_contract_id: authority.contract_id.clone(),
            capability_id: authority.capability_id.clone(),
            implementation_id: sink.implementation_id.clone(),
            operation_contract_id: authority.host_call_contract_id.clone(),
            subject_kind: authority.subject_kind.clone(),
            resource_pool_id: resource.source_binding.pool_id.clone(),
            resource_generation_id: generation.clone(),
            envelope_id: envelope.clone(),
            maximum_parameter_bytes: 1,
            maximum_result_bytes: 1,
            maximum_work_units: 1,
            maximum_in_flight: 1,
            maximum_operations: 1,
        };
        let request = CapabilityIssueRequest {
            authority: BaseCapabilityAuthority {
                grant: conduit_core::AuthorityGrant {
                    grant_id: authority.grant_id.clone(),
                    contract_id: authority.contract_id.clone(),
                    host_call_contract_id: authority.host_call_contract_id.clone(),
                    subject_kind: authority.subject_kind.clone(),
                    host_id: authority.host_id.clone(),
                    boot_id: authority.boot_id.clone(),
                    capability_id: authority.capability_id.clone(),
                },
                base_instance_id: base.provider_instance_id.clone(),
                base_provider_generation: base.provider_generation,
                resource_pool_id: resource.source_binding.pool_id.clone(),
                resource_generation_id: generation.clone(),
                operation_contract_id: HostCallContractId::from("conduit.host/present@1"),
                envelope_id: envelope.clone(),
                maximum_parameter_bytes: 1,
                maximum_result_bytes: 1,
                maximum_work_units: 1,
                maximum_in_flight: 1,
                maximum_operations: 1,
            },
            scope: scope.clone(),
        };
        let mut table = BaseCapabilityTable::new(
            sink.host_id.clone(),
            sink.boot_id.clone(),
            base.provider_instance_id.clone(),
            base.provider_generation,
            provider.issuer_key,
            1,
        )
        .map_err(|_| ClaimRefused)?;
        let handle = table.issue(request).map_err(|_| ClaimRefused)?;
        let offered =
            OfferedResourceCord::new(plan.plan_id.clone(), active_play_id, connection, handle)
                .map_err(|_| ClaimRefused)?;
        let cord = offered
            .accept(&connection.sink_placement_id, &connection.sink_port_id)
            .map_err(|_| ClaimRefused)?;
        let claim = BaseOperationClaim {
            host_id: scope.host_id,
            boot_id: scope.boot_id,
            base_instance_id: scope.base_instance_id,
            base_provider_generation: scope.base_provider_generation,
            plan_id: scope.plan_id,
            active_play_id: scope.active_play_id,
            implementation_id: scope.implementation_id,
            operation_contract_id: scope.operation_contract_id,
            subject_kind: scope.subject_kind,
            resource_pool_id: scope.resource_pool_id,
            resource_generation_id: scope.resource_generation_id,
            envelope_id: scope.envelope_id,
            parameter_bytes: 1,
            work_units: 1,
        };
        Ok(Self {
            table,
            cord,
            claim,
            lease: None,
        })
    }

    pub fn authorize(&mut self) -> Result<(), NativeSurfacePossessionError> {
        self.lease = Some(
            self.cord
                .authorize(&mut self.table, &self.claim)
                .map_err(|_| ClaimRefused)?,
        );
        Ok(())
    }

    /// Borrow the exact claim only while this surface owns its operation lease.
    pub fn authorized_claim(&self) -> Option<&BaseOperationClaim> {
        self.lease.as_ref().map(|_| &self.claim)
    }

    pub fn complete_and_retire(
        mut self,
    ) -> Result<NativeSurfacePossessionReceipt, NativeSurfacePossessionError> {
        self.cord
            .complete(
                &mut self.table,
                self.lease.take().ok_or(RetirementRefused)?,
                1,
            )
            .map_err(|_| RetirementRefused)?;
        let inspection = self
            .cord
            .retire(&mut self.table, ResourcePortLifecycle::Play)
            .map_err(|_| RetirementRefused)?;
        let capability = self.table.inspections().next().ok_or(RetirementRefused)?;
        if capability.lifecycle != CapabilityLifecycle::Revoked {
            return Err(RetirementRefused);
        }
        Ok(NativeSurfacePossessionReceipt {
            connection_id: inspection.connection_id,
            resource_pool_id: inspection.binding.pool_id,
            provider_instance_id: capability.scope.base_instance_id.clone(),
            provider_generation: capability.scope.base_provider_generation,
            lifecycle: "revoked-at-play-end",
        })
    }
}
