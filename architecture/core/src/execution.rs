mod operation;
pub use operation::*;
mod protected;
pub use protected::*;

use alloc::vec::Vec;
use serde::{Deserialize, Serialize};

use crate::{
    ExecutionProfileId, ExecutionRegionId, HostBaseId, PlacementId, PlanFragment, ResourceBinding,
    RUNTIME_MEMORY_RESOURCE_CLASS, TIMER_RESOURCE_CLASS,
};

// Keep exact worker reservation metadata inline, as with HostCommand::Prepare.
// Boxing would add an allocation to PlanFragment admission; these metadata bytes
// remain separate from the worker runtime backing checked by the target.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExecutionScheduling {
    CooperativeBoundedStep,
    /// Independent bounded partitions. Cross-region Cords reserve outgoing
    /// staging at their source and ingress storage at their sink. An internal
    /// Cord is charged once; a cross-region Cord is charged at both endpoints.
    /// Targets must explicitly install this scheduling profile before Play.
    PartitionedBoundedStep {
        storage: ExecutionWorkerStorage,
    },
    /// Resumable protected service work under one finite logical-operation grant.
    /// Targets must explicitly support and revalidate the selected offer.
    ProtectedPreemptibleStep {
        policy: ProtectedEntryBudget,
        context: ExecutionContinuationStorage,
    },
}

