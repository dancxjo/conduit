//! Root attachment and inert replies for explicitly selected residence custody.
use super::{Owner, ResidenceCompletion};
use crate::durable_host::selected_host_configuration::body_residence::ResidenceSelection;
use std::{path::Path, sync::Arc};
impl Owner {
    pub(crate) fn attach_residence(
        &mut self,
        selection: Arc<ResidenceSelection>,
    ) -> Result<(), String> {
        if self.residence.is_some()
            || !selection.matches_host(self.host.advertisement())
            || !self
                .resident
                .as_ref()
                .is_some_and(|resident| selection.matches_resident(resident))
        {
            return Err(
                "residence custody differs from the actual Owner Host and retained Source".into(),
            );
        }
        self.residence = Some(selection);
        Ok(())
    }
    pub(crate) fn has_residence(&self) -> bool {
        self.residence.is_some()
    }
    pub(in crate::durable_host::owner) fn run_residence_json(
        &mut self,
        root: &Path,
        json: Option<String>,
        maximum_millis: u64,
        expected: super::super::residence_condition::ExpectedCurrent,
    ) -> Result<serde_json::Value, String> {
        let payload = json
            .map(|json| {
                if json.len() > 4096 {
                    return Err("residence JSON exceeds 4096 bytes".to_string());
                }
                serde_json::from_str::<serde_json::Value>(&json)
                    .map_err(|_| "residence input is not valid JSON".to_string())?;
                Ok(json.into_bytes())
            })
            .transpose()?;
        let condition = expected.checked(payload.is_some())?;
        let outcome = self.run_selected_residence_with_receipt(
            root,
            payload,
            maximum_millis,
            condition,
            None,
            |_, _| Ok(None),
        )?;
        let (completion, reference) = match &outcome.completion {
            ResidenceCompletion::Published(reference) => {
                ("published", Some(reference.encode().map_err(super::debug)?))
            }
            ResidenceCompletion::Recovered(reference) => (
                "recovered",
                reference
                    .as_ref()
                    .map(|r| r.encode())
                    .transpose()
                    .map_err(super::debug)?,
            ),
            ResidenceCompletion::MissingCommit => ("missing-commit", None),
        };
        Ok(serde_json::json!({
            "schema": "conduit.body/residence-result@1",
            "completion": completion,
            "reference": reference,
            "initial_current": outcome.initial_current,
            "committed_current": outcome.committed_current,
            "body_id": outcome.report.report().play.body_id,
            "play": outcome.report.report().play,
            "terminal": outcome.report.report().terminal,
            "failure": outcome.report.report().failure,
            "kernel_failure": outcome.report.report().kernel_failure.map(|failure| serde_json::json!({
                "code": failure.code.as_str(), "detail": failure.detail,
            })),
            "accepted_stop_request": outcome.accepted_stop_request,
            "cleanup_failure": outcome.report.report().cleanup_failure,
            "terminal_sign": outcome.report.report().terminal_sign,
        }))
    }
}
