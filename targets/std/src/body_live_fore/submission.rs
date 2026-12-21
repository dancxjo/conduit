//! Finite producer staging; queue acceptance is not document mutation.
use super::*;

impl BodyLiveForeQueue {
    pub fn submit(&self, canonical: &[u8]) -> Result<BodyLiveForeAdmission, String> {
        if self.control.stop_requested() {
            return Err("live Fore Play is cancelling".into());
        }
        self.validate_submission(canonical)?;
        self.stage_submission(|slot| {
            slot.clear();
            slot.extend_from_slice(canonical);
            Ok(())
        })
    }

    pub(super) fn validate_submission(&self, canonical: &[u8]) -> Result<(), String> {
        if canonical.len() > self.port.byte_capacity as usize {
            return Err("live Fore value exceeds its sealed byte bound".into());
        }
        if self.port.value_kind.as_str() == conduit_semantic_catalog::TEXT_EDIT_VALUE_KIND {
            conduit_semantic_catalog::TextEdit::decode(canonical)
                .map_err(|error| format!("document edit representation: {error:?}"))?;
        }
        if let Some(contract) = &self.port.value_contract {
            contract
                .validate(canonical)
                .map_err(|error| format!("live Fore value contract: {error:?}"))?;
        } else {
            conduit_core::validate_primitive_info(self.port.value_kind.as_str(), canonical)
                .map_err(|error| format!("live Fore value kind: {error:?}"))?;
        }
        if self.initial.is_some()
            && self.port.value_kind.as_str() == conduit_todo_plot::TODO_COMMAND_INFO_ID
        {
            conduit_todo_plot::TodoCommand::decode_info(canonical)
                .map_err(|error| format!("waiting checkpoint command: {error:?}"))?;
        }
        Ok(())
    }

    /// The free slot remains private until encoding and ledger admission succeed.
    pub(super) fn stage_submission(
        &self,
        stage: impl FnOnce(&mut Vec<u8>) -> Result<(), String>,
    ) -> Result<BodyLiveForeAdmission, String> {
        if self.control.stop_requested() {
            return Err("live Fore Play is cancelling".into());
        }
        let mut state = self.state.lock().expect("live Fore queue lock poisoned");
        if state.play.is_none()
            && self.port.value_kind.as_str() == conduit_face::FACE_INTERACTION_VALUE_KIND
        {
            return Err("FaceInteraction ingress requires a started Body Play".into());
        }
        if self.initial.is_some() && state.play.is_none() {
            return Err(if self.fragment_id.is_some() {
                "seeded live Fore input requires a started Play"
            } else {
                "waiting checkpoint command requires a started Body Play"
            }
            .into());
        }
        if state.close_requested || state.kernel_closed || state.play_terminal {
            return Err("live Fore input is closed".into());
        }
        if state.submitted == self.maximum_items {
            return Err("live Fore selected item bound is exhausted".into());
        }
        let Some(&index) = state.free.last() else {
            return Ok(BodyLiveForeAdmission::Full);
        };
        stage(&mut state.slots[index])?;
        state.free.pop();
        let sequence = u64::from(state.submitted);
        state.queued.push_back(index);
        state.submitted += 1;
        drop(state);
        self.control.signal_activity();
        Ok(BodyLiveForeAdmission::Accepted { sequence })
    }
}
