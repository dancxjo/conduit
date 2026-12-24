//! One authenticated private local MCP resource attachment to the actual owner
//! service. The initial control handshake is not MCP stdio. The ordinary
//! MCP JSON-RPC exchange thereafter runs through the selected provider.
use super::{body::HostSource, constant_time_equal, DurableHostRuntime, PROTOCOL};
use conduit_body::BodyId;
use conduit_core::{BootId, HostId, OfferGeneration, PlanId};
use conduit_face::{FaceContentId, LocalOwnerMaskRouteSeal, MaskShow};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    time::{Duration, Instant},
};

pub(super) const MAGIC: &[u8; 8] = b"MDMCP001";
const MAX_REQUEST: usize = 4096;
const DEADLINE: Duration = Duration::from_secs(2);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AttachRequest {
    protocol: u16,
    token: Vec<u8>,
    body_id: BodyId,
    host_id: HostId,
    boot_id: BootId,
    offer_generation: OfferGeneration,
    face_id: FaceContentId,
    face_revision: u64,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "kebab-case", deny_unknown_fields)]
enum AttachReply {
    Attached {
        protocol: u16,
    },
    Show {
        protocol: u16,
        route_plan_id: PlanId,
        show: Box<MaskShow>,
    },
    Refused {
        protocol: u16,
        code: String,
    },
}

pub(super) struct AttachedMcpRoute {
    seal: LocalOwnerMaskRouteSeal,
    show: MaskShow,
}

fn remaining(deadline: Instant) -> Result<Duration, String> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or("MCP attachment timeout".into())
}
fn read_exact(
    stream: &mut UnixStream,
    mut bytes: &mut [u8],
    deadline: Instant,
) -> Result<(), String> {
    while !bytes.is_empty() {
        stream
            .set_read_timeout(Some(remaining(deadline)?))
            .map_err(|_| "MCP attachment I/O")?;
        let count = stream.read(bytes).map_err(|_| "MCP attachment I/O")?;
        if count == 0 {
            return Err("MCP attachment EOF".into());
        }
        bytes = &mut bytes[count..];
    }
    Ok(())
}
fn read_frame<T: serde::de::DeserializeOwned>(
    stream: &mut UnixStream,
    maximum: usize,
    deadline: Instant,
) -> Result<T, String> {
    let mut len = [0; 4];
    read_exact(stream, &mut len, deadline)?;
    let count = u32::from_le_bytes(len) as usize;
    if count == 0 || count > maximum {
        return Err("MCP attachment frame pressure".into());
    }
    let mut bytes = vec![0; count];
    let value = read_exact(stream, &mut bytes, deadline).and_then(|()| {
        serde_json::from_slice(&bytes).map_err(|_| "MCP attachment frame invalid".into())
    });
    bytes.fill(0);
    value
}
fn write_frame<T: Serialize>(
    stream: &mut UnixStream,
    value: &T,
    maximum: usize,
) -> Result<(), String> {
    let mut bytes = serde_json::to_vec(value).map_err(|_| "MCP attachment frame encoding")?;
    let result = (|| {
        if bytes.is_empty() || bytes.len() > maximum {
            return Err("MCP attachment frame pressure".into());
        }
        stream
            .set_write_timeout(Some(DEADLINE))
            .map_err(|_| "MCP attachment I/O")?;
        stream
            .write_all(&(bytes.len() as u32).to_le_bytes())
            .and_then(|()| stream.write_all(&bytes))
            .map_err(|_| "MCP attachment I/O".into())
    })();
    bytes.fill(0);
    result
}

