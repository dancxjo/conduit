use super::*;
use core::mem::size_of;

#[test]
fn selected_pool_session_backing_is_allocation_free_and_matches_retained_bindings() {
    let (plan, mut selection, consumer) = exact_plan();
    selection.observation_sign_ids.reserve(3);
    let probe = crate::allocation_probe::begin();
    let owned = PoolMemberSessions::retained_backing_bytes(&plan, &selection, &consumer).unwrap();
    assert_eq!(probe.finish(), 0);

    let member =
        PoolMemberSessions::prepare(&plan, selection, &consumer, &HostId::from("host/worker"))
            .unwrap();
    let mut actual = member.sessions.capacity() * size_of::<PoolMemberSession>();
    let selection = member.selection();
    for capacity in [
        selection.plan_id.0.capacity(),
        selection.pool_id.retained_backing_bytes(),
        selection.operation_id.retained_backing_bytes(),
        selection.sign_id.0.capacity(),
        selection.observation_sign_ids.capacity() * size_of::<SignId>(),
    ] {
        actual += capacity;
    }
    for sign in &selection.observation_sign_ids {
        actual += sign.0.capacity();
    }
    for session in member.iter() {
        let probe = crate::allocation_probe::begin();
        let copies = (
            session.binding.clone(),
            session.machine.clone(),
            session.port_id.clone(),
        );
        actual += probe.finish_bytes();
        assert_eq!(copies.0.identity(), copies.1.binding().identity());
    }
    assert_eq!(owned, actual);

    let mut stale = selection.clone();
    stale.plan_id = PlanId::from("plan/elsewhere");
    assert!(PoolMemberSessions::retained_backing_bytes(&plan, &stale, &consumer).is_err());
}
