//! The selected owner releases a document only after a committed reference
//! and a completed terminal from the same Play.
use super::*;
use crate::{
    CommittedForeValue, ExternalForeDelivery, ExternalForeInput, ExternalForeOutputAdapter,
    RunControl, StdRunReport, ThreadTimer,
};
use conduit_semantic_catalog::{TextDocument, MAXIMUM_TEXT_DOCUMENT_BYTES};

pub struct OpenedDocument {
    pub(super) stamp: directory::FileStamp,
    /// Identity of this import. No continuity across independent Opens is implied.
    pub document_id: String,
    pub report: StdRunReport,
    pub reference: conduit_data::DataReference,
    document: Box<[u8]>,
    _residence: Arc<Mutex<State>>,
}
impl OpenedDocument {
    pub fn document(&self) -> &[u8] {
        &self.document
    }
}
struct Receipt {
    port: &'static str,
    plan: PlanId,
    wire: Vec<u8>,
    play: Option<ActivePlayId>,
}
impl ExternalForeOutputAdapter for Receipt {
    fn deliver(&mut self, _: ExternalForeDelivery) -> Result<(), String> {
        Err("missing document commit".into())
    }
    fn deliver_committed(
        &mut self,
        w: CommittedForeValue<'_>,
        v: ExternalForeDelivery,
    ) -> Result<(), String> {
        let scope = w.scope();
        if self.play.is_some()
            || scope.play.plan_id != self.plan
            || w.sequence() != 0
            || scope.fore.front_port_id.as_str() != self.port
            || v.front_port_id != scope.fore.front_port_id
            || w.bytes() != v.bytes.as_ref()
            || w.bytes().len() > self.wire.capacity()
        {
            return Err("unexpected document commit".into());
        }
        self.wire.extend_from_slice(w.bytes());
        self.play = Some(scope.play.active_play_id.clone());
        Ok(())
    }
}

// Close the dispatch window even on unwinding. If the worker owns the lock
// it consumes the single attempt before touching the descriptor.
struct Dispatch<'a>(&'a Mutex<State>);
impl Drop for Dispatch<'_> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.0.try_lock() {
            state.armed = false;
            state.spent = true;
        }
    }
}

impl Transfer {
    pub(super) fn plan(&self, host: &StdHost) -> Result<Plan, OpenError> {
        planning::selected(host, &self.grant, self.request.len() as u32, self.output)
    }

    pub(super) fn dispatch(
        &mut self,
        host: &mut StdHost,
        plan: &Plan,
        control: &RunControl,
        port: &'static str,
    ) -> Result<(StdRunReport, Vec<u8>), OpenError> {
        let fragment = admit(
            host,
            plan,
            &self.grant,
            self.grant.subject_kind.as_str(),
            self.request.len() as u32,
            port,
            self.output,
        )?;
        let mut receipt = Receipt {
            port,
            plan: plan.plan_id.clone(),
            wire: Vec::with_capacity(self.output as usize),
            play: None,
        };
        {
            let mut state = self.state.try_lock().map_err(|_| OpenError::Replay)?;
            if state.spent || state.armed {
                return Err(OpenError::Replay);
            }
            state.armed = true;
        }
        let dispatch = Dispatch(&self.state);
        let result = host.run_external_plot_controlled_to(
            fragment.clone(),
            &[ExternalForeInput {
                front_port_id: "request".into(),
                track: ConnectionTrack::Payload,
                bytes: self.request.to_vec(),
            }],
            &mut receipt,
            &mut std::io::sink(),
            &mut ThreadTimer,
            control,
        );
        drop(dispatch);
        let mut state = self.state.try_lock().map_err(|_| OpenError::Uncommitted)?;
        if let Some(error) = state.failure.take() {
            return Err(error);
        }
        let report = result.map_err(OpenError::Runtime)?;
        let kernel = report.kernel.as_ref().ok_or(OpenError::Uncommitted)?;
        let terminal = report
            .observations
            .iter()
            .find(|o| {
                o.active_play_id.as_ref() == Some(&kernel.active_play_id)
                    && matches!(o.kind, ObservationKind::PlanTerminal { .. })
            })
            .ok_or(OpenError::Uncommitted)?;
        match terminal.kind {
            ObservationKind::PlanTerminal {
                disposition: TerminalDisposition::Completed,
            } => (),
            ObservationKind::PlanTerminal {
                disposition: TerminalDisposition::Cancelled { .. },
            } => return Err(OpenError::Cancelled),
            _ => return Err(OpenError::Uncommitted),
        }
        if receipt.play.as_ref() != Some(&kernel.active_play_id) {
            return Err(OpenError::Uncommitted);
        }
        Ok((report, receipt.wire))
    }
}
impl InstalledOpen {
    pub fn plan(&self, host: &StdHost) -> Result<Plan, OpenError> {
        self.transfer.plan(host)
    }
    pub fn request(&self) -> &[u8] {
        &self.transfer.request
    }
    pub fn reference_bytes(&self) -> u32 {
        self.transfer.output
    }

