//! Local selected read-only MCP resource carrier. The trusted owner supplies
//! the exact Body and one permitted Face property; no listener, token, tool
//! invocation, storage mutation or external endpoint is created here.
//! The private UnixStream is the local provider boundary, not an installed
//! stdio entrance or public protocol service. One supported protocol version
//! and one list/read encounter are intentionally narrower than full MCP.
use crate::{terminal_mask_execution::mcp, StdHost};
use conduit_body::BodyId;
use conduit_core::OfferGeneration;
use conduit_face::{Face, FaceAction, FaceContentId, MaskShow};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    time::{Duration, Instant},
};

const PROTOCOL: &str = "2025-06-18";
const RESOURCE_URI: &str = "conduit://selected-face/fact";
const MAX_FRAME: usize = 8 * 1024;
const DEADLINE: Duration = Duration::from_secs(2);

// MCP versions are calendar dates. A different valid proposal selects our
// sole supported version. The client must accept it before continuing.
fn valid_resource_initialize(params: &Value) -> bool {
    let Some(version) = params["protocolVersion"].as_str() else {
        return false;
    };
    let client = &params["clientInfo"];
    params["capabilities"].is_object()
        && client["name"]
            .as_str()
            .is_some_and(|s| (1..=128).contains(&s.len()))
        && client["version"]
            .as_str()
            .is_some_and(|s| (1..=64).contains(&s.len()))
        && valid_protocol_proposal(version)
}

fn valid_protocol_proposal(version: &str) -> bool {
    if version.len() != 10
        || !version.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
    {
        return false;
    }
    let year = version[..4].parse::<u32>().unwrap_or_default();
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match &version[5..7] {
        "02" => {
            if leap {
                29
            } else {
                28
            }
        }
        "04" | "06" | "09" | "11" => 30,
        "01" | "03" | "05" | "07" | "08" | "10" | "12" => 31,
        _ => return false,
    };
    year != 0 && (1..=days).contains(&version[8..].parse::<u8>().unwrap_or_default())
}

/// Installed only through trusted local selection. The stream is affine and
/// private; the Body and property are not selected by the remote request.
pub(crate) struct SelectedMcpProvider {
    stream: UnixStream,
    body: BodyId,
    face_id: FaceContentId,
    face_revision: u64,
    subject: String,
    property: String,
    served: bool,
    action: Option<FaceAction>,
}

impl SelectedMcpProvider {
    fn frame_bytes(&mut self) -> Result<Vec<u8>, String> {
        let deadline = Instant::now() + DEADLINE;
        let mut bytes = Vec::with_capacity(MAX_FRAME);
        loop {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .filter(|remaining| !remaining.is_zero())
                .ok_or("MCP request deadline")?;
            self.stream
                .set_read_timeout(Some(remaining))
                .map_err(|e| e.to_string())?;
            let mut byte = [0];
            self.stream
                .read_exact(&mut byte)
                .map_err(|e| format!("MCP read: {e}"))?;
            if byte[0] == b'\n' {
                break;
            }
            if bytes.len() == MAX_FRAME {
                return Err("MCP request exceeds bounded frame".into());
            }
            bytes.push(byte[0]);
        }
        Ok(bytes)
    }
    fn frame(&mut self) -> Result<Value, String> {
        let frame: Value =
            serde_json::from_slice(&self.frame_bytes()?).map_err(|e| format!("MCP JSON: {e}"))?;
        if frame["jsonrpc"] != "2.0" || !frame.is_object() {
            return Err("MCP invalid JSON-RPC frame".into());
        }
        Ok(frame)
    }
    fn request_id(frame: &Value) -> Result<Value, String> {
        let id = frame.get("id").ok_or("MCP request missing ID")?;
        if id.as_i64().is_none() && !id.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 64) {
            return Err("MCP invalid bounded request ID".into());
        }
        Ok(id.clone())
    }
    fn response(&mut self, response: Value) -> Result<usize, String> {
        let mut bytes = serde_json::to_vec(&response).map_err(|e| e.to_string())?;
        if bytes.len() >= MAX_FRAME {
            return Err("MCP response exceeds bounded frame".into());
        }
        bytes.push(b'\n');
        self.stream
            .write_all(&bytes)
            .and_then(|_| self.stream.flush())
            .map_err(|e| format!("MCP response: {e}"))?;
        Ok(bytes.len())
    }
    fn result(&mut self, id: Value, result: Value) -> Result<usize, String> {
        self.response(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }
    fn refuse(&mut self, id: Value, code: i32, message: &str) -> Result<usize, String> {
        self.response(json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}))?;
        Err(message.into())
    }
    /// One bounded initialize/list/read encounter, no ongoing request loop.
    /// A completed read is not an action grant, nor permission for another read.
    fn present(&mut self, face: &Face) -> Result<usize, String> {
        if self.served
            || self.action.is_some()
            || face.basis.body_id.as_ref() != Some(&self.body)
            || face.identity != self.face_id
            || face.revision != self.face_revision
        {
            return Err("MCP Body or session mismatch".into());
        }
        self.served = true;
        let mut matching = face
            .properties
            .iter()
            .filter(|p| p.subject == self.subject && p.name == self.property);
        let fact = matching.next().ok_or("MCP selected property absent")?;
        if matching.next().is_some() {
            return Err("MCP selected property ambiguous".into());
        }
        let text = serde_json::to_string(&json!({
            "body":self.body, "face":face.identity, "revision":face.revision,
            "subject":fact.subject, "name":fact.name, "value":fact.value
        }))
        .map_err(|e| e.to_string())?;
        if text.len() > MAX_FRAME / 2 {
            return Err("MCP selected property exceeds bound".into());
        }
        let init = self.frame()?;
        let init_id = Self::request_id(&init)?;
        if init["method"] != "initialize" || !valid_resource_initialize(&init["params"]) {
            return self.refuse(init_id, -32602, "MCP invalid resource initialization");
        }
        self.result(
            init_id.clone(),
            json!({"protocolVersion":PROTOCOL,"capabilities":{"resources":{}},
            "serverInfo":{"name":"conduit-selected-resource","version":"1"}}),
        )?;
        let ready = self.frame()?;
        if ready["method"] != "notifications/initialized" || ready.get("id").is_some() {
            return Err("MCP initialization notification required".into());
        }
        let list = self.frame()?;
        let list_id = Self::request_id(&list)?;
        if list_id == init_id
            || list["method"] != "resources/list"
            || !list["params"]["cursor"].is_null()
        {
            return self.refuse(list_id, -32601, "MCP selected resource listing required");
        }
        self.result(list_id.clone(), json!({"resources":[{"uri":RESOURCE_URI,"name":"Selected Face fact","mimeType":"application/json"}]}))?;
        let read = self.frame()?;
        let read_id = Self::request_id(&read)?;
        if read_id == init_id
            || read_id == list_id
            || read["method"] != "resources/read"
            || read["params"]["uri"] != RESOURCE_URI
        {
            return self.refuse(
                read_id,
                -32602,
                "MCP unexposed resource or repeated request",
            );
        }
        self.result(
            read_id,
            json!({"contents":[{"uri":RESOURCE_URI,"mimeType":"application/json","text":text}]}),
        )
    }
}