/// Separate worker realization memory, additional to selected Back resources
/// and lane reservations. Its units cover stack, scratch and all remaining
/// worker backing; target installation must check the actual complete footprint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionWorkerStorage {
    pub binding: ResourceBinding,
    pub stack_bytes: u32,
    pub scratch_bytes: u32,
}
impl ExecutionScheduling {
    pub fn is_partitioned(&self) -> bool {
        matches!(self, Self::PartitionedBoundedStep { .. })
    }
    pub fn worker_storage(&self) -> Option<&ExecutionWorkerStorage> {
        match self {
            Self::CooperativeBoundedStep | Self::ProtectedPreemptibleStep { .. } => None,
            Self::PartitionedBoundedStep { storage } => Some(storage),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionRegion {
    pub region_id: ExecutionRegionId,
    pub admitted_placements: Vec<PlacementId>,
    pub execution_profile_id: ExecutionProfileId,
    pub scheduling: ExecutionScheduling,
    pub lane_count: u32,
    pub lane_resource: ResourceBinding,
    pub lane_base_id: HostBaseId,
    pub requirements: ExecutionRegionRequirements,
    pub preemption_required: bool,
    pub isolation_required: bool,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionRegionRequirements {
    pub runtime_memory_bytes: u32,
    pub timer_slots: u32,
    pub cord_item_capacity: u32,
    pub cord_byte_capacity: u32,
    pub mandatory_sign_items: u16,
    pub mandatory_sign_bytes: u32,
}

pub(crate) fn verify_execution_regions(fragment: &PlanFragment) -> bool {
    if fragment.execution_regions.is_empty() {
        return true;
    }
    let partitioned = fragment
        .execution_regions
        .iter()
        .any(|r| r.scheduling.is_partitioned());
    if partitioned
        && fragment
            .execution_regions
            .iter()
            .any(|r| !r.scheduling.is_partitioned() || r.lane_count != 1)
    {
        return false;
    }
    let mut region_ids = fragment
        .execution_regions
        .iter()
        .map(|r| &r.region_id)
        .collect::<Vec<_>>();
    region_ids.sort();
    if region_ids.windows(2).any(|pair| pair[0] == pair[1]) {
        return false;
    }
    let mut placement_ids = fragment
        .placements
        .iter()
        .map(|p| &p.placement_id)
        .collect::<Vec<_>>();
    placement_ids.sort();
    let mut admitted = Vec::new();
    for region in &fragment.execution_regions {
        if let ExecutionScheduling::ProtectedPreemptibleStep { policy, context } =
            &region.scheduling
        {
            if !policy.is_valid()
                || !context.is_valid()
                || region.lane_count != 1
                || !region.preemption_required
                || !region.isolation_required
            {
                return false;
            }
        }
        if let Some(storage) = region.scheduling.worker_storage() {
            let binding = &storage.binding;
            if storage.stack_bytes == 0
                || binding.pool_id.as_str().is_empty()
                || binding.class_id.as_str() != RUNTIME_MEMORY_RESOURCE_CLASS
                || binding.compute.is_some()
                || binding.protected.is_some()
                || binding.content.is_some()
                || storage
                    .stack_bytes
                    .checked_add(storage.scratch_bytes)
                    .is_none_or(|minimum| minimum > binding.units)
            {
                return false;
            }
        }
        if region.region_id.as_str().is_empty()
            || region.execution_profile_id.as_str().is_empty()
            || region.admitted_placements.is_empty()
            || region.lane_count == 0
            || region.lane_resource.units != region.lane_count
            || region.lane_resource.class_id.as_str() != "conduit.resource/execution-lane@1"
            || region.lane_base_id.as_str().is_empty()
        {
            return false;
        }
        let Some(compute) = &region.lane_resource.compute else {
            return false;
        };
        if compute.selected_lanes != region.lane_count
            || compute.architecture_base_id.as_str() != region.lane_base_id.as_str()
        {
            return false;
        }
        let resource_total = |class| {
            fragment
                .placements
                .iter()
                .filter(|p| region.admitted_placements.contains(&p.placement_id))
                .flat_map(|p| &p.resources)
                .filter(|r| r.class_id.as_str() == class)
                .try_fold(0u32, |total, r| total.checked_add(r.units))
        };
        let mut region_connections = fragment.connections.iter().filter(|connection| {
            let source = region
                .admitted_placements
                .contains(&connection.source_placement_id);
            let sink = region
                .admitted_placements
                .contains(&connection.sink_placement_id);
            if partitioned {
                source || sink
            } else {
                source && sink
            }
        });
        let cord_items = region_connections.clone().try_fold(0u32, |total, c| {
            total.checked_add(u32::from(c.item_capacity))
        });
        let cord_bytes =
            region_connections.try_fold(0u32, |total, c| total.checked_add(c.byte_capacity));
        if resource_total(RUNTIME_MEMORY_RESOURCE_CLASS)
            != Some(region.requirements.runtime_memory_bytes)
            || resource_total(TIMER_RESOURCE_CLASS) != Some(region.requirements.timer_slots)
            || cord_items != Some(region.requirements.cord_item_capacity)
            || cord_bytes != Some(region.requirements.cord_byte_capacity)
            || region.requirements.mandatory_sign_items
                != fragment.sign_storage_budget.item_capacity
            || region.requirements.mandatory_sign_bytes
                != fragment.sign_storage_budget.byte_capacity
        {
            return false;
        }
        if !region
            .admitted_placements
            .windows(2)
            .all(|pair| pair[0] < pair[1])
            || region
                .admitted_placements
                .iter()
                .any(|p| !placement_ids.contains(&p))
        {
            return false;
        }
        admitted.extend(region.admitted_placements.iter());
    }
    admitted.sort();
    if admitted.windows(2).any(|pair| pair[0] == pair[1]) || admitted != placement_ids {
        return false;
    }
    fragment.connections.iter().all(|connection| {
        let source = fragment.execution_regions.iter().position(|region| {
            region
                .admitted_placements
                .contains(&connection.source_placement_id)
        });
        let sink = fragment.execution_regions.iter().position(|region| {
            region
                .admitted_placements
                .contains(&connection.sink_placement_id)
        });
        source.is_some()
            && sink.is_some()
            && (source == sink
                || (partitioned
                    && connection.resource.is_none()
                    && connection.selected_line.is_none()
                    && connection.admitted_lines.is_empty()))
    })
}

/// Check the sealed worker activation order. Partitioned workers must install
/// and acknowledge startup in region order before any Step is dispatched.
/// Only the ordinary receiver-before-sender dependency of a local Value Cord
/// may cross workers. This never authorizes a resource or effect transfer.
pub fn region_startup_supported(fragment: &PlanFragment) -> bool {
    let owner = |id: &PlacementId| {
        fragment
            .execution_regions
            .iter()
            .position(|r| r.admitted_placements.contains(id))
    };
    fragment.startup_dependencies.iter().all(|dependency| {
        let sink = &dependency.prerequisite_placement_id;
        let source = &dependency.dependent_placement_id;
        let (Some(first), Some(second)) = (owner(sink), owner(source)) else {
            return false;
        };
        first == second
            || (first < second
                && fragment.execution_regions[first]
                    .scheduling
                    .is_partitioned()
                && fragment.execution_regions[second]
                    .scheduling
                    .is_partitioned()
                && fragment.connections.iter().any(|cord| {
                    &cord.sink_placement_id == sink
                        && &cord.source_placement_id == source
                        && cord.resource.is_none()
                        && cord.track == crate::ConnectionTrack::Payload
                        && cord.temporal == crate::PortTemporal::Value
                }))
    })
}

impl crate::PlannedGear {
    /// Structural eligibility for *initial* pinning of a unary presentation
    /// client. Never an authorization to move or execute the effect. The Host
    /// retains the Face slot, validates its installed Back and services the call.
    pub fn is_local_presentation_sink(&self) -> bool {
        let ([input], [call], [slot]) = (
            self.inputs.as_slice(),
            self.host_calls.as_slice(),
            self.resources.as_slice(),
        ) else {
            return false;
        };
        input.temporal == crate::PortTemporal::Value
            && input.direction == crate::PortDirection::Input
            && input.abnormal_kind.is_none()
            && self.outputs.is_empty()
            && self.authority.is_empty()
            && self.base.is_none()
            && self.pool_references.is_empty()
            && self.terminal_transductions.is_empty()
            && slot.class_id.as_str() == crate::FACE_RESOURCE_CLASS
            && slot.units == 1
            && slot.protected.is_none()
            && slot.compute.is_none()
            && slot.content.is_none()
            && call.contract_id.as_str() == crate::PRESENT_HOST_CALL_CONTRACT
            && call.maximum_in_flight == 1
            && call.target_kind.is_some()
            && call.maximum_input_bytes > 0
            && call.maximum_output_bytes == crate::MAX_FACE_COMPLETION_BYTES
    }
}
