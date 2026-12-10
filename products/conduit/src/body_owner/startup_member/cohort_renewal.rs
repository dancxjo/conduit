//! Require retained terminal and release evidence before readmission.
use super::{CohortSelection, CohortWorker, Owner};
use conduit_body::BodyPlayIdentity;
use serde_json::Value;

impl CohortSelection {
    pub(crate) fn validate_renewal_rendezvous(&self, renewals: u16) -> Result<(), String> {
        if self.renewal_rendezvous.len() != usize::from(renewals) {
            return Err("select one fresh rendezvous set per requested cohort renewal".into());
        }
        if renewals == 0 {
            return Ok(());
        }
        let now = crate::durable_host::current_time_millis()?;
        let mut seen = Vec::new();
        for member in &self.members {
            seen.push(&member.rendezvous);
        }
        for descriptors in &self.renewal_rendezvous {
            if descriptors.len() != self.members.len() {
                return Err("renewal rendezvous must cover every selected member".into());
            }
            for (member, descriptor) in self.members.iter().zip(descriptors) {
                descriptor
                    .validate(now)
                    .map_err(|_| "renewal rendezvous is invalid or expired")?;
                if !descriptor.candidates.iter().any(|candidate| {
                    candidate.candidate_id == member.candidate_id
                        && candidate.maximum_attempts == 1
                        && candidate.line_family
                            == conduit_body::RendezvousLineFamily::AuthenticatedTlsStream
                }) {
                    return Err("renewal rendezvous does not offer the selected carrier".into());
                }
                if seen.iter().any(|prior| prior.same_session(descriptor)) {
                    return Err("cohort renewal repeats a one-use rendezvous".into());
                }
                seen.push(descriptor);
            }
        }
        Ok(())
    }

    pub(crate) fn select_successor_rendezvous(&mut self) -> Result<(), String> {
        let descriptors = self
            .renewal_rendezvous
            .pop_front()
            .ok_or("cohort renewal has no selected successor rendezvous")?;
        if descriptors.len() != self.members.len() {
            return Err("renewal rendezvous differs from the selected member count".into());
        }
        for (member, descriptor) in self.members.iter_mut().zip(descriptors) {
            member.rendezvous = descriptor;
        }
        Ok(())
    }
}

impl CohortWorker {
    pub(crate) fn retained_renewal_boundary(
        &self,
        owner: &Owner,
        selection: &CohortSelection,
    ) -> bool {
        !self.stopped
            && !self.control.stop_requested()
            && owner.session.realization().is_none()
            && owner.last_execution.as_ref().is_some_and(|receipt| {
                confirmed_renewal_release(
                    receipt,
                    self.cohort.play(),
                    selection.renew_after_completion,
                )
            })
    }
}