impl StdHost {
    /// Select one local connection and one readable semantic fact. The caller
    /// is trusted owner preparation, not an MCP request handler. No public
    /// listener or external endpoint is created.
    pub fn attach_mcp_resource_mask(
        &mut self,
        stream: UnixStream,
        face: &Face,
        subject: String,
        property: String,
    ) -> Result<(), String> {
        if subject.is_empty()
            || subject.len() > 256
            || property.is_empty()
            || property.len() > 128
            || face
                .properties
                .iter()
                .filter(|p| p.subject == subject && p.name == property)
                .count()
                != 1
        {
            return Err("MCP selected property absent, ambiguous or unbounded".into());
        }
        self.attach_selected_mcp(stream, face, subject, property, None)
    }

    fn attach_selected_mcp(
        &mut self,
        stream: UnixStream,
        face: &Face,
        subject: String,
        property: String,
        action: Option<FaceAction>,
    ) -> Result<(), String> {
        self.kernel_resources.require_reference_reconfiguration()?;
        if self.terminal_attachment.is_some()
            || self.mcp_attachment.is_some()
            || !self.kernel_resources.is_idle()
        {
            return Err("MCP requires an idle unattached Host and bounded selected fact".into());
        }
        face.validate()
            .map_err(|error| format!("MCP selected Face: {error:?}"))?;
        let body = face
            .basis
            .body_id
            .clone()
            .ok_or("MCP selected Face has no Body")?;
        stream
            .set_read_timeout(Some(DEADLINE))
            .map_err(|e| e.to_string())?;
        stream
            .set_write_timeout(Some(DEADLINE))
            .map_err(|e| e.to_string())?;
        if !crate::hosted_terminal_mask_host::peer_is_live(&stream)? {
            return Err("MCP attachment peer closed".into());
        }
        let (capabilities, resources) = if action.is_some() {
            (mcp::action_capabilities(), mcp::action_resources())
        } else {
            (mcp::capabilities(), mcp::resources())
        };
        let mut advertisement = self.advertisement.clone();
        if capabilities.iter().any(|offer| {
            advertisement
                .capabilities
                .iter()
                .any(|old| old.capability_id == offer.capability_id)
        }) || resources.iter().any(|offer| {
            advertisement
                .resources
                .iter()
                .any(|old| old.pool_id == offer.pool_id)
        }) {
            return Err("MCP selected provider offer conflicts".into());
        }
        advertisement.capabilities.extend(capabilities);
        advertisement.resources.extend(resources);
        advertisement.resources.sort();
        crate::normalize_capability_offers(&mut advertisement.capabilities)?;
        advertisement.offer_generation = mcp_generation(advertisement.offer_generation)?;
        let ledger = self.kernel_resources.replacement_for(&advertisement)?;
        self.advance_retained_spoken_offer_generation(advertisement.offer_generation)?;
        self.advertisement = advertisement;
        self.kernel_resources = ledger;
        self.mcp_attachment = Some(SelectedMcpProvider {
            stream,
            body,
            face_id: face.identity.clone(),
            face_revision: face.revision,
            subject,
            property,
            served: false,
            action,
        });
        Ok(())
    }

