//! Immutable owner custody. No deserialization, mutable view or construction
//! from identities. Member indices address this verified envelope directly.
use super::{PlannedSharedPool, SharedPoolId};
use crate::Plan;

pub struct PreparedPoolEnvelope {
    plan: Plan,
    fragment: usize,
    pool: usize,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum PoolEnvelopeRefusal {
    InvalidPlan,
    FragmentOutsidePlan,
    PoolMissing,
    PoolIdentityAmbiguous,
}

impl PreparedPoolEnvelope {
    pub fn admit(
        plan: &Plan,
        fragment: usize,
        id: &SharedPoolId,
    ) -> Result<Self, PoolEnvelopeRefusal> {
        use PoolEnvelopeRefusal as R;
        if !crate::verify_plan(plan) {
            return Err(R::InvalidPlan);
        }
        let pools = &plan
            .fragments
            .get(fragment)
            .ok_or(R::FragmentOutsidePlan)?
            .shared_pools;
        let mut matching = pools
            .iter()
            .enumerate()
            .filter(|(_, pool)| &pool.pool_id == id);
        let (pool, _) = matching.next().ok_or(R::PoolMissing)?;
        if matching.next().is_some() {
            return Err(R::PoolIdentityAmbiguous);
        }
        Ok(Self {
            plan: plan.clone(),
            fragment,
            pool,
        })
    }
    pub fn plan(&self) -> &Plan {
        &self.plan
    }
    pub fn fragment_index(&self) -> usize {
        self.fragment
    }
    pub fn pool(&self) -> &PlannedSharedPool {
        &self.plan.fragments[self.fragment].shared_pools[self.pool]
    }
    pub fn matches(&self, plan: &Plan, fragment: usize, id: &SharedPoolId) -> bool {
        core::ptr::eq(plan, self.plan()) && fragment == self.fragment && id == &self.pool().pool_id
    }
}
