//! Convenience entrance to the canonical planner's explicit region selection.
use super::*;
use conduit_core::*;
use conduit_planner::execution_regions::{
    derive_partitioned_execution, seal_partitioned_execution, PartitionedRegionSelection,
    RegionProfile,
};

impl InitializedRegionService<'_> {
    /// Select explicit placement groups against this initialized service. The
    /// input must have been planned against its current advertised generation.
    /// This creates a new sealed Plan; prepare still checks current availability
    /// and operation owners and atomically commits every reservation.
    pub fn select_plan_regions(
        &self,
        plan: Plan,
        groups: Vec<Vec<PlacementId>>,
        scratch_bytes: u32,
    ) -> Result<Plan, String> {
        self.select_groups(plan, groups, scratch_bytes, None)
    }

    fn select_groups(
        &self,
        plan: Plan,
        groups: Vec<Vec<PlacementId>>,
        scratch_bytes: u32,
        profile: Option<RegionProfile>,
    ) -> Result<Plan, String> {
        let host = self.advertisement()?;
        let [fragment] = plan.fragments.as_slice() else {
            return Err("region selection requires one local fragment".into());
        };
        if fragment.host_id != host.host_id
            || fragment.boot_id != host.boot_id
            || fragment.offer_generation != host.offer_generation
        {
            return Err("region selection Plan is stale for this initialized Host".into());
        }
        if groups.len() > usize::from(self.config.lanes)
            || self
                .config
                .stack_bytes
                .checked_add(scratch_bytes)
                .is_none_or(|bytes| bytes > self.config.worker_memory_bytes)
        {
            return Err("region selection exceeds the initialized lane/storage profile".into());
        }
        let contract = self.provider.resources[0]
            .compute
            .as_ref()
            .ok_or("initialized worker lane contract is missing")?;
        let selections = groups
            .into_iter()
            .enumerate()
            .map(|(index, placements)| PartitionedRegionSelection {
                region_id: format!(
                    "{}/region/{index}",
                    self.provider.provider_instance_id.as_str()
                )
                .into(),
                placements,
                execution_profile_id: self.config.execution_profile_id(),
                lane_resource: ResourceBinding {
                    pool_id: self.provider.resources[0].pool_id.clone(),
                    class_id: self.provider.resources[0].class_id.clone(),
                    units: 1,
                    compute: Some(ComputeReservation {
                        selected_lanes: 1,
                        service_guarantee: contract.service_guarantee,
                        architecture_base_id: contract.architecture_base_id.clone(),
                        architecture_base_kind: contract.architecture_base_kind,
                        topology_group_id: None,
                        performance_class: None,
                        nominal_clock_hz: None,
                    }),
                    protected: None,
                    content: None,
                },
                lane_base_id: self.provider.base_id.clone(),
                worker_storage: ExecutionWorkerStorage {
                    binding: ResourceBinding {
                        pool_id: self.provider.resources[1].pool_id.clone(),
                        class_id: self.provider.resources[1].class_id.clone(),
                        units: self.config.worker_memory_bytes,
                        compute: None,
                        protected: None,
                        content: None,
                    },
                    stack_bytes: self.config.stack_bytes,
                    scratch_bytes,
                },
            })
            .collect();
        if let Some(profile) = profile {
            derive_partitioned_execution(plan, selections, profile)
        } else {
            seal_partitioned_execution(plan, selections)
        }
        .map_err(|error| format!("region planning: {error:?}"))
    }
}

impl InitializedRegionService<'_> {
    /// Prepare a local pure Value Plan on this service's exact initialized
    /// lanes. The caller supplies neither worker identities nor a partition.
    /// Refusal does not fall back to another realization or start a Play.
    pub fn prepare_pure_regions(
        &mut self,
        plan: Plan,
        scratch_bytes: u32,
        registry: &conduit_composite::KernelOperationRegistry,
    ) -> Result<(), String> {
        let selected = self.select_local_regions(plan, scratch_bytes, false)?;
        self.prepare(selected, registry)
    }

    pub(in super::super) fn select_local_regions(
        &self,
        plan: Plan,
        scratch_bytes: u32,
        present: bool,
    ) -> Result<Plan, String> {
        self.advertisement()?;
        if self.prepared_plan().is_some() {
            return Err("region service already owns a prepared Plan".into());
        }
        let limits = self.region_limits();
        let [fragment] = plan.fragments.as_slice() else {
            return Err("region selection requires one local fragment".into());
        };
        // Bound partition scratch before constructing adjacency or groups.
        if fragment.placements.len() > limits.maximum_nodes
            || fragment.startup_order.len() > limits.maximum_nodes
            || fragment.connections.len() > limits.maximum_cords
        {
            return Err("region graph exceeds initialized worker tables".into());
        }
        let profile = if present {
            RegionProfile::SerializedPresentation
        } else {
            RegionProfile::PureValues
        };
        self.select_groups(
            plan,
            vec![Vec::new(); limits.maximum_regions],
            scratch_bytes,
            Some(profile),
        )
    }
}
