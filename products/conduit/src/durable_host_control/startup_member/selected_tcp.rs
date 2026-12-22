//! Select protected TCP from the member's installed configuration and exact Plan.
use super::*;
use conduit_core::{AdmittedLine, LineSecurity};
use conduit_kernel::RemoteEndpointId;
use conduit_plan_lowering::lowering::RemoteCordDirection;
use conduit_protected_line::{ProtectedSessionPolicy, SessionLimits};
use conduit_std_host::{
    body_clock_line::ProtectedTcpFrameCarrier,
    remote_cord_sessions::{member::PreparedMemberCord, MEMBER_PROTECTED_TCP_BASE},
    PreparedMemberFragments, SelectedMemberTcpConnection,
};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    net::{IpAddr, SocketAddr, TcpListener, TcpStream},
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    time::{Duration, Instant},
};

const MAXIMUM_SELECTION_BYTES: u64 = 16 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    line: AdmittedLine,
    source_ip: IpAddr,
    sink: SocketAddr,
    preshared_key: [u8; 32],
    timeout_millis: u32,
    maximum_payload_bytes: u32,
    maximum_frames_per_direction: u64,
    maximum_bytes_per_direction: u64,
}

impl Drop for Selection {
    fn drop(&mut self) {
        self.preshared_key.fill(0);
    }
}

struct ArmedListener {
    listener: TcpListener,
    scope: [u8; 32],
    deadline: Instant,
}

/// Socket custody for one prepared participant, used only after the caller
/// has established the exact participant and current authorization.
#[derive(Default)]
pub(crate) struct SelectedTcpCords {
    armed: Option<ArmedListener>,
}

pub(crate) struct TcpPreparation<'a> {
    pub(crate) root: &'a Path,
    pub(crate) wake: &'a Wake,
    pub(crate) plan: &'a BodyPlan,
    pub(crate) play: &'a BodyPlayIdentity,
    pub(crate) expires_at_millis: u64,
}

impl MemberRun {
    pub(super) fn prepare_selected_tcp_cord(
        &mut self,
        host: &StdHost,
        root: &Path,
        request: &FragmentCordRequest,
        arm_only: bool,
    ) -> Result<(), String> {
        let Authentication::Authenticated(authenticated) = &self.authentication else {
            return Err("startup original owner is not authenticated".into());
        };
        authentication::validate_current(
            &self.session,
            authenticated,
            host.advertisement(),
            root,
            &mut self.checked_image,
        )?;
        if self.active_fragments.is_some() {
            return Err("member Cord requires the original uncommitted preparation".into());
        }
        let (wake, plan, play) = self.scope.as_ref().ok_or("startup scope is absent")?;
        let ticket = self
            .fragments
            .as_mut()
            .ok_or("startup fragment preparation is absent")?;
        self.selected_tcp_cords.prepare(
            host,
            ticket,
            TcpPreparation {
                root,
                wake,
                plan,
                play,
                expires_at_millis: authenticated.federation.expires_at_millis,
            },
            request,
            arm_only,
        )
    }
}

