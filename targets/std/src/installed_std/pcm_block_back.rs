//! Installed adapter for the same prepared PCM block Gear used by local Plans.
use super::back::{BackBudget, BackFactory, InstalledBack};
use crate::flow_activation::{pcm_block_factory, Pcm16BlockFactory};
use conduit_composite::KernelOperationFactory;
use conduit_core::PlannedGear;

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::PCM16_BLOCK_IMPLEMENTATION,
    budget,
    prepare,
};

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let budget = Pcm16BlockFactory.budget(placement)?;
    Ok(BackBudget {
        value_items: budget.value_items,
        value_bytes: budget.value_bytes,
        host_requests: usize::from(budget.host_requests),
        sign_items: budget.sign_items,
        maximum_value_bytes: budget.maximum_value_bytes,
    })
}

fn prepare(
    placement: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    Ok(InstalledBack::Pcm16Block(Box::new(
        pcm_block_factory::prepared(placement)?,
    )))
}