    pub fn detach_mcp_resource_mask(&mut self) -> Result<(), String> {
        if self
            .mcp_attachment
            .as_ref()
            .is_some_and(|p| p.action.is_some())
        {
            return Err("MCP resource detachment cannot retire an action provider".into());
        }
        self.detach_selected_mcp_mask()
    }

    fn detach_selected_mcp_mask(&mut self) -> Result<(), String> {
        self.kernel_resources.require_reference_reconfiguration()?;
        if self.mcp_attachment.is_none() || !self.kernel_resources.is_idle() {
            return Err("MCP detachment requires an idle selected Host".into());
        }
        let mut advertisement = self.advertisement.clone();
        let (capabilities, resources) = if self
            .mcp_attachment
            .as_ref()
            .is_some_and(|p| p.action.is_some())
        {
            (mcp::action_capabilities(), mcp::action_resources())
        } else {
            (mcp::capabilities(), mcp::resources())
        };
        advertisement
            .capabilities
            .retain(|offer| !capabilities.contains(offer));
        advertisement
            .resources
            .retain(|offer| !resources.contains(offer));
        advertisement.offer_generation = mcp_generation(advertisement.offer_generation)?;
        let ledger = self.kernel_resources.replacement_for(&advertisement)?;
        self.advance_retained_spoken_offer_generation(advertisement.offer_generation)?;
        self.advertisement = advertisement;
        self.kernel_resources = ledger;
        self.mcp_attachment = None;
        Ok(())
    }

    pub fn mcp_resource_attachment_selected(&self) -> bool {
        self.mcp_attachment
            .as_ref()
            .is_some_and(|p| p.action.is_none())
    }

    pub fn mcp_resource_attachment_is_live(&self) -> Result<bool, String> {
        self.mcp_attachment
            .as_ref()
            .filter(|provider| provider.action.is_none())
            .map(|provider| crate::hosted_terminal_mask_host::peer_is_live(&provider.stream))
            .transpose()
            .map(|live| live.unwrap_or(false))
    }

    /// Owner-side sealing observes only the exact currently selected provider.
    pub fn prepare_mcp_resource_mask_plan(&self) -> Result<conduit_face::PlannedMaskPlot, String> {
        if !self.mcp_resource_attachment_is_live()? {
            return Err("MCP attachment unavailable".into());
        }
        mcp::HostedMcpMaskExecution::new_attached(&self.advertisement)
            .map(|execution| execution.planned_mask().clone())
            .map_err(|error| format!("plan MCP Mask: {error:?}"))
    }

    /// The ordinary checked Mask receives the exact authoritative Face.
    /// Availability is acknowledged only after a real bounded resource read
    /// response is flushed; a provider loss invalidates the offer generation.
    pub fn present_attached_mcp_resource(&mut self, face: &Face) -> Result<MaskShow, String> {
        let result = (|| {
            if !self.mcp_resource_attachment_is_live()? {
                return Err("MCP attachment unavailable".into());
            }
            let mut execution = mcp::HostedMcpMaskExecution::new_attached(&self.advertisement)
                .map_err(|e| format!("plan MCP Mask: {e:?}"))?;
            let prepared = execution
                .begin(&self.advertisement, face)
                .map_err(|e| format!("begin MCP Mask: {e:?}"))?;
            let bytes = self
                .mcp_attachment
                .as_mut()
                .ok_or("MCP provider missing")?
                .present(face)?;
            if !self.mcp_resource_attachment_is_live()? {
                return Err("MCP attachment closed before Show".into());
            }
            execution
                .complete(&self.advertisement, &prepared, bytes)
                .map_err(|e| format!("complete MCP Mask: {e:?}"))
        })();
        if result.is_err() && self.mcp_resource_attachment_selected() {
            self.detach_mcp_resource_mask()?;
        }
        result
    }
}
fn mcp_generation(current: OfferGeneration) -> Result<OfferGeneration, String> {
    current
        .0
        .checked_add(1)
        .map(OfferGeneration)
        .ok_or("MCP Host offer generation exhausted".into())
}

mod action;
pub use action::{AttachedMcpActionExecution, McpActionReturn};

#[cfg(test)]
mod tests;