impl SelectedTcpCords {
    pub(crate) fn prepare(
        &mut self,
        host: &StdHost,
        ticket: &mut PreparedMemberFragments,
        scope: TcpPreparation<'_>,
        request: &FragmentCordRequest,
        arm_only: bool,
    ) -> Result<(), String> {
        let TcpPreparation {
            root,
            wake,
            plan,
            play,
            expires_at_millis,
        } = scope;
        let receipt = ticket.receipt();
        let current = host.advertisement();
        if &receipt.global_play != play
            || receipt.host_id != current.host_id
            || receipt.boot_id != current.boot_id
            || receipt.offer_generation != current.offer_generation
        {
            return Err(
                "selected TCP preparation differs from the current Host or Body Play".into(),
            );
        }
        let source_is_local = ticket.receipt().fragments.contains(&request.source);
        let sink_is_local = ticket.receipt().fragments.contains(&request.sink);
        let (local_receipt, direction) = match (source_is_local, sink_is_local) {
            (true, false) => (&request.source, RemoteCordDirection::Egress),
            (false, true) => (&request.sink, RemoteCordDirection::Ingress),
            _ => {
                return Err("selected TCP Cord requires exactly one original local endpoint".into())
            }
        };
        let fragment = ticket
            .fragment(&local_receipt.fragment_id)
            .ok_or("local TCP fragment is absent")?;
        let session = fragment
            .sessions()
            .iter()
            .find(|session| {
                session.direction == direction
                    && session.binding().connection_id == request.connection
            })
            .ok_or("local TCP session is absent")?;
        let endpoint = session.endpoint;
        if ticket.tcp_endpoint_is_retained(&local_receipt.fragment_id, endpoint) {
            return Err("the original member TCP Cord is already retained".into());
        }
        let line = selected_line(plan, request)?;
        if line.binding.binding_id != session.binding().attachment.link_binding_id {
            return Err("selected TCP binding differs from the original member session".into());
        }
        let selection = Selection::load(root, line)?;
        let cord = PreparedMemberCord::prepare_from_receipts(
            wake,
            plan,
            play,
            &request.source,
            &request.sink,
            &request.connection,
            selection.transport_binding(),
        )
        .map_err(|error| format!("prepare exact member TCP scope: {error:?}"))?;
        let remaining =
            expires_at_millis.saturating_sub(crate::durable_host::current_time_millis()?);
        let timeout_millis = u32::try_from(remaining.min(u64::from(selection.timeout_millis)))
            .map_err(|_| "member TCP deadline is invalid")?;
        if timeout_millis == 0 {
            return Err("member TCP preparation authorization expired".into());
        }
        let policy = selection.policy(timeout_millis)?;
        cord.workspace_layout(policy.traffic)
            .map_err(|error| format!("member TCP bounds: {error:?}"))?;
        let deadline = Instant::now()
            .checked_add(Duration::from_millis(u64::from(timeout_millis)))
            .ok_or("member TCP preparation deadline overflow")?;
        let scope = selection.arming_scope(request)?;
        if arm_only {
            if direction != RemoteCordDirection::Ingress || self.armed.is_some() {
                return Err("member TCP arming requires one original unarmed sink".into());
            }
            let listener = bind_selected(selection.sink)?;
            self.armed = Some(ArmedListener {
                listener,
                scope,
                deadline,
            });
            return Ok(());
        }
        let (listener, deadline) = match direction {
            RemoteCordDirection::Egress => (None, deadline),
            RemoteCordDirection::Ingress => {
                if self.armed.as_ref().is_none_or(|armed| armed.scope != scope) {
                    return Err("member TCP sink was not armed against this exact scope".into());
                }
                let armed = self.armed.take().expect("validated member TCP listener");
                (Some(armed.listener), deadline.min(armed.deadline))
            }
        };
        let selected_connection =
            selection.connect(endpoint, direction, policy, listener, deadline)?;
        host.retain_member_tcp_cord(
            ticket,
            &local_receipt.fragment_id,
            cord,
            selected_connection,
        )
    }
}

fn selected_line<'a>(
    plan: &'a BodyPlan,
    request: &FragmentCordRequest,
) -> Result<&'a AdmittedLine, String> {
    let mut lines = plan
        .plots
        .iter()
        .map(|plot| &plot.plan)
        .chain(
            plan.mask_topologies
                .iter()
                .flat_map(|topology| &topology.chains)
                .map(|chain| &chain.plan),
        )
        .flat_map(|plot| &plot.fragments)
        .filter(|fragment| {
            fragment.fragment_id == request.source.fragment_id
                && fragment.plan_id == request.source.play.plan_id
        })
        .flat_map(|fragment| &fragment.connections)
        .filter(|connection| connection.connection_id == request.connection)
        .filter_map(|connection| connection.selected_line.as_ref());
    let line = lines
        .next()
        .ok_or("planned TCP Cord has no selected Line")?;
    if lines.next().is_some()
        || line.binding.base.as_str() != MEMBER_PROTECTED_TCP_BASE
        || line.contract.security != LineSecurity::AuthenticatedEncrypted
    {
        return Err("member Cord requires one exact protected TCP Line".into());
    }
    Ok(line)
}

