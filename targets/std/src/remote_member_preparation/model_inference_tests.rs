//! Exercise the real middle two member kernels of one checked four-stage Plan.
use super::*;
use crate::{hosted_model_infer::prepare_linear_model, StdHostComposition, StdHostConfig};
use conduit_ai::model_infer_catalog::*;
use conduit_core::*;
use conduit_plan_lowering::lowering::RemoteCordDirection;
use conduit_planner::{PlacementChoice, PlacementChoices, PlanningOptions};
use conduit_plot::rust_binding::NativeRustBinding;
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};
use std::collections::BTreeMap;
#[path = "../../tests/common_model_infer/linear.rs"]
mod linear;

struct Clock;
impl TimerAdapter for Clock {
    fn wait(&mut self, _: std::time::Duration) {
        panic!("model work cannot sleep")
    }
}

fn planned() -> (Vec<StdHost>, Plan) {
    let source = include_str!("../../tests/fixtures/model-linear.conduit");
    let gear = source
        .lines()
        .find(|line| line.contains("model: model/infer"))
        .unwrap()
        .replace("identity: \"output\"", "identity: \"input\"");
    let source = format!("plot chain (\n >> inputs: NamedTensorBundle <= 262144B\n outputs: NamedTensorBundle <= 262144B >>\n) {{\n{}\n inputs >> a.inputs\n a.outputs >> b.inputs\n b.outputs >> c.inputs\n c.outputs >> d.inputs\n d.outputs >> outputs\n}}.\n", ["a","b","c","d"].map(|n| gear.replacen("model:", &format!("{n}:"),1)).join("\n"));
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    install_model_infer_catalog(&mut startup, &mut profile).unwrap();
    let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
    let plot = expand_canonical_plot_for_authoring(&checked, "chain", &profile).unwrap();
    let mut choices = BTreeMap::new();
    let mut hosts = vec![];
    for name in ["a", "b", "c", "d"] {
        let signature = configured_model_signature(&plot.expanded.gears[0].configuration).unwrap();
        let adapter = prepare_linear_model(
            linear::model(signature),
            linear::offer(),
            linear::runtime("linear"),
            linear::requirement(),
        )
        .unwrap();
        let host = StdHost::new_with_model_work(
            StdHostConfig {
                host_id: format!("model-{name}").into(),
                boot_id: format!("boot-{name}").into(),
                offer_generation: OfferGeneration(1),
            },
            StdHostComposition::minimal(),
            Box::new(adapter),
        )
        .unwrap();
        let ad = host.advertisement();
        choices.insert(
            GearId::from(format!("chain/{name}")),
            PlacementChoice {
                host_id: ad.host_id.clone(),
                capability_id: host
                    .model_work
                    .as_ref()
                    .unwrap()
                    .capability_offer()
                    .capability_id
                    .clone(),
            },
        );
        hosts.push(host);
    }
    let ads: Vec<_> = hosts.iter().map(|h| h.advertisement().clone()).collect();
    let base = BaseImplementationId::from("conduit.base/websocket-rfc6455@1");
    let mut lines = vec![];
    let mut candidates = BTreeMap::new();
    let maximum = 262144;
    for (i, (a, b)) in [("a", "b"), ("b", "c"), ("c", "d")].into_iter().enumerate() {
        let mut line = process_owned_line_offer_with_limits(
            &format!("line/{a}"),
            &format!("binding/{a}"),
            base.clone(),
            &format!("instance/{a}"),
            &ads[i],
            &ads[i + 1],
            LinkLimits {
                maximum_in_flight_items: 1,
                maximum_payload_bytes: maximum,
                maximum_buffered_bytes: maximum,
                maximum_frame_bytes: maximum + 8192,
            },
        );
        line.contract.scope = LineScope::LocalNetwork;
        line.contract.security = LineSecurity::PlaintextNetwork;
        candidates.insert(
            (
                GearId::from(format!("chain/{a}")),
                GearId::from(format!("chain/{b}")),
            ),
            vec![line.line_id.clone()],
        );
        lines.push(line);
    }
    let boundaries = [
        (PortDirection::Input, "inputs"),
        (PortDirection::Output, "outputs"),
    ]
    .into_iter()
    .map(|(direction, name)| {
        (
            conduit_planner::ForeBoundaryKey {
                direction,
                front_port_id: name.into(),
                track: ConnectionTrack::Payload,
            },
            conduit_planner::ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: maximum,
            },
        )
    })
    .collect();
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &plot,
        &ads,
        &PlacementChoices { by_gear: choices },
        &[BaseImplementationId::from("conduit.base/local@1"), base],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &candidates,
            connection_item_capacity: 1,
            connection_byte_capacity: maximum,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &lines,
        },
        &boundaries,
    )
    .unwrap();
    assert!(verify_plan(&plan));
    (hosts, plan)
}