pub(super) fn serve(
    state_dir: &Path,
    stream: &mut UnixStream,
    runtime: &mut DurableHostRuntime,
    token: &[u8; 32],
    first: u8,
) -> Result<(), String> {
    let mut attached_here = false;
    let result = (|| {
        let deadline = Instant::now() + DEADLINE;
        let mut magic = [0; 8];
        magic[0] = first;
        read_exact(stream, &mut magic[1..], deadline)?;
        if &magic != MAGIC && &magic != pending::MAGIC {
            return Err("MCP attachment protocol".into());
        }
        let mut request: AttachRequest = read_frame(stream, MAX_REQUEST, deadline)?;
        let authenticated = constant_time_equal(&request.token, token);
        request.token.fill(0);
        if !authenticated {
            return Err("unauthorized".into());
        }
        if request.protocol != PROTOCOL {
            return Err("MCP attachment protocol".into());
        }
        if &magic == pending::MAGIC {
            return pending::register(state_dir, stream, runtime, &request);
        }
        if runtime.mcp_route.is_some() || runtime.terminal_route.is_some() {
            return Err("local Mask provider already attached".into());
        }
        let HostSource::Body {
            owner,
            root,
            running: None,
        } = &mut runtime.host
        else {
            return Err("MCP requires installed lulled Body".into());
        };
        if root.as_path() != state_dir {
            return Err("MCP owner state differs".into());
        }
        let face = owner.selected_mcp_resource_face()?;
        let advertised = owner.host.advertisement();
        if face.basis.body_id.as_ref() != Some(&request.body_id)
            || face.identity != request.face_id
            || face.revision != request.face_revision
            || advertised.host_id != request.host_id
            || advertised.boot_id != request.boot_id
            || advertised.offer_generation != request.offer_generation
        {
            return Err("stale MCP attachment basis".into());
        }
        let provider = stream.try_clone().map_err(|_| "MCP attachment clone")?;
        owner.host.current_mut().attach_mcp_resource_mask(
            provider,
            &face,
            "todo/list".into(),
            "remaining-count".into(),
        )?;
        attached_here = true;
        runtime.advance_selected_speech_equipment()?;
        refresh_marker(state_dir, runtime)?;
        let HostSource::Body { owner, .. } = &mut runtime.host else {
            unreachable!()
        };
        let seal = owner.seal_attached_mcp_resource_route(&face)?;
        write_frame(
            stream,
            &AttachReply::Attached { protocol: PROTOCOL },
            super::MAXIMUM_LOCAL_CONTROL_FRAME_BYTES,
        )?;
        let show = owner
            .host
            .current_mut()
            .present_attached_mcp_resource(&face)?;
        owner.acknowledge_attached_mcp_resource_show(&seal, &show)?;
        runtime.mcp_route = Some(AttachedMcpRoute {
            seal: seal.clone(),
            show: show.clone(),
        });
        write_frame(
            stream,
            &AttachReply::Show {
                protocol: PROTOCOL,
                route_plan_id: seal.route_plan_id,
                show: Box::new(show),
            },
            super::MAXIMUM_LOCAL_CONTROL_FRAME_BYTES,
        )?;
        // The selected read-only Fore is already closed. Nothing else can
        // use this provider, including a pipelined fifth line left unread.
        // Withdraw the exact route immediately, independent of peer liveness.
        retire(state_dir, runtime)?;
        attached_here = false;
        Ok::<(), String>(())
    })();
    if let Err(code) = result {
        if attached_here {
            let selected = is_attached(runtime);
            retire(state_dir, runtime)?;
            // A failed renderer can retire its own provider before returning.
            // Its newer generation must still replace the published marker.
            if !selected {
                runtime.advance_selected_speech_equipment()?;
                refresh_marker(state_dir, runtime)?;
            }
        }
        let _ = write_frame(
            stream,
            &AttachReply::Refused {
                protocol: PROTOCOL,
                code,
            },
            super::MAXIMUM_LOCAL_CONTROL_FRAME_BYTES,
        );
    }
    Ok(())
}

pub(super) fn is_attached(runtime: &DurableHostRuntime) -> bool {
    matches!(&runtime.host, HostSource::Body { owner, running: None, .. } if !owner.host.is_playing() && (owner.host.current().mcp_resource_attachment_selected() || owner.host.current().mcp_action_attachment_selected()))
}

pub(super) fn retire_closed_attachment(
    state_dir: &Path,
    runtime: &mut DurableHostRuntime,
) -> Result<(), String> {
    if !is_attached(runtime) {
        return retire(state_dir, runtime);
    }
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let live = owner
        .host
        .current()
        .mcp_resource_attachment_is_live()
        .unwrap_or(false);
    let valid = runtime.mcp_route.as_ref().is_some_and(|route| {
        owner
            .current_mcp_resource_show(&route.seal, &route.show)
            .is_ok()
    });
    if !live || !valid {
        retire(state_dir, runtime)?;
    }
    Ok(())
}
fn retire(state_dir: &Path, runtime: &mut DurableHostRuntime) -> Result<(), String> {
    let route = runtime.mcp_route.take();
    let selected = is_attached(runtime);
    if let HostSource::Body { owner, .. } = &mut runtime.host {
        if let Some(route) = route {
            if route.show.show.presenter_implementation_id.as_str() == "face/renderer-mcp-action@1"
            {
                owner.forget_attached_mcp_action_show(&route.seal);
            } else {
                owner.forget_attached_mcp_resource_show(&route.seal);
            }
        }
        if selected {
            if owner.host.current().mcp_action_attachment_selected() {
                owner.host.current_mut().detach_mcp_action_mask()?;
            } else {
                owner.host.current_mut().detach_mcp_resource_mask()?;
            }
        }
    }
    if selected {
        runtime.advance_selected_speech_equipment()?;
        refresh_marker(state_dir, runtime)?;
    }
    Ok(())
}
fn refresh_marker(state_dir: &Path, runtime: &DurableHostRuntime) -> Result<(), String> {
    let advertised = runtime.host.advertisement();
    crate::durable_host::refresh_offer_generation(
        state_dir,
        &advertised.host_id,
        &advertised.boot_id,
        advertised.offer_generation,
    )
}

#[cfg(test)]
#[path = "mcp_attach/tests.rs"]
mod tests;

#[path = "mcp_attach/stdio.rs"]
mod stdio;
pub(crate) use stdio::{run as run_stdio, run_action as run_action_stdio};

// Only the owner terminal selection can move a waiting session to the
// affine granted action entrance; a generic control token cannot do so.
#[path = "mcp_attach/action.rs"]
mod action;
#[path = "mcp_attach/pending.rs"]
pub(super) mod pending;