impl Selection {
    fn load(root: &Path, line: &AdmittedLine) -> Result<Self, String> {
        let name = format!(
            "{:x}",
            Sha256::digest(line.binding.binding_id.as_str().as_bytes())
        );
        let path = root.join("body/member-cords").join(format!("{name}.json"));
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(path)
            .map_err(|error| format!("open local member TCP selection: {error}"))?;
        let metadata = file
            .metadata()
            .map_err(|error| format!("inspect local TCP selection: {error}"))?;
        if !metadata.is_file()
            || metadata.uid() != unsafe { libc::geteuid() }
            || metadata.mode() & 0o777 != 0o600
            || metadata.len() > MAXIMUM_SELECTION_BYTES
        {
            return Err("member TCP selection requires a bounded private local file".into());
        }
        let mut bytes = Vec::new();
        let read = file
            .take(MAXIMUM_SELECTION_BYTES + 1)
            .read_to_end(&mut bytes);
        let decoded = if read.is_ok() && bytes.len() as u64 <= MAXIMUM_SELECTION_BYTES {
            serde_json::from_slice::<Self>(&bytes)
                .map_err(|_| "local member TCP selection is malformed")
        } else {
            Err("local member TCP selection exceeds its finite read scope")
        };
        bytes.fill(0);
        let selection = decoded?;
        if selection.line != *line
            || selection.preshared_key == [0; 32]
            || selection.sink.port() == 0
            || selection.sink.ip().is_unspecified()
            || selection.source_ip.is_unspecified()
            || !(1..=30_000).contains(&selection.timeout_millis)
        {
            return Err(
                "local TCP selection differs from the protected Line or finite socket scope".into(),
            );
        }
        Ok(selection)
    }

    fn transport_binding(&self) -> String {
        let basis = format!(
            "conduit/member-protected-tcp@1/{}:{}/{}/{}",
            self.line.binding.binding_id.as_str().len(),
            self.line.binding.binding_id.as_str(),
            self.source_ip,
            self.sink,
        );
        format!("sha256:{:x}", Sha256::digest(basis))
    }

    fn policy(&self, timeout_millis: u32) -> Result<ProtectedSessionPolicy, String> {
        ProtectedSessionPolicy {
            traffic: SessionLimits {
                maximum_payload_bytes: self.maximum_payload_bytes,
                maximum_frames_per_direction: self.maximum_frames_per_direction,
                maximum_bytes_per_direction: self.maximum_bytes_per_direction,
            },
            maximum_simultaneous_sessions: 1,
            maximum_pending_frames_per_session: 1,
            handshake_work_units: 2,
            handshake_timeout_millis: timeout_millis,
            idle_timeout_millis: self.timeout_millis,
        }
        .validate()
        .map_err(|error| format!("local TCP policy refused: {error:?}"))
    }

    fn arming_scope(&self, request: &FragmentCordRequest) -> Result<[u8; 32], String> {
        let mut bytes = serde_json::to_vec(self).map_err(|_| "encode local TCP scope failed")?;
        let mut digest = Sha256::new();
        digest.update(&bytes);
        bytes.fill(0);
        let request =
            serde_json::to_vec(request).map_err(|_| "encode member TCP request failed")?;
        digest.update(request);
        Ok(digest.finalize().into())
    }

    fn connect(
        &self,
        endpoint: RemoteEndpointId,
        direction: RemoteCordDirection,
        mut policy: ProtectedSessionPolicy,
        listener: Option<TcpListener>,
        deadline: Instant,
    ) -> Result<SelectedMemberTcpConnection, String> {
        let timeout = deadline.saturating_duration_since(Instant::now());
        let timeout_millis =
            u32::try_from(timeout.as_millis()).map_err(|_| "member TCP socket deadline invalid")?;
        if timeout_millis == 0 {
            return Err("member TCP socket deadline expired".into());
        }
        let stream = match direction {
            RemoteCordDirection::Egress => TcpStream::connect_timeout(&self.sink, timeout)
                .map_err(|error| format!("connect selected member TCP socket: {error}"))?,
            RemoteCordDirection::Ingress => accept_selected(
                listener.ok_or("member TCP sink has no armed listener")?,
                timeout_millis,
            )?,
        };
        stream
            .set_nonblocking(false)
            .map_err(|e| format!("configure selected member TCP socket: {e}"))?;
        let local = stream
            .local_addr()
            .map_err(|e| format!("inspect member TCP local socket: {e}"))?;
        let peer = stream
            .peer_addr()
            .map_err(|e| format!("inspect member TCP peer socket: {e}"))?;
        let (source, sink) = match direction {
            RemoteCordDirection::Egress => (local, peer),
            RemoteCordDirection::Ingress => (peer, local),
        };
        if source.ip() != self.source_ip || sink != self.sink {
            return Err("selected member TCP socket addresses differ from local selection".into());
        }
        // Protected frames write their length and payload separately.
        stream
            .set_nodelay(true)
            .map_err(|e| format!("configure selected member TCP frame delivery: {e}"))?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        let remaining_millis = u32::try_from(remaining.as_millis())
            .map_err(|_| "member TCP handshake deadline invalid")?;
        if remaining_millis == 0 {
            return Err("selected socket exhausted the member TCP handshake deadline".into());
        }
        policy.handshake_timeout_millis = remaining_millis;
        let mut ephemeral_private_key = [0; 32];
        getrandom::fill(&mut ephemeral_private_key)
            .map_err(|_| "member protected TCP ephemeral entropy unavailable")?;
        Ok(SelectedMemberTcpConnection {
            endpoint,
            binding_id: self.line.binding.binding_id.clone(),
            base_instance_id: self.line.binding.base_instance_id.clone(),
            carrier: ProtectedTcpFrameCarrier::new(
                stream,
                Duration::from_millis(u64::from(self.timeout_millis)),
            ),
            policy,
            preshared_key: self.preshared_key,
            ephemeral_private_key,
        })
    }
}

