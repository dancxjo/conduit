//! A waiting local client owns no action authority. An authenticated owner
//! explicitly selects that actual session from the current acknowledged
//! selected terminal Show, then retires the terminal before admitting MCP.
use super::*;
use crate::durable_host::owner::SelectedMcpActionGrant;
use conduit_core::HostAdvertisement;
use conduit_face::Face;
use std::os::fd::AsRawFd;

pub(super) const MAGIC: &[u8; 8] = b"MDMCP002";
pub(super) const PENDING_LIFETIME: Duration = Duration::from_secs(60);
const ACTION: &str = "todo.add";

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum PendingReply {
    Pending {
        protocol: u16,
        session_id: String,
        action_id: String,
    },
    Granted {
        protocol: u16,
        session_id: String,
    },
    Refused {
        protocol: u16,
        code: String,
    },
}

pub(in crate::durable_host_control) enum Selection {
    Pending(Box<PendingClient>),
    Granted {
        session_id: String,
        grant: Box<SelectedMcpActionGrant>,
    },
}
pub(in crate::durable_host_control) struct PendingClient {
    session_id: String,
    stream: UnixStream,
    face: Face,
    advertisement: HostAdvertisement,
    terminal_plan: PlanId,
    terminal_show: MaskShow,
    expires: Instant,
}

/// Until approved, the actual peer must remain open and send no MCP input.
/// Pending registration cannot buffer or pre-authorize a tool call.
fn quiet_peer(stream: &UnixStream) -> bool {
    let mut byte = [0u8];
    // SAFETY: live owned descriptor, one initialized buffer, no consumption.
    let received = unsafe {
        libc::recv(
            stream.as_raw_fd(),
            byte.as_mut_ptr().cast(),
            byte.len(),
            libc::MSG_PEEK | libc::MSG_DONTWAIT,
        )
    };
    received < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::WouldBlock
}
fn expires_or_closed(client: &PendingClient) -> bool {
    Instant::now() >= client.expires || !quiet_peer(&client.stream)
}
fn expire_pending(runtime: &mut DurableHostRuntime) {
    let stale = runtime
        .mcp_action_selection
        .as_ref()
        .is_some_and(|selection| {
            let Selection::Pending(client) = selection else {
                return false;
            };
            expires_or_closed(client)
                || runtime.terminal_route.as_ref().is_none_or(|route| {
                    route.seal.route_plan_id != client.terminal_plan
                        || route.show != client.terminal_show
                })
                || !matches!(&runtime.host, HostSource::Body { owner, running: None, .. }
                if owner.host.advertisement() == &client.advertisement)
        });
    if stale {
        runtime.mcp_action_selection = None;
    }
}
fn current_terminal(
    runtime: &mut DurableHostRuntime,
) -> Result<(Face, HostAdvertisement, PlanId, MaskShow), String> {
    let route = runtime
        .terminal_route
        .as_mut()
        .ok_or("MCP action requires current selected owner terminal")?;
    let HostSource::Body {
        owner,
        running: None,
        ..
    } = &mut runtime.host
    else {
        return Err("MCP action requires lulled installed owner".into());
    };
    owner.validate_selected_terminal_show(&route.seal, &route.show)?;
    route
        .execution
        .validate_current_host(owner.host.advertisement())
        .map_err(|_| "MCP action owner terminal Host changed")?;
    if !owner
        .host
        .current_mut()
        .terminal_attachment_mut()
        .is_some_and(|peer| quiet_peer(peer))
    {
        return Err("MCP action owner terminal peer is not quiet and open".into());
    }
    let face = owner.selected_mcp_resource_face()?;
    if !face
        .actions
        .iter()
        .any(|a| a.identity == ACTION && a.availability.is_available())
    {
        return Err("MCP selected Todo action unavailable".into());
    }
    Ok((
        face,
        owner.host.advertisement().clone(),
        route.seal.route_plan_id.clone(),
        route.show.clone(),
    ))
}

/// Authenticated transport registration, not approval. No provider or tool is
/// admitted, no Body is woken, and the service returned to its idle loop.
pub(super) fn register(
    state_dir: &Path,
    stream: &mut UnixStream,
    runtime: &mut DurableHostRuntime,
    request: &AttachRequest,
) -> Result<(), String> {
    expire_pending(runtime);
    if runtime.mcp_action_selection.is_some() {
        return Err("MCP action client already waiting".into());
    }
    if !matches!(&runtime.host, HostSource::Body { root, .. } if root.as_path() == state_dir) {
        return Err("MCP action owner state differs".into());
    }
    let (face, advertisement, terminal_plan, terminal_show) = current_terminal(runtime)?;
    if face.basis.body_id.as_ref() != Some(&request.body_id)
        || face.identity != request.face_id
        || face.revision != request.face_revision
        || advertisement.host_id != request.host_id
        || advertisement.boot_id != request.boot_id
        || advertisement.offer_generation != request.offer_generation
        || !quiet_peer(stream)
    {
        return Err("MCP action pending basis or client unavailable".into());
    }
    let session_id = crate::durable_host::fresh_identity("mcp-action", face.identity.as_str());
    let pending = PendingClient {
        session_id: session_id.clone(),
        stream: stream
            .try_clone()
            .map_err(|_| "MCP pending stream unavailable")?,
        face,
        advertisement,
        terminal_plan,
        terminal_show,
        expires: Instant::now() + PENDING_LIFETIME,
    };
    write_frame(
        stream,
        &PendingReply::Pending {
            protocol: PROTOCOL,
            session_id,
            action_id: ACTION.into(),
        },
        MAX_REQUEST,
    )?;
    runtime.mcp_action_selection = Some(Selection::Pending(Box::new(pending)));
    Ok(())
}

