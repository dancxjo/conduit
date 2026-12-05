//! Bootstrap exact BodyTime from a clock peer selected on the installed member.
use super::*;
use conduit_body::{
    BodyClockPeerAdmission, BodyClockSourcePolicy, BodyMembership, MembershipProofId,
};
use conduit_core::{BootId, HostId, MonotonicDuration};
use conduit_protected_line::{
    EndpointBinding, ProtectedSessionPolicy, Role, SessionBinding, SessionLimits,
};
use conduit_std_host::{
    body_clock_line::{establish_body_clock_tcp_session, BodyClockLine, ProtectedTcpFrameCarrier},
    PreparedMemberFragments, ThreadTimer,
};
use std::{
    io::Read,
    net::{SocketAddr, TcpStream},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    time::{Duration, Instant},
};

const MAXIMUM_SELECTION_BYTES: u64 = 64 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClockSelection {
    membership: BodyMembership,
    source_part: conduit_body::PartId,
    source_host: HostId,
    source_boot: BootId,
    membership_proof: MembershipProofId,
    policy_id: String,
    generation: u64,
    maximum_round_trip: MonotonicDuration,
    maximum_rate_error_ppm: u32,
    correlation_horizon: MonotonicDuration,
    transport_uncertainty: MonotonicDuration,
    scheduler_uncertainty: MonotonicDuration,
    address: SocketAddr,
    line_id: String,
    transport_binding: String,
    preshared_key: [u8; 32],
    timeout_millis: u32,
}

impl Drop for ClockSelection {
    fn drop(&mut self) {
        self.preshared_key.fill(0);
    }
}

fn read_selection(root: &Path) -> Result<ClockSelection, String> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(root.join("body/member-clock.json"))
        .map_err(|error| format!("open local member clock selection: {error}"))?;
    let metadata = file
        .metadata()
        .map_err(|_| "inspect member clock selection failed")?;
    if !metadata.is_file()
        || metadata.uid() != unsafe { libc::geteuid() }
        || metadata.mode() & 0o777 != 0o600
        || metadata.len() > MAXIMUM_SELECTION_BYTES
    {
        return Err("member clock selection requires a bounded private local file".into());
    }
    let mut bytes = Vec::new();
    let read = file
        .take(MAXIMUM_SELECTION_BYTES + 1)
        .read_to_end(&mut bytes);
    let result = if read.is_ok() && bytes.len() as u64 <= MAXIMUM_SELECTION_BYTES {
        serde_json::from_slice(&bytes).map_err(|_| "local member clock selection is malformed")
    } else {
        Err("local member clock selection exceeds its finite read scope")
    };
    bytes.fill(0);
    result.map_err(Into::into)
}

