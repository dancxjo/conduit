//! Directional Line offers are fixture contracts. The test relay carries
//! actual Conduit frames but does not implement production Line protection.
use super::*;
use conduit_std_host::{pool_member_sessions::PoolMemberSessions, AdmittedLocalModelPoolMember};
use conduit_wire::{decode_session_frame, encode_session_frame_into, SessionMessage};
use std::collections::BTreeMap;

pub(super) fn plan(
    plot: &conduit_plot::ExpandedCanonicalPlot,
    hosts: &[HostAdvertisement; 3],
) -> Plan {
    use conduit_planner::*;
    let base = BaseImplementationId::from("conduit.base/test-line@1");
    let mut lines = Vec::new();
    for (i, worker) in hosts[1..].iter().enumerate() {
        for (label, source, sink) in [
            ("request", &hosts[0], worker),
            ("result", worker, &hosts[0]),
        ] {
            let mut line = process_owned_line_offer(
                &format!("line/{label}/{i}"),
                &format!("binding/{label}/{i}"),
                base.clone(),
                &format!("base/{label}/{i}"),
                source,
                sink,
                1,
                262_144,
            );
            line.contract.scope = LineScope::LocalNetwork;
            line.contract.security = LineSecurity::AuthenticatedEncrypted;
            lines.push(line);
        }
    }
    let mut requirements = fixture::requirement();
    let pool_id = &plot.shared_pools[0].pool_id;
    let requirement = requirements.get_mut(pool_id).unwrap();
    requirement.member_sessions_required = true;
    requirement.member_limits.queue_byte_capacity = 4096;
    plan_expanded_canonical_with_shared_pool_policies(
        plot,
        hosts,
        &default_expanded_placements(plot, hosts).unwrap(),
        &[BaseImplementationId::from("conduit.base/local@1"), base],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 4096,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &lines,
        },
        &requirements,
        &[SharedPoolPolicySelection {
            pool_id,
            policy: SharedPoolSelectionPolicy::MinimumPredictedCompletionThenCapacity,
        }],
    )
    .unwrap()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Assignment {
    pub selection: PoolSelectionEvidence,
    pub demand: LocalModelPoolDemand,
}

fn consumer(plan: &Plan) -> &PlacementId {
    &plan.fragments[0].shared_pools[0].consumers[0]
}

fn prepare(
    host: &mut StdHost,
    plan: &Plan,
    assignment: &Assignment,
) -> AdmittedLocalModelPoolMember {
    assert!(verify_plan(plan));
    let member = host
        .prepare_local_model_pool_member_for_bound_request(
            plan,
            assignment.selection.clone(),
            consumer(plan),
            &assignment.demand,
        )
        .unwrap();
    assert!(!member.operation_started());
    member
}

type Frames = [Vec<u8>; 2];
fn send(sessions: &mut PoolMemberSessions, hello: bool) -> Frames {
    let mut ports = sessions.iter_mut();
    let frames = std::array::from_fn(|_| {
        let session = ports.next().unwrap();
        let binding = session.binding().clone();
        let frame = if hello {
            binding.hello_frame()
        } else {
            binding.frame(SessionMessage::Ready)
        };
        let max = binding.attachment.limits.maximum_frame_bytes;
        let mut bytes = vec![0; max as usize];
        let n =
            encode_session_frame_into(frame, &mut bytes, binding.limits.maximum_payload_bytes, max)
                .unwrap();
        session.machine_mut().admit_outbound(frame).unwrap();
        bytes.truncate(n);
        bytes
    });
    assert!(ports.next().is_none());
    frames
}

fn accept(sessions: &mut PoolMemberSessions, frames: &Frames, hello: bool) {
    for (session, bytes) in sessions.iter_mut().zip(frames) {
        let binding = session.binding();
        let frame = decode_session_frame(
            bytes,
            binding.limits.maximum_payload_bytes,
            binding.attachment.limits.maximum_frame_bytes,
        )
        .unwrap();
        assert!(matches!(
            (hello, frame.message),
            (true, SessionMessage::Hello(_)) | (false, SessionMessage::Ready)
        ));
        session.machine_mut().admit_inbound(frame).unwrap();
        assert_eq!(session.machine().is_active(), !hello);
    }
}