fn retire_terminal_for_selection(runtime: &mut DurableHostRuntime) -> Result<(), String> {
    let root = match &runtime.host {
        HostSource::Body { root, .. } => root.clone(),
        _ => return Err("MCP action requires installed owner".into()),
    };
    if let Err(error) = super::super::terminal_attach::retire(&root, runtime) {
        runtime.fence_mcp_action_service(format!("selected owner terminal retirement: {error}"));
        return Err("MCP owner terminal retirement failed before workload".into());
    }
    Ok(())
}
fn require_quiet_terminal_before_approval(runtime: &mut DurableHostRuntime) -> Result<(), String> {
    let quiet = match &mut runtime.host {
        HostSource::Body {
            owner,
            running: None,
            ..
        } if !owner.host.is_playing() => owner
            .host
            .current_mut()
            .terminal_attachment_mut()
            .is_some_and(|peer| quiet_peer(peer)),
        _ => false,
    };
    if !quiet {
        // No owner authority is consumed. Withdraw a closed/violated
        // terminal provider as loss, not as a successful user selection.
        if matches!(runtime.mcp_action_selection, Some(Selection::Pending(_))) {
            runtime.mcp_action_selection = None;
        }
        if runtime.terminal_route.is_some() {
            retire_terminal_for_selection(runtime)?;
        }
        return Err("MCP action owner terminal peer is not quiet and open".into());
    }
    Ok(())
}

/// The existing installed owner's selected terminal authority, not just its
/// control token, must approve one exact pending client and checked action.
pub(in crate::durable_host_control) fn approve(
    runtime: &mut DurableHostRuntime,
    route_plan: &PlanId,
    show: &MaskShow,
    session_id: &str,
    action_id: &str,
) -> Result<(), String> {
    runtime.require_mcp_action_service_current()?;
    expire_pending(runtime);
    if action_id != ACTION || session_id.len() > 128 {
        return Err("MCP action owner selection refused".into());
    }
    require_quiet_terminal_before_approval(runtime)?;
    let (face, advertisement, current_plan, current_show) = current_terminal(runtime)?;
    let Some(Selection::Pending(client)) = runtime.mcp_action_selection.as_ref() else {
        return Err("MCP action client unavailable".into());
    };
    if client.session_id != session_id {
        return Err("MCP action client identity differs".into());
    }
    if &current_plan != route_plan || &current_show != show {
        return Err("MCP action owner selected Show differs".into());
    }
    if client.terminal_plan != current_plan
        || client.terminal_show != current_show
        || client.face != face
        || client.advertisement != advertisement
    {
        runtime.mcp_action_selection = None;
        return Err("MCP action pending owner basis stale".into());
    }
    // Last non-consuming observation of the actual terminal provider just
    // before taking the pending authority. A buffered EOF/junk is not live.
    require_quiet_terminal_before_approval(runtime)?;
    let Some(Selection::Pending(client)) = runtime.mcp_action_selection.take() else {
        unreachable!()
    };
    let client = *client;
    if expires_or_closed(&client) {
        return Err("MCP action pending client expired or closed".into());
    }
    // Retire the actual terminal Mask before selecting a second provider.
    retire_terminal_for_selection(runtime)?;
    let HostSource::Body {
        owner,
        running: None,
        ..
    } = &runtime.host
    else {
        unreachable!()
    };
    if owner.local_face_snapshot()? != client.face || !quiet_peer(&client.stream) {
        return Err("MCP action approved Face or client no longer current".into());
    }
    let grant = owner.select_mcp_todo_add_grant(client.stream)?;
    runtime.mcp_action_selection = Some(Selection::Granted {
        session_id: client.session_id,
        grant: Box::new(grant),
    });
    Ok(())
}

/// A confirmed owner selection is served only after its control response
/// returned. An idle waiting client never blocks the ordinary owner loop.
pub(in crate::durable_host_control) fn progress(
    state_dir: &Path,
    runtime: &mut DurableHostRuntime,
) -> Result<(), String> {
    runtime.require_mcp_action_service_current()?;
    expire_pending(runtime);
    if !matches!(
        runtime.mcp_action_selection,
        Some(Selection::Granted { .. })
    ) {
        return Ok(());
    }
    let Some(Selection::Granted { session_id, grant }) = runtime.mcp_action_selection.take() else {
        unreachable!()
    };
    // One-shot authority is already removed from the selection slot.
    let result = (|| {
        let HostSource::Body {
            owner,
            running: None,
            ..
        } = &runtime.host
        else {
            return Err("MCP approved owner no longer available".into());
        };
        grant.validate(owner, false)?;
        let mut stream = grant.clone_selected_stream()?;
        if !quiet_peer(&stream) {
            return Err("MCP approved client closed or sent input before grant".into());
        }
        write_frame(
            &mut stream,
            &PendingReply::Granted {
                protocol: PROTOCOL,
                session_id,
            },
            MAX_REQUEST,
        )?;
        drop(stream);
        super::action::serve_granted_action(state_dir, runtime, *grant)
    })();
    if let Err(error) = result {
        // Trusted owner service diagnostics only, never MCP output.
        eprintln!("MCP selected action encounter ended: {error}");
    }
    runtime.require_mcp_action_service_current()
}

#[cfg(test)]
#[path = "pending/tests.rs"]
mod tests;