fn bind_selected(address: SocketAddr) -> Result<TcpListener, String> {
    let listener = TcpListener::bind(address)
        .map_err(|e| format!("bind selected member TCP listener: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("configure selected member TCP listener: {e}"))?;
    Ok(listener)
}

fn accept_selected(listener: TcpListener, timeout_millis: u32) -> Result<TcpStream, String> {
    let mut watched = libc::pollfd {
        fd: listener.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let timeout =
        i32::try_from(timeout_millis).map_err(|_| "member TCP accept deadline invalid")?;
    let ready = unsafe { libc::poll(&mut watched, 1, timeout) };
    if ready != 1 || watched.revents & libc::POLLIN == 0 {
        return Err("selected member TCP listener did not receive its connection".into());
    }
    listener
        .accept()
        .map(|(stream, _)| stream)
        .map_err(|e| format!("accept selected member TCP socket: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write, os::unix::fs::PermissionsExt};

    #[test]
    fn private_exact_selection_opens_only_the_named_loopback_socket() {
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce).unwrap();
        let root =
            std::env::temp_dir().join(format!("conduit-selected-tcp-{:x}", Sha256::digest(nonce)));
        let directory = root.join("body/member-cords");
        fs::create_dir_all(&directory).unwrap();
        let listener = bind_selected("127.0.0.1:0".parse().unwrap()).unwrap();
        let sink = listener.local_addr().unwrap();
        let source = StdHost::default();
        let mut peer = source.advertisement().clone();
        peer.host_id = "host/selected-tcp-peer".into();
        peer.boot_id = "boot/selected-tcp-peer".into();
        let mut offer = conduit_core::process_owned_line_offer_with_limits(
            "line/selected-tcp",
            "binding/selected-tcp",
            MEMBER_PROTECTED_TCP_BASE.into(),
            "base/selected-tcp",
            source.advertisement(),
            &peer,
            conduit_core::LinkLimits {
                maximum_in_flight_items: 1,
                maximum_payload_bytes: 32,
                maximum_buffered_bytes: 32,
                maximum_frame_bytes: 4096,
            },
        );
        offer.contract.security = LineSecurity::AuthenticatedEncrypted;
        let line = AdmittedLine::from(&offer);
        let file = directory.join(format!(
            "{:x}.json",
            Sha256::digest(line.binding.binding_id.as_str())
        ));
        let mut selected = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&file)
            .unwrap();
        serde_json::to_writer(&mut selected, &serde_json::json!({
            "line": line, "source_ip": "127.0.0.1", "sink": sink, "preshared_key": vec![7_u8; 32],
            "timeout_millis": 2_000, "maximum_payload_bytes": 1024,
            "maximum_frames_per_direction": 8, "maximum_bytes_per_direction": 8192,
        })).unwrap();
        selected.flush().unwrap();
        drop(selected);

        let selection = Selection::load(&root, &line).unwrap();
        let endpoint = RemoteEndpointId(0);
        let connection = selection
            .connect(
                endpoint,
                RemoteCordDirection::Egress,
                selection.policy(2000).unwrap(),
                None,
                Instant::now() + Duration::from_secs(2),
            )
            .unwrap();
        assert_eq!(connection.endpoint, endpoint);
        assert_eq!(connection.binding_id, line.binding.binding_id);
        assert_eq!(connection.base_instance_id, line.binding.base_instance_id);
        assert_eq!(
            accept_selected(listener, 2_000)
                .unwrap()
                .peer_addr()
                .unwrap()
                .ip(),
            "127.0.0.1".parse::<IpAddr>().unwrap()
        );

        let mut foreign = line.clone();
        foreign.binding.base_instance_id = "base/foreign".into();
        assert!(Selection::load(&root, &foreign).is_err());
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(Selection::load(&root, &line).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
