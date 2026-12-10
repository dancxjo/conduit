//! Require retained deadline and release evidence before readmission.
use super::{CohortWorker, Owner};
use conduit_body::BodyPlayIdentity;
use serde_json::Value;

impl CohortWorker {
    pub(crate) fn retained_clean_deadline(&self, owner: &Owner) -> bool {
        !self.stopped
            && !self.control.stop_requested()
            && owner.session.realization().is_none()
            && owner
                .last_execution
                .as_ref()
                .is_some_and(|receipt| confirmed_deadline_release(receipt, self.cohort.play()))
    }
}

fn confirmed_deadline_release(receipt: &Value, play: &BodyPlayIdentity) -> bool {
    receipt["schema"] == "conduit.body/member-cohort-execution@1"
        && receipt["disposition"] == "cancelled"
        && receipt["stop_reason"] == "service-deadline"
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
        assert!(confirmed_deadline_release(&receipt, &play));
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
            assert!(!confirmed_deadline_release(&refusal, &play), "{field}");
        }
    }
}
