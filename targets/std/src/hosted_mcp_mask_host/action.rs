//! The selected text-action carrier returns one typed interaction to its owner.
//! A trusted owner, not an RPC request, selects the exact available Face action.
//! The result is written by the owner only after ordinary workload completion.
use super::*;
use conduit_face::{
    FaceInteraction, FaceInteractionArgument, MaskInteractionCorrelation, UTF8_TEXT_VALUE_KIND,
};
use serde::Deserialize;
use std::os::fd::AsRawFd;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request<P> {
    jsonrpc: String,
    id: Value,
    method: String,
    params: P,
}
impl<P> Request<P> {
    fn check(&self, method: &str) -> Result<(), String> {
        if self.jsonrpc != "2.0"
            || self.method != method
            || (self.id.as_i64().is_none()
                && !self
                    .id
                    .as_str()
                    .is_some_and(|s| !s.is_empty() && s.len() <= 64))
        {
            return Err("MCP action invalid request".into());
        }
        Ok(())
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Initialize {
    protocol_version: String,
    capabilities: Value,
    client_info: ClientInfo,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClientInfo {
    name: String,
    version: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Initialized {
    jsonrpc: String,
    method: String,
}
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    cursor: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListRequest {
    jsonrpc: String,
    id: Value,
    method: String,
    #[serde(default)]
    params: List,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    name: String,
    arguments: TextArguments,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TextArguments {
    text: String,
}

pub struct AttachedMcpActionExecution {
    execution: mcp::HostedMcpMaskExecution,
    face: Face,
    show: MaskShow,
    action: FaceAction,
    init_id: Value,
    list_id: Value,
}
pub struct McpActionReturn {
    pub request_id: Value,
    pub correlation: MaskInteractionCorrelation,
}
impl SelectedMcpProvider {
    fn typed<T: serde::de::DeserializeOwned>(&mut self) -> Result<T, String> {
        serde_json::from_slice(&self.frame_bytes()?)
            .map_err(|_| "MCP action malformed request".into())
    }

    fn present_action(&mut self, face: &Face) -> Result<(usize, Value, Value), String> {
        if self.served
            || face.basis.body_id.as_ref() != Some(&self.body)
            || face.identity != self.face_id
            || face.revision != self.face_revision
        {
            return Err("MCP action stale Face or session".into());
        }
        self.served = true;
        let action = self
            .action
            .clone()
            .ok_or("MCP action provider not selected")?;
        if !face.actions.contains(&action) || !action.availability.is_available() {
            return Err("MCP action unavailable".into());
        }
        let init: Request<Initialize> = self.typed()?;
        init.check("initialize")?;
        if !valid_protocol_proposal(&init.params.protocol_version)
            || !init.params.capabilities.is_object()
            || init.params.client_info.name.is_empty()
            || init.params.client_info.name.len() > 128
            || init.params.client_info.version.is_empty()
            || init.params.client_info.version.len() > 64
        {
            self.refuse(init.id, -32602, "MCP action invalid initialization")?;
            unreachable!("refusal always errors");
        }
        self.result(init.id.clone(), json!({"protocolVersion":PROTOCOL,
            "capabilities":{"tools":{}}, "serverInfo":{"name":"conduit-selected-action","version":"1"}}))?;
        let ready: Initialized = self.typed()?;
        if ready.jsonrpc != "2.0" || ready.method != "notifications/initialized" {
            return Err("MCP action initialization notification required".into());
        }
        let list: ListRequest = self.typed()?;
        let list = Request {
            jsonrpc: list.jsonrpc,
            id: list.id,
            method: list.method,
            params: list.params,
        };
        list.check("tools/list")?;
        if list.id == init.id || list.params.cursor.is_some() {
            return Err("MCP action repeated request or unsupported cursor".into());
        }
        let maximum = action.arguments[0].contract.maximum_bytes;
        let bytes = self.result(
            list.id.clone(),
            json!({"tools":[{
                "name":action.identity, "description": action.name,
                "inputSchema":{"type":"object","properties":{"text":{
                    "type":"string","minLength":1,"maxLength":maximum,
                    "description":format!("Nonempty UTF-8 text, at most {maximum} bytes")
                }},"required":["text"],"additionalProperties":false}
            }]}),
        )?;
        Ok((bytes, init.id, list.id))
    }

    fn receive_action(
        &mut self,
        selected: &AttachedMcpActionExecution,
    ) -> Result<(Value, FaceInteraction), String> {
        let request: Request<Call> = match self.typed() {
            Ok(request) => request,
            Err(_) => {
                self.refuse(Value::Null, -32602, "MCP action malformed request")?;
                unreachable!("refusal always errors");
            }
        };
        if request.check("tools/call").is_err() {
            self.refuse(request.id, -32600, "MCP action invalid request")?;
            unreachable!("refusal always errors");
        }
        if request.id == selected.init_id
            || request.id == selected.list_id
            || request.params.name != selected.action.identity
        {
            self.refuse(
                request.id,
                -32602,
                "MCP unexposed action or repeated request",
            )?;
            unreachable!("refusal always returns an error");
        }
        let argument = &selected.action.arguments[0];
        let interaction = match FaceInteraction::new(
            &selected.face,
            &selected.show,
            &selected.action.identity,
            &selected.action.target,
            vec![FaceInteractionArgument {
                name: argument.name.clone(),
                value_kind: argument.contract.value_kind.as_str().into(),
                value: request.params.arguments.text.into_bytes(),
            }],
            1,
        ) {
            Ok(interaction) => interaction,
            Err(_) => {
                self.refuse(request.id, -32602, "MCP typed text argument refused")?;
                unreachable!("refusal always errors");
            }
        };
        Ok((request.id, interaction))
    }
}

/// Ordinary liveness allows buffered frames during initialization and
/// listing. Immediately before admitting the one typed return, it must not
/// mistake buffered bytes at EOF for a healthy writable session.
fn check_action_consume_peer(stream: &UnixStream) -> Result<(), String> {
    fn check_hangup(stream: &UnixStream) -> Result<(), String> {
        // Linux exposes read-half shutdown even while unread data is queued.
        // A shutdown of the opposite (client read) half does not indicate
        // the input sender has gone away.
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let read_shutdown = libc::POLLRDHUP;
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        let read_shutdown = 0;
        let terminal = libc::POLLHUP | libc::POLLERR | libc::POLLNVAL | read_shutdown;
        let mut poll = libc::pollfd {
            fd: stream.as_raw_fd(),
            events: libc::POLLIN | read_shutdown,
            revents: 0,
        };
        // SAFETY: a live owned fd, one initialized pollfd, zero timeout.
        let ready = unsafe { libc::poll(&mut poll, 1, 0) };
        if ready < 0 || poll.revents & terminal != 0 {
            return Err("MCP action provider closed or unavailable before input".into());
        }
        Ok(())
    }

    check_hangup(stream)?;
    let mut byte = [0u8];
    // SAFETY: live owned fd and writable single-byte buffer. No input consumed.
    let received = unsafe {
        libc::recv(
            stream.as_raw_fd(),
            byte.as_mut_ptr().cast(),
            byte.len(),
            libc::MSG_PEEK | libc::MSG_DONTWAIT,
        )
    };
    if received == 0 {
        return Err("MCP action provider closed before input".into());
    }
    if received < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::WouldBlock {
        return Err("MCP action provider unavailable before input".into());
    }
    // On other Unix platforms there is no portable RDHUP; buffered trailing
    // bytes cannot establish that the write-half is still live. Fail closed.
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    if received > 0 {
        return Err("MCP action trailing input before consume".into());
    }
    // Reobserve after the peek, including buffered data at a Linux hangup.
    check_hangup(stream)
}

impl StdHost {
    /// Actual private owner-selected provider; the action is exact and scoped
    /// to this Face. This is not a public MCP permission issuance API.
    pub fn attach_mcp_action_mask(
        &mut self,
        stream: UnixStream,
        face: &Face,
        action: &FaceAction,
    ) -> Result<(), String> {
        if !face.actions.contains(action)
            || !action.availability.is_available()
            || action.arguments.len() != 1
            || action.arguments[0].name != "text"
            || action.arguments[0].contract.value_kind.as_str() != UTF8_TEXT_VALUE_KIND
            || action.arguments[0].contract.maximum_bytes > (MAX_FRAME / 2) as u32
        {
            return Err("MCP selected text action unavailable or unbounded".into());
        }
        self.attach_selected_mcp(
            stream,
            face,
            String::new(),
            String::new(),
            Some(action.clone()),
        )
    }

    pub fn mcp_action_attachment_selected(&self) -> bool {
        self.mcp_attachment
            .as_ref()
            .is_some_and(|p| p.action.is_some())
    }
    pub fn mcp_action_attachment_is_live(&self) -> Result<bool, String> {
        self.mcp_attachment
            .as_ref()
            .filter(|p| p.action.is_some())
            .map(|p| crate::hosted_terminal_mask_host::peer_is_live(&p.stream))
            .transpose()
            .map(|live| live.unwrap_or(false))
    }
    pub fn detach_mcp_action_mask(&mut self) -> Result<(), String> {
        if !self.mcp_action_attachment_selected() {
            return Err("MCP action provider not selected".into());
        }
        self.detach_selected_mcp_mask()
    }
    pub fn prepare_mcp_action_mask_plan(&self) -> Result<conduit_face::PlannedMaskPlot, String> {
        if !self.mcp_action_attachment_is_live()? {
            return Err("MCP action attachment unavailable".into());
        }
        mcp::HostedMcpMaskExecution::new_action_attached(&self.advertisement)
            .map(|execution| execution.planned_mask().clone())
            .map_err(|e| format!("plan MCP action Mask: {e:?}"))
    }
    pub fn present_attached_mcp_action(
        &mut self,
        face: &Face,
    ) -> Result<(MaskShow, AttachedMcpActionExecution), String> {
        if !self.mcp_action_attachment_is_live()? {
            return Err("MCP action attachment unavailable".into());
        }
        let mut execution = mcp::HostedMcpMaskExecution::new_action_attached(&self.advertisement)
            .map_err(|e| format!("plan MCP action Mask: {e:?}"))?;
        let prepared = execution
            .begin(&self.advertisement, face)
            .map_err(|e| format!("begin MCP action Mask: {e:?}"))?;
        let provider = self
            .mcp_attachment
            .as_mut()
            .ok_or("MCP action provider missing")?;
        let (bytes, init_id, list_id) = provider.present_action(face)?;
        let action = provider
            .action
            .clone()
            .ok_or("MCP action provider missing")?;
        if !self.mcp_action_attachment_is_live()? {
            return Err("MCP action provider closed before Show".into());
        }
        let show = execution
            .complete(&self.advertisement, &prepared, bytes)
            .map_err(|e| format!("complete MCP action Mask: {e:?}"))?;
        Ok((
            show.clone(),
            AttachedMcpActionExecution {
                execution,
                face: face.clone(),
                show,
                action,
                init_id,
                list_id,
            },
        ))
    }
    /// Consume the affine actual interaction Back and ordinary checked Fore.
    /// No mutation, caller-supplied Show, or success acknowledgment here.
    pub fn receive_attached_mcp_action(
        &mut self,
        mut selected: AttachedMcpActionExecution,
    ) -> Result<McpActionReturn, String> {
        if !self.mcp_action_attachment_is_live()? {
            return Err("MCP action provider unavailable".into());
        }
        let provider = self
            .mcp_attachment
            .as_mut()
            .ok_or("MCP action provider missing")?;
        if provider.action.as_ref() != Some(&selected.action) {
            return Err("MCP action selection differs".into());
        }
        let (request_id, interaction) = provider.receive_action(&selected)?;
        check_action_consume_peer(&provider.stream)?;
        let correlation = selected
            .execution
            .interact(&self.advertisement, interaction)
            .map_err(|e| format!("MCP action Fore refused: {e:?}"))?;
        Ok(McpActionReturn {
            request_id,
            correlation,
        })
    }
}