pub(super) fn worker(host: &mut StdHost, expected: &PoolRealizationEnvelope) {
    let (plan, assignment): (Plan, Assignment) = receive();
    assert!(verify_plan(&plan));
    let pool = &plan.fragments[0].shared_pools[0];
    assert_eq!(
        &pool.realization_envelope[usize::from(assignment.selection.selected_realization.unwrap())],
        expected
    );
    let observe = |host: &StdHost, phase: &str| {
        let ad = host.advertisement();
        let ids = (0..expected.resources.len())
            .map(|i| sign(ad, &format!("{phase}/{i}")))
            .collect::<Vec<_>>();
        host.observe_local_model_pool_realization(expected, sign(ad, phase), &ids)
            .unwrap()
            .resources
    };
    let before = observe(host, "before");
    let mut member = prepare(host, &plan, &assignment);
    let held = observe(host, "held");
    assert!(!held.is_empty());
    assert_eq!(held.len(), expected.resources.len());
    for ((prior, during), binding) in before.iter().zip(&held).zip(&expected.resources) {
        assert_eq!(
            during.unreserved_units + binding.units,
            prior.unreserved_units
        );
        assert_eq!(prior.utilized_units + binding.units, during.utilized_units);
    }
    for hello in [true, false] {
        let incoming: Frames = receive();
        emit(&send(member.sessions_mut(), hello));
        accept(member.sessions_mut(), &incoming, hello);
    }
    assert!(!member.operation_started());
    exchange::worker(host, &mut member);
    host.release_local_model_pool_member(member).unwrap();
    let after = observe(host, "released");
    assert_eq!(before.len(), after.len());
    for (prior, released) in before.iter().zip(after) {
        assert_eq!(prior.unreserved_units, released.unreserved_units);
        assert_eq!(prior.utilized_units, released.utilized_units);
    }
    emit(&host.advertisement().host_id);
}

pub(super) fn handshake(
    plan: &Plan,
    hosts: &[HostAdvertisement; 3],
    assignments: &[Assignment],
    mut workers: Option<&mut [StdHost; 2]>,
    trigger: impl FnOnce(),
) {
    assert_eq!(assignments.len(), 2);
    let mut consumers = assignments
        .iter()
        .map(|a| {
            PoolMemberSessions::prepare_consumer(
                plan,
                a.selection.clone(),
                consumer(plan),
                &hosts[0],
            )
            .unwrap()
        })
        .collect::<Vec<_>>();
    let mut members = Vec::new();
    for (i, a) in assignments.iter().enumerate() {
        if let Some(pair) = workers.as_mut() {
            members.push(prepare(&mut pair[i], plan, a));
        } else {
            emit(&(plan, a));
        }
    }
    for hello in [true, false] {
        let outgoing = consumers
            .iter_mut()
            .map(|s| send(s, hello))
            .collect::<Vec<_>>();
        if workers.is_none() {
            for frames in &outgoing {
                emit(frames);
            }
        }
        for (i, consumer) in consumers.iter_mut().enumerate() {
            let incoming: Frames = if workers.is_some() {
                let sessions = members[i].sessions_mut();
                let frames = send(sessions, hello);
                accept(sessions, &outgoing[i], hello);
                frames
            } else {
                receive()
            };
            accept(consumer, &incoming, hello);
        }
    }
    trigger();
    exchange::run(&mut consumers, &mut members, workers.as_deref_mut());
    if let Some(pair) = workers {
        for (host, member) in pair.iter_mut().zip(members) {
            host.release_local_model_pool_member(member).unwrap();
        }
    } else {
        for host in &hosts[1..] {
            assert_eq!(receive::<HostId>(), host.host_id);
        }
    }
    println!("workers=2 active_directional_sessions=4 reservations_released=2");
}
