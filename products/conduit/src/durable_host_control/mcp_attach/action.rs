//! Actual private owner-selected action route. This is deliberately not a
//! default listener/stdio entrance. The explicit affine grant must be held by
//! trusted owner code before the stream can expose any tool.
use super::*;
use crate::durable_host::owner::SelectedMcpActionGrant;
use serde_json::{json, Value};

/// Consume exactly one owner-held grant and one local connection. The MCP
/// client cannot mint/replay the grant or select its action by requesting a
/// different tool. All successful output follows ordinary committed readback.
pub(super) fn serve_granted_action(
    state_dir: &Path,
    runtime: &mut DurableHostRuntime,
    grant: SelectedMcpActionGrant,
) -> Result<Value, String> {
    #[cfg(test)]
    return serve_granted_action_before_receive(state_dir, runtime, grant, || {});
    #[cfg(not(test))]
    serve_granted_action_before_receive(state_dir, runtime, grant)
}

/// The test-only callback is a deterministic gate immediately before the
/// actual provider consumes input; the product build has no hook.
fn serve_granted_action_before_receive(
    state_dir: &Path,
    runtime: &mut DurableHostRuntime,
    grant: SelectedMcpActionGrant,
    #[cfg(test)] before_receive: impl FnOnce(),
) -> Result<Value, String> {
    runtime.require_mcp_action_service_current()?;
    let mut stream = grant.clone_selected_stream()?;
    let mut attached_here = false;
    let prepared = (|| {
        if runtime.mcp_route.is_some() || runtime.terminal_route.is_some() || is_attached(runtime) {
            return Err("local Mask provider already attached".into());
        }
        let HostSource::Body {
            owner,
            root,
            running: None,
        } = &mut runtime.host
        else {
            return Err("MCP action requires installed lulled Body".into());
        };
        if root.as_path() != state_dir {
            return Err("MCP action owner state differs".into());
        }
        grant.validate(owner, false)?;
        owner.host.current_mut().attach_mcp_action_mask(
            stream.try_clone().map_err(|_| "MCP action stream clone")?,
            grant.face(),
            grant.action(),
        )?;
        attached_here = true;
        if let Err(error) = runtime
            .advance_selected_speech_equipment()
            .and_then(|()| refresh_marker(state_dir, runtime))
        {
            runtime.fence_mcp_action_service(format!("selected MCP provider publication: {error}"));
            return Err("MCP action provider publication failed before workload".into());
        }
        let HostSource::Body { owner, .. } = &mut runtime.host else {
            unreachable!()
        };
        let seal = owner.seal_attached_mcp_action_route(&grant)?;
        let (show, execution) = owner
            .host
            .current_mut()
            .present_attached_mcp_action(grant.face())?;
        owner.acknowledge_attached_mcp_action_show(&grant, &seal, &show)?;
        runtime.mcp_route = Some(AttachedMcpRoute {
            seal: seal.clone(),
            show: show.clone(),
        });
        owner.current_mcp_action_show(&grant, &seal, &show)?;
        #[cfg(test)]
        before_receive();
        let returned = owner
            .host
            .current_mut()
            .receive_attached_mcp_action(execution)?;
        // Recheck current owner truth and selected Show after the actual
        // carrier returns. The client never supplies a substitute Show.
        owner.current_mcp_action_show(&grant, &seal, &show)?;
        let interaction = returned.correlation.interaction;
        if returned.correlation.show_id != show.show_id
            || returned.correlation.face_id != grant.face().identity
            || returned.correlation.face_revision != grant.face().revision
            || interaction.action_id != grant.action().identity
            || interaction.target != grant.action().target
        {
            return Err("MCP action return correlation differs".into());
        }
        let resolved = owner.resolve_committed_todo_interaction(&show, &interaction)?;
        Ok::<_, String>((returned.request_id, show, interaction, resolved))
    })();
    if attached_here {
        // All attempted returns consume the grant and actual route. Detach
        // before starting the selected Body workload, even on refusal.
        if let Err(error) = retire(state_dir, runtime) {
            runtime.fence_mcp_action_service(format!("selected MCP provider retirement: {error}"));
            return Err("MCP action provider retirement failed before workload".into());
        }
    }
    let (id, show, interaction, resolved) = prepared?;
    // The owner cannot reuse the consumed grant or its selected session.
    drop(grant);
    let submission = runtime.submit_committed_todo_action(&show, &interaction, resolved);
    // A failed internal submission may have committed and then failed to
    // publish its new marker/speech inventory. Conservatively stop serving
    // further controls rather than infer a current published generation.
    // A lost final wire response after a successful submission is different.
    if let Err(error) = &submission {
        runtime.fence_mcp_action_service(format!("selected MCP committed workload: {error}"));
    }
    let result = submitted_action_outcome(submission)?;
    // The response reveals only the scoped typed action's committed result and
    // proof identities, never the private owner inventory or other Todo data.
    let text = serde_json::to_string(&json!({
        "action": interaction.action_id,
        "stateRevision": result["state_revision"],
        "terminalSign": result["receipt"]["terminal_sign"]["sign_id"],
        "readVerified":result["read_receipt"]["verified"],
    }))
    .map_err(|_| super::super::CONTROL_OUTCOME_UNKNOWN)?;
    let response = json!({"jsonrpc":"2.0","id":id,"result":{
        "content":[{"type":"text","text":text}],"isError":false
    }});
    let mut bytes =
        serde_json::to_vec(&response).map_err(|_| super::super::CONTROL_OUTCOME_UNKNOWN)?;
    if bytes.len() >= 8192 {
        return Err(super::super::CONTROL_OUTCOME_UNKNOWN.into());
    }
    bytes.push(b'\n');
    stream
        .set_write_timeout(Some(DEADLINE))
        .map_err(|_| super::super::CONTROL_OUTCOME_UNKNOWN)?;
    stream
        .write_all(&bytes)
        .and_then(|_| stream.flush())
        .map_err(|_| super::super::CONTROL_OUTCOME_UNKNOWN)?;
    Ok(result)
}

/// Once this route has consumed the exact authority and called ordinary
/// Body submission, any error can follow an actual commit, including readback
/// and marker failures. Never expose such an error as a definite refusal.
fn submitted_action_outcome(result: Result<Value, String>) -> Result<Value, String> {
    result.map_err(|error| {
        eprintln!("MCP action submission outcome unknown: {error}");
        super::super::CONTROL_OUTCOME_UNKNOWN.to_owned()
    })
}

#[cfg(test)]
#[path = "action/tests.rs"]
mod tests;