fn confirmed_renewal_release(
    receipt: &Value,
    play: &BodyPlayIdentity,
    renew_after_completion: bool,
) -> bool {
    let deadline =
        receipt["disposition"] == "cancelled" && receipt["stop_reason"] == "service-deadline";
    let completion = renew_after_completion
        && receipt["disposition"] == "terminal"
        && receipt["stop_reason"].is_null()
        && receipt["progress"]["kernels_drained"] == true
        && receipt["progress"]["cords_terminal"] == true;
    (deadline || completion)
        && receipt["schema"] == "conduit.body/member-cohort-execution@1"
        && receipt["global_play"] == serde_json::json!(play)
        && receipt["members"].as_array().is_some_and(|members| {
            !members.is_empty() && members.iter().all(|member| member["release"] == "released")
        })
        && (receipt["resident"].is_null() || receipt["resident"]["release"] == "released")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[cfg(unix)]
    #[test]
    fn expired_current_rendezvous_is_refused_before_cohort_proposal() {
        let (root, mut owner) = super::super::super::super::service_workset_tests::fixture();
        let member = super::super::super::tests::selected(&mut owner, &root);
        let selection = serde_json::from_value(json!({
            "schema": "conduit.body/startup-member-cohort@1",
            "members": [member],
            "plots": [{"checked_plot_id": "plot/checked", "placements": [],
                "lines": [], "queue_items": 1, "queue_bytes": 8}],
        }))
        .unwrap();
        let before = owner.truth();
        let refusal = owner
            .start_cohort_service_run(&root, 100, &selection)
            .err()
            .expect("expired rendezvous must be refused");
        assert_eq!(refusal, "startup member rendezvous is invalid or expired");
        assert_eq!(owner.truth(), before);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn cohort_refuses_before_proposal_when_only_the_first_play_fits() {
        use super::super::super::super::super::state;
        let (root, mut owner) = super::super::super::super::service_workset_tests::fixture();
        let mut member = super::super::super::tests::selected(&mut owner, &root);
        let biography = owner.session.evidence().clone();
        let capacity = state::execution_history(&root).unwrap()["capacity"]
            .as_u64()
            .unwrap();
        for ordinal in 0..capacity - 3 {
            state::retain(
                &root,
                &biography,
                Some(&json!({"test_receipt": ordinal})),
                owner.admissions.as_ref(),
            )
            .unwrap();
        }
        state::require_execution_capacity_for(&root, 3).unwrap();

        let now = crate::durable_host::current_time_millis().unwrap();
        let mut candidate = member.rendezvous.candidates[0].clone();
        candidate.expires_at_millis = now + 60_000;
        member.rendezvous = conduit_body::RunningHostRendezvousDescriptor::new(
            vec![candidate.clone()],
            [21; 32],
            now,
        )
        .unwrap();
        let successor =
            conduit_body::RunningHostRendezvousDescriptor::new(vec![candidate], [22; 32], now)
                .unwrap();
        let selection: CohortSelection = serde_json::from_value(json!({
            "schema": "conduit.body/startup-member-cohort@1",
            "members": [member],
            "plots": [{"checked_plot_id": "plot/checked", "placements": [],
                "lines": [], "queue_items": 1, "queue_bytes": 8}],
            "renewal_rendezvous": [[successor]],
        }))
        .unwrap();

        selection.validate_renewal_rendezvous(1).unwrap();
        let before = owner.truth();
        let refusal = owner
            .start_cohort_service_run(&root, 100, &selection)
            .err()
            .expect("the requested cohort sequence exceeds the receipt budget");
        assert_eq!(refusal, "execution custody capacity exhausted before Play");
        assert_eq!(owner.truth(), before);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn successor_consumes_an_explicit_distinct_rendezvous() {
        let (root, mut owner) = super::super::super::super::service_workset_tests::fixture();
        let member = super::super::super::tests::selected(&mut owner, &root);
        let now = crate::durable_host::current_time_millis().unwrap();
        let mut candidate = member.rendezvous.candidates[0].clone();
        candidate.expires_at_millis = now + 30_000;
        let first = conduit_body::RunningHostRendezvousDescriptor::new(
            vec![candidate.clone()],
            [21; 32],
            now,
        )
        .unwrap();
        let successor =
            conduit_body::RunningHostRendezvousDescriptor::new(vec![candidate], [22; 32], now)
                .unwrap();
        let document = json!({
            "schema": "conduit.body/startup-member-cohort@1",
            "members": [member],
            "plots": [{"checked_plot_id": "plot/checked", "placements": [],
                "lines": [], "queue_items": 1, "queue_bytes": 8}],
        });
        let mut selection: CohortSelection = serde_json::from_value(document.clone()).unwrap();
        assert!(!selection.renew_after_completion);
        assert!(
            serde_json::to_value(&selection)
                .unwrap()
                .get("renew_after_completion")
                .is_none()
        );
        let mut requested = document;
        requested["renew_after_completion"] = json!(true);
        assert!(
            serde_json::from_value::<CohortSelection>(requested)
                .unwrap()
                .renew_after_completion
        );
        selection.members[0].rendezvous = first.clone();
        assert!(selection.validate_renewal_rendezvous(1).is_err());
        selection.renewal_rendezvous.push_back(vec![first]);
        assert!(selection.validate_renewal_rendezvous(1).is_err());
        selection.renewal_rendezvous[0] = vec![successor.clone()];
        selection.validate_renewal_rendezvous(1).unwrap();
        selection.select_successor_rendezvous().unwrap();
        assert!(selection.members[0].rendezvous == successor);
        selection.validate_renewal_rendezvous(0).unwrap();
        assert!(selection.select_successor_rendezvous().is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn renewal_requires_exact_deadline_and_confirmed_release() {
        let play: BodyPlayIdentity = serde_json::from_value(json!({
            "active_play_id": "play/fixture",
            "body_id": "body/fixture",
            "wake_id": "wake/fixture",
            "plan_id": "plan/fixture",
            "play_sequence": 1,
        }))
        .unwrap();
        let receipt = json!({
            "schema": "conduit.body/member-cohort-execution@1",
            "disposition": "cancelled",
            "stop_reason": "service-deadline",
            "global_play": play,
            "members": [{"release": "released"}],
            "resident": {"release": "released"},
        });
        assert!(confirmed_renewal_release(&receipt, &play, false));
        let mut completed = receipt.clone();
        completed["disposition"] = json!("terminal");
        completed["stop_reason"] = Value::Null;
        completed["progress"] = json!({"kernels_drained": true, "cords_terminal": true});
        assert!(!confirmed_renewal_release(&completed, &play, false));
        assert!(confirmed_renewal_release(&completed, &play, true));
        for field in ["kernels_drained", "cords_terminal"] {
            let mut pending = completed.clone();
            pending["progress"][field] = json!(false);
            assert!(!confirmed_renewal_release(&pending, &play, true));
        }
        for (field, value) in [
            ("stop_reason", json!("operator")),
            ("disposition", json!("interrupted")),
            ("members", json!([{"release": "unconfirmed"}])),
            ("resident", json!({"release": "unknown"})),
        ] {
            let mut refusal = completed.clone();
            refusal[field] = value;
            assert!(!confirmed_renewal_release(&refusal, &play, true), "{field}");
        }
        for (field, replacement) in [
            ("schema", json!("other")),
            ("disposition", json!("aborted-before-commit")),
            ("stop_reason", json!("operator")),
            ("global_play", json!(null)),
            ("members", json!([])),
            ("members", json!([{"release": "unknown"}])),
            ("resident", json!({"release": "unconfirmed"})),
        ] {
            let mut refusal = receipt.clone();
            refusal[field] = replacement;
            assert!(
                !confirmed_renewal_release(&refusal, &play, false),
                "{field}"
            );
        }
    }
}
