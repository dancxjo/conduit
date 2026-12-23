//! Reuse installed local collection Backs inside a prepared composite.
use super::{
    back::{BackBudget, InstalledBack},
    catalog,
};
use conduit_composite::{KernelOperationBudget, KernelOperationFactory, KernelOperationRegistry};
use conduit_core::{ImplementationId, PlannedGear};
use conduit_kernel::{scheduler::StepBack, HostedValueStore};
use conduit_plan_lowering::lowering::FIXED_KERNEL_STORAGE_PORTS_PER_NODE;
use conduit_std_offers::{
    CURRENT_SAMPLE_FINITE_IMPLEMENTATION, FLOW_COALESCE_FINITE_IMPLEMENTATION,
    FLOW_SINGLETON_IMPLEMENTATION, FLOW_TRAVERSE_IMPLEMENTATION, FLOW_ZIP_EXACT_EXECUTION_PROFILE,
    FLOW_ZIP_IMPLEMENTATION,
};

/// Install the bounded collection operations that need no external Host Call.
pub fn install_local_collection_operations(
    registry: &mut KernelOperationRegistry,
) -> Result<(), String> {
    for id in [
        FLOW_TRAVERSE_IMPLEMENTATION,
        FLOW_SINGLETON_IMPLEMENTATION,
        FLOW_COALESCE_FINITE_IMPLEMENTATION,
        CURRENT_SAMPLE_FINITE_IMPLEMENTATION,
        FLOW_ZIP_IMPLEMENTATION,
    ] {
        registry.install(LocalCollectionOperation(id.into()))?;
    }
    Ok(())
}

struct LocalCollectionOperation(ImplementationId);

impl LocalCollectionOperation {
    fn factory(&self, gear: &PlannedGear) -> Result<&'static super::back::BackFactory, String> {
        if gear.implementation_id != self.0
            || (self.0.as_str() == FLOW_ZIP_IMPLEMENTATION
                && gear.execution_profile_id.as_str() != FLOW_ZIP_EXACT_EXECUTION_PROFILE)
        {
            return Err("local collection operation differs from its selected profile".into());
        }
        catalog::factory(&self.0)
            .ok_or_else(|| "local collection operation is not installed".into())
    }
}

impl KernelOperationFactory for LocalCollectionOperation {
    fn implementation_id(&self) -> &ImplementationId {
        &self.0
    }

    fn budget(&self, gear: &PlannedGear) -> Result<KernelOperationBudget, String> {
        let BackBudget {
            value_items,
            value_bytes,
            maximum_value_bytes,
            host_requests,
            sign_items,
        } = (self.factory(gear)?.budget)(gear)?;
        if host_requests != 0 {
            return Err("local collection operation requested an external Host Call".into());
        }
        Ok(KernelOperationBudget {
            value_items,
            value_bytes,
            maximum_value_bytes,
            host_requests: 0,
            sign_items,
        })
    }

    fn prepare(
        &self,
        gear: &PlannedGear,
        values: &mut HostedValueStore,
    ) -> Result<Box<dyn StepBack<FIXED_KERNEL_STORAGE_PORTS_PER_NODE> + Send>, String> {
        match (self.factory(gear)?.prepare)(gear, values)? {
            InstalledBack::FlowTraverse(back) => Ok(back),
            InstalledBack::FlowSingleton(back) => Ok(back),
            InstalledBack::CurrentSample(back) => Ok(Box::new(back)),
            InstalledBack::FlowCoalesceLatest(back) => Ok(Box::new(back)),
            InstalledBack::FlowZipExact(back) => Ok(Box::new(back)),
            _ => Err("installed operation is outside the local collection profile".into()),
        }
    }
}