pub(super) fn prepare(
    host: &mut StdHost,
    root: &Path,
    wake: &Wake,
    plan: &BodyPlan,
    play: &BodyPlayIdentity,
    credential: &MembershipCredential,
    expiry: u64,
) -> Result<PreparedMemberFragments, String> {
    let actual = host.advertisement();
    let scope = conduit_body::PreparedBodyFragment::prepare_for_host(wake, plan, play, actual)
        .map_err(|_| "member clock requires the exact local fragment assignment")?;
    let selected = read_selection(root)?;
    if selected.address.port() == 0
        || selected.address.ip().is_unspecified()
        || selected.preshared_key == [0; 32]
        || !(1..=30_000).contains(&selected.timeout_millis)
        || plan.body_id != selected.membership.body_id
        || credential.body_id != plan.body_id
        || !selected.membership.parts.iter().any(|part| {
            part.part_id == credential.part_id
                && part.state == conduit_body::MembershipState::Admitted
                && part.current.as_ref().is_some_and(|member| {
                    member.host_id == actual.host_id
                        && member.boot_id == actual.boot_id
                        && member.offer_generation == actual.offer_generation
                })
        })
    {
        return Err("local clock selection does not admit the current installed member".into());
    }
    let policy = BodyClockSourcePolicy {
        body_id: plan.body_id.clone(),
        part_id: selected.source_part.clone(),
        membership_proof: selected.membership_proof.clone(),
        policy_id: selected.policy_id.clone(),
        minimum_generation: selected.generation,
        maximum_round_trip: selected.maximum_round_trip,
        maximum_local_rate_error_ppm: selected.maximum_rate_error_ppm,
        correlation_horizon: selected.correlation_horizon,
    };
    BodyClockPeerAdmission::prepare(
        &selected.membership,
        &plan.body_id,
        &selected.source_part,
        &selected.source_host,
        &selected.source_boot,
        &policy,
    )
    .map_err(|error| format!("local clock peer admission: {error:?}"))?;
    let binding = SessionBinding {
        initiator: EndpointBinding {
            host_id: actual.host_id.as_str().into(),
            boot_id: actual.boot_id.as_str().into(),
        },
        responder: EndpointBinding {
            host_id: selected.source_host.as_str().into(),
            boot_id: selected.source_boot.as_str().into(),
        },
        negotiation_id: plan.body_id.as_str().into(),
        line_session_id: selected.line_id.clone(),
        candidate_binding: selected.policy_id.clone(),
        transport_binding: selected.transport_binding.clone(),
    };
    let remaining = expiry
        .saturating_sub(crate::durable_host::current_time_millis()?)
        .min(u64::from(selected.timeout_millis));
    if remaining == 0 {
        return Err("member clock preparation authorization expired".into());
    }
    let timeout = Duration::from_millis(remaining);
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or("member clock deadline overflow")?;
    let mut tcp = TcpStream::connect_timeout(&selected.address, timeout)
        .map_err(|error| format!("connect selected member clock peer: {error}"))?;
    let left = u32::try_from(
        deadline
            .saturating_duration_since(Instant::now())
            .as_millis(),
    )
    .map_err(|_| "member clock handshake deadline invalid")?;
    let protected = ProtectedSessionPolicy {
        traffic: SessionLimits {
            maximum_payload_bytes: 4096,
            maximum_frames_per_direction: 2,
            maximum_bytes_per_direction: 8192,
        },
        maximum_simultaneous_sessions: 1,
        maximum_pending_frames_per_session: 1,
        handshake_work_units: 2,
        handshake_timeout_millis: left,
        idle_timeout_millis: selected.timeout_millis,
    }
    .validate()
    .map_err(|error| format!("member clock protection policy: {error:?}"))?;
    let mut session = establish_body_clock_tcp_session(
        &mut tcp,
        Role::Initiator,
        &binding,
        protected,
        selected.preshared_key,
    )
    .map_err(|error| format!("authenticate member clock peer: {error:?}"))?;
    let mut line = BodyClockLine::admit(
        &session,
        Role::Initiator,
        plan.body_id.clone(),
        actual.host_id.clone(),
        actual.boot_id.clone(),
        selected.source_host.clone(),
        selected.source_boot.clone(),
        selected.source_part.clone(),
        &selected.membership,
        &policy,
    )
    .map_err(|error| format!("admit member clock Line: {error:?}"))?;
    let mut carrier =
        ProtectedTcpFrameCarrier::new(tcp, deadline.saturating_duration_since(Instant::now()));
    let mut frame = vec![0; session.maximum_frame_bytes()];
    let admission = line
        .admit_fragment_carrier(
            scope,
            &selected.membership,
            &policy,
            &mut session,
            &mut ThreadTimer,
            &mut carrier,
            &mut frame,
            selected.generation,
            selected.transport_uncertainty,
            selected.scheduler_uncertainty,
        )
        .map_err(|error| format!("qualify member BodyTime: {error:?}"))?;
    if Instant::now() >= deadline {
        return Err("member clock preparation authorization expired".into());
    }
    host.prepare_member_fragments_with_local_body_time(wake, &admission, &mut ThreadTimer)
}