    /// Admit the single local request and its complete output before arming IO.
    pub fn run(
        &mut self,
        host: &mut StdHost,
        plan: &Plan,
        control: &RunControl,
    ) -> Result<OpenedDocument, OpenError> {
        let (report, wire) = self.transfer.dispatch(host, plan, control, "opened")?;
        let state = self
            .transfer
            .state
            .try_lock()
            .map_err(|_| OpenError::Uncommitted)?;
        let reference = conduit_data::DataReference::decode_for(&kind_id("value/text"), &wire)
            .map_err(|_| OpenError::Storage)?;
        let text = state
            .store
            .load_encoded(&wire)
            .map_err(|_| OpenError::Storage)?;
        let mut encoded = [0; MAXIMUM_TEXT_DOCUMENT_BYTES as usize];
        let n = TextDocument { revision: 0, text }
            .encode_into(&mut encoded)
            .map_err(|_| OpenError::InvalidText)?;
        Ok(OpenedDocument {
            stamp: self.stamp,
            document_id: self.transfer.document_id.clone(),
            report,
            reference,
            document: encoded[..n].into(),
            _residence: self.transfer.state.clone(),
        })
    }
}

fn admit<'a>(
    host: &StdHost,
    plan: &'a Plan,
    grant: &AuthorityGrant,
    kind: &str,
    input: u32,
    port_id: &str,
    output: u32,
) -> Result<&'a PlanFragment, OpenError> {
    if host.native_source_planning_grant() != Some(grant) {
        return Err(OpenError::Withdrawn);
    }
    let [fragment] = plan.fragments.as_slice() else {
        return Err(OpenError::Plan);
    };
    let [gear] = fragment.placements.as_slice() else {
        return Err(OpenError::Plan);
    };
    if !verify_plan(plan)
        || fragment.host_id != grant.host_id
        || fragment.boot_id != grant.boot_id
        || gear.capability_id != grant.capability_id
        || gear.kind_id.as_str() != kind
        || fragment.fore_ports.len() != 2
        || !fragment.connections.is_empty()
    {
        return Err(OpenError::Plan);
    }
    if gear.authority.len() != 1 || gear.authority[0].grant_id != grant.grant_id {
        return Err(OpenError::Permission);
    }
    for (direction, id, bytes) in [
        (PortDirection::Input, "request", input),
        (PortDirection::Output, port_id, output),
    ] {
        let port = fragment
            .fore_ports
            .iter()
            .find(|p| {
                p.direction == direction
                    && p.placement_id == gear.placement_id
                    && p.selected_line.is_none()
                    && p.track == ConnectionTrack::Payload
                    && p.front_port_id.as_str() == id
                    && p.gear_port_id.as_str() == id
            })
            .ok_or(OpenError::Plan)?;
        if port.item_capacity == 0 || port.byte_capacity < bytes {
            return Err(OpenError::Pressure);
        }
    }
    Ok(fragment)
}
