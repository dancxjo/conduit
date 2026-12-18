//! Retained backing for the selected pool endpoint machines and identities.
use super::*;
use conduit_core::PoolSelectionDisposition;
use core::mem::size_of;

impl PoolMemberSessions {
    /// Borrow the selected route to count retained binding, machine and
    /// selection storage. Verification scratch and transport buffers are
    /// separate. This does not select a realization or grant a Line.
    pub fn retained_backing_bytes(
        plan: &Plan,
        selection: &PoolSelectionEvidence,
        consumer: &PlacementId,
    ) -> Result<usize, String> {
        if selection.plan_id != plan.plan_id
            || selection.disposition != PoolSelectionDisposition::Selected
        {
            return Err("pool session backing requires a selected operation on this Plan".into());
        }
        let pool = plan
            .fragments
            .first()
            .and_then(|part| {
                part.shared_pools
                    .iter()
                    .find(|pool| pool.pool_id == selection.pool_id)
            })
            .ok_or("selected pool missing from the Plan")?;
        let inputs = pool.member_front.inputs();
        let outputs = pool.member_front.outputs();
        let count = inputs
            .len()
            .checked_add(outputs.len())
            .ok_or("pool port count overflow")?;
        if count == 0 || count > MAXIMUM_POOL_MEMBER_SESSIONS {
            return Err("pool member front exceeds the finite std session bound".into());
        }
        let mut total = count * size_of::<PoolMemberSession>();
        let overflow = "pool session backing overflow";
        let mut add = |bytes| -> Result<(), String> {
            total = total.checked_add(bytes).ok_or(overflow)?;
            Ok(())
        };
        add(selection.plan_id.0.capacity())?;
        add(selection.pool_id.retained_backing_bytes())?;
        add(selection.operation_id.retained_backing_bytes())?;
        add(selection.sign_id.0.capacity())?;
        add(selection
            .observation_sign_ids
            .capacity()
            .checked_mul(size_of::<conduit_core::SignId>())
            .ok_or(overflow)?)?;
        for sign in &selection.observation_sign_ids {
            add(sign.0.capacity())?;
        }
        for (direction, ports) in [
            (PoolMemberSessionDirection::Input, inputs),
            (PoolMemberSessionDirection::Output, outputs),
        ] {
            for port in ports {
                let owned = SessionBinding::selected_pool_owned_backing_bytes(
                    plan,
                    selection,
                    consumer,
                    direction,
                    &port.port_id,
                )
                .map_err(|error| format!("pool session binding backing: {error:?}"))?;
                // The endpoint descriptor and verifier each own one binding.
                add(owned.checked_mul(2).ok_or(overflow)?)?;
                add(port.port_id.as_str().len())?;
            }
        }
        Ok(total)
    }
}