fn member(host: &mut StdHost, plan: &Plan) -> CommittedMemberFragments {
    let fragment = plan
        .fragments
        .iter()
        .find(|f| f.host_id == host.advertisement().host_id)
        .unwrap();
    let part = host.prepare_remote_fragment(fragment).unwrap();
    CommittedMemberFragments {
        fragments: vec![part],
        memory: None,
        tcp_cords: None,
    }
}

fn endpoint(
    parts: &CommittedMemberFragments,
    direction: RemoteCordDirection,
) -> conduit_kernel::RemoteEndpointId {
    parts[0]
        .sessions()
        .iter()
        .find(|s| s.direction == direction)
        .unwrap()
        .endpoint
}

fn process(
    host: &mut StdHost,
    member: &mut CommittedMemberFragments,
) -> crate::RemoteValueTransfer {
    let play = member[0].identity().clone();
    let egress = endpoint(member, RemoteCordDirection::Egress);
    let control = RunControl::default();
    for _ in 0..32 {
        member
            .advance_member_kernel(host, &play, &mut Clock, &control)
            .unwrap();
        if let Some(value) = member[0].next_egress(egress).unwrap() {
            return value;
        }
    }
    panic!("no member result")
}

#[test]
fn two_model_members_compute_one_planned_cord_in_order() {
    let (mut hosts, plan) = planned();
    let polls = Arc::new(AtomicUsize::new(0));
    hosts[1].model_work = Some(Box::new(Deferred {
        inner: hosts[1].model_work.take().unwrap(),
        polls: polls.clone(),
        ready: Vec::with_capacity(262144),
    }));
    let mut left = member(&mut hosts[1], &plan);
    let mut right = member(&mut hosts[2], &plan);
    let input = linear::bundle(linear::input([2., 3.])).encode().unwrap();
    use crate::remote_cord_sessions::{activate_in_process, MemberCordEvent};
    use conduit_wire::SessionMessage as Message;
    let source = endpoint(&left, RemoteCordDirection::Egress);
    let target = endpoint(&right, RemoteCordDirection::Ingress);
    activate_in_process(
        left[0].sessions_mut().get_mut(source).unwrap(),
        right[0].sessions_mut().get_mut(target).unwrap(),
    )
    .unwrap();
    let ingress = endpoint(&left, RemoteCordDirection::Ingress);
    left[0].admit_ingress(ingress, 0, &input).unwrap();
    let first = process(&mut hosts[1], &mut left);
    assert_eq!(polls.load(Ordering::SeqCst), 2);
    let binding = left[0].sessions().get(source).unwrap().binding().clone();
    let sequence = first.sequence;
    let offered = binding.frame(Message::Offered {
        sequence,
        payload: &first.bytes,
    });
    left[0]
        .sessions_mut()
        .get_mut(source)
        .unwrap()
        .machine_mut()
        .admit_outbound(offered)
        .unwrap();
    right[0]
        .sessions_mut()
        .get_mut(target)
        .unwrap()
        .machine_mut()
        .admit_inbound(offered)
        .unwrap();
    assert_eq!(
        right[0]
            .apply_member_cord_frame(target, offered.message)
            .unwrap(),
        MemberCordEvent::Ingress(conduit_kernel::scheduler::RemoteIngressOutcome::Accepted {
            sequence
        })
    );
    for message in [
        Message::Accepted { sequence },
        Message::Delivered { sequence },
    ] {
        let ack = binding.frame(message);
        right[0]
            .sessions_mut()
            .get_mut(target)
            .unwrap()
            .machine_mut()
            .admit_outbound(ack)
            .unwrap();
        left[0]
            .sessions_mut()
            .get_mut(source)
            .unwrap()
            .machine_mut()
            .admit_inbound(ack)
            .unwrap();
        left[0].apply_member_cord_frame(source, message).unwrap();
    }
    assert!(left[0].next_egress(source).unwrap().is_none());
    let second = process(&mut hosts[2], &mut right);
    let result = conduit_data::NamedTensorBundle::decode(&second.bytes).unwrap();
    let conduit_data::TensorBacking::Inline(output) = &result.get()[0].value.backing else {
        panic!("inline")
    };
    assert_eq!(
        output.as_slice(),
        [11_f32.to_le_bytes(), 3_f32.to_le_bytes()].concat()
    );
    for (i, mut parts) in [(1, left), (2, right)] {
        hosts[i]
            .release_remote_fragment(parts.pop().unwrap())
            .unwrap();
        assert!(hosts[i].model_work.is_some());
    }
}

