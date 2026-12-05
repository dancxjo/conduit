//! Local bench Root policy: four pulse operations on this fresh Plan and Boot.
use conduit_core::*;
use conduit_pulse_capture::installation::*;
#[path = "kernel_authority_policy.rs"]
mod policy;
pub fn possession(
    identity: &PulseNativeIdentity,
    plan_id: &PlanId,
    active: &ActivePlayIdentity,
) -> (
    BaseCapabilityTable,
    BaseCapabilityHandle,
    BaseOperationClaim,
) {
    let mut rng = embassy_rp::clocks::RoscRng;
    let mut issuer_key = [0; 32];
    for chunk in issuer_key.as_chunks_mut::<8>().0 {
        chunk.copy_from_slice(&rng.next_u64().to_le_bytes());
    }
    policy::possession(identity, plan_id, active, issuer_key)
}