use crate::hosted_model_work::{HostedModelWorkAdapter, ModelWorkTerminal};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

// Keep the real selected result private for one additional scheduler turn.
struct Deferred {
    inner: Box<dyn HostedModelWorkAdapter>,
    polls: Arc<AtomicUsize>,
    ready: Vec<u8>,
}
impl HostedModelWorkAdapter for Deferred {
    fn capability_offer(&self) -> &CapabilityOffer {
        self.inner.capability_offer()
    }
    fn resource_offer(&self) -> &ResourceOffer {
        self.inner.resource_offer()
    }
    fn execute(&mut self, gear: &PlannedGear, bytes: &[u8], _: &mut Vec<u8>) -> ModelWorkTerminal {
        assert_eq!(
            self.inner.execute(gear, bytes, &mut self.ready),
            ModelWorkTerminal::Produced
        );
        ModelWorkTerminal::Pending
    }
    fn poll(&mut self, output: &mut Vec<u8>) -> ModelWorkTerminal {
        match self.polls.fetch_add(1, Ordering::SeqCst) {
            0 => ModelWorkTerminal::Pending,
            1 => {
                output.extend_from_slice(&self.ready);
                ModelWorkTerminal::Produced
            }
            _ => panic!("duplicate poll"),
        }
    }
    fn cancel(&mut self) {
        self.inner.cancel();
    }
}

struct Pending {
    inner: Box<dyn HostedModelWorkAdapter>,
    cancelled: Arc<AtomicUsize>,
    unloaded: Arc<AtomicUsize>,
}
impl HostedModelWorkAdapter for Pending {
    fn capability_offer(&self) -> &CapabilityOffer {
        self.inner.capability_offer()
    }
    fn resource_offer(&self) -> &ResourceOffer {
        self.inner.resource_offer()
    }
    fn execute(&mut self, _: &PlannedGear, _: &[u8], _: &mut Vec<u8>) -> ModelWorkTerminal {
        ModelWorkTerminal::Pending
    }
    fn poll(&mut self, _: &mut Vec<u8>) -> ModelWorkTerminal {
        panic!("cancelled work must not be polled")
    }
    fn cancel(&mut self) {
        self.cancelled.fetch_add(1, Ordering::SeqCst);
    }
    fn unload(&mut self) {
        self.unloaded.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn remote_cancel_revokes_pending_model_before_release() {
    let (mut hosts, plan) = planned();
    let host = &mut hosts[1];
    let cancelled = Arc::new(AtomicUsize::new(0));
    let unloaded = Arc::new(AtomicUsize::new(0));
    host.model_work = Some(Box::new(Pending {
        inner: host.model_work.take().unwrap(),
        cancelled: cancelled.clone(),
        unloaded: unloaded.clone(),
    }));
    let mut parts = member(host, &plan);
    let ingress = endpoint(&parts, RemoteCordDirection::Ingress);
    let egress = endpoint(&parts, RemoteCordDirection::Egress);
    let play = parts[0].identity().clone();
    let input = linear::bundle(linear::input([2., 3.])).encode().unwrap();
    parts[0].admit_ingress(ingress, 0, &input).unwrap();
    let control = RunControl::default();
    assert!((0..16).any(|_| parts
        .advance_member_kernel(host, &play, &mut Clock, &control)
        .unwrap()
        == MemberKernelTurn::HostWork));
    assert_eq!(cancelled.load(Ordering::SeqCst), 0);
    parts[0]
        .apply_member_cord_frame(ingress, conduit_wire::SessionMessage::Cancelled { code: 9 })
        .unwrap();
    assert_eq!(cancelled.load(Ordering::SeqCst), 1);
    assert_eq!(unloaded.load(Ordering::SeqCst), 1);
    assert_eq!(
        parts[0].next_egress(egress).unwrap_err(),
        "offer remote std value: Cancelled"
    );
    host.release_remote_fragment(parts.pop().unwrap()).unwrap();
    assert_eq!(cancelled.load(Ordering::SeqCst), 1);
    assert_eq!(unloaded.load(Ordering::SeqCst), 1);
}
