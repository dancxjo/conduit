//! Shared owner/worker custody for one selected native Chat interaction queue.
use super::{ChatInteractionHost, HostCallRequest};
use crate::{BodyLiveForeAdmission, BodyLiveForeQueue};
use conduit_chat::{copy_admitted_chat_message, ChatSubmissionRefusal};
use conduit_face::{
    Face, FaceInteraction, FaceInteractionDisposition, FaceInteractionLedger, MaskShow,
};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct PreparedChatReceipts {
    queue: BodyLiveForeQueue,
    custody: Arc<Mutex<ReceiptCustody>>,
}

struct ReceiptCustody {
    ledger: FaceInteractionLedger,
    request_names: Vec<Option<String>>,
}

impl PreparedChatReceipts {
    pub fn prepare(queue: BodyLiveForeQueue, receipt_scope: &str) -> Result<Self, String> {
        if queue.port().value_kind.as_str() != conduit_face::FACE_INTERACTION_VALUE_KIND
            || receipt_scope.is_empty()
            || receipt_scope.len() > conduit_face::MAX_FACE_ID_BYTES - 6
        {
            return Err(
                "Chat receipt custody requires a bounded interaction route and scope".into(),
            );
        }
        let maximum = usize::from(queue.maximum_items());
        let ledger = FaceInteractionLedger::new_with_prepared_evidence(1, maximum, 1)
            .map_err(|error| format!("prepare Chat receipt custody: {error:?}"))?;
        let request_names = (0..maximum)
            .map(|ordinal| Some(format!("{receipt_scope}/{ordinal}")))
            .collect();
        Ok(Self {
            queue,
            custody: Arc::new(Mutex::new(ReceiptCustody {
                ledger,
                request_names,
            })),
        })
    }

    pub fn prepare_cohort_fragment(
        fragment: &conduit_core::PlanFragment,
        front: &str,
        control: crate::RunControl,
        receipt_scope: &str,
    ) -> Result<Self, String> {
        let queue = BodyLiveForeQueue::for_local_unseeded_flow_fragment(
            fragment,
            front,
            control,
            1,
            conduit_face::MAX_RETAINED_INTERACTION_EVIDENCE
                .try_into()
                .map_err(|_| "Chat receipt count exceeds the live Fore budget")?,
        )?;
        if queue.port().item_capacity != 1
            || queue.port().byte_capacity as usize != conduit_face::MAX_FACE_INTERACTION_BYTES
        {
            return Err("cohort Chat interaction queue differs from its sealed bounds".into());
        }
        Self::prepare(queue, receipt_scope)
    }

    pub fn mark_cohort_started(&self) {
        self.queue.mark_play_started();
    }

    pub fn mark_cohort_terminal(&self) {
        self.queue.mark_play_terminal();
    }

    /// Transfer only the current staged interaction. The caller holds the exact
    /// prepared fragment that owns the interaction Fore.
    pub fn feed_cohort_fragment(
        &self,
        runtime: &mut crate::InstalledRemoteFragment,
    ) -> Result<bool, String> {
        use conduit_kernel::scheduler::RemoteIngressOutcome;
        let result = self.queue.with_front(|front, _| {
            front
                .map(|(sequence, bytes)| {
                    runtime
                        .admit_local_fore_input(&self.queue.port().front_port_id, sequence, bytes)
                        .map(|outcome| (sequence, outcome))
                })
                .transpose()
        })?;
        match result {
            Some((sequence, RemoteIngressOutcome::Accepted { sequence: accepted }))
                if sequence == accepted =>
            {
                self.queue.acknowledge(sequence)?;
                Ok(true)
            }
            Some((sequence, RemoteIngressOutcome::Full { sequence: pending }))
                if sequence == pending =>
            {
                Ok(false)
            }
            None => Ok(false),
            Some(_) => Err("cohort Chat input outcome differs from its expected sequence".into()),
        }
    }

    /// The owner supplies the current Face and its acknowledged Show. Queue
    /// acceptance and ledger admission remain atomic when either is pressured.
    pub fn submit(
        &self,
        face: &Face,
        show: &MaskShow,
        interaction: FaceInteraction,
    ) -> Result<BodyLiveForeAdmission, String> {
        let mut custody = self
            .custody
            .lock()
            .map_err(|_| "Chat receipt custody unavailable")?;
        self.queue
            .submit_face_interaction(&mut custody.ledger, face, show, interaction)
    }

    #[cfg(test)]
    pub(crate) fn into_ledger(self) -> FaceInteractionLedger {
        Arc::into_inner(self.custody)
            .expect("worker receipt clone has retired")
            .into_inner()
            .expect("Chat receipt custody was available")
            .ledger
    }
}

impl ChatInteractionHost for PreparedChatReceipts {
    fn copy_admitted_message(
        &self,
        delivered: &[u8],
        output: &mut [u8],
    ) -> Result<usize, ChatSubmissionRefusal> {
        let custody = self
            .custody
            .lock()
            .map_err(|_| ChatSubmissionRefusal::NoAdmittedInteraction)?;
        copy_admitted_chat_message(delivered, &custody.ledger, output)
    }

    fn complete_submission(&mut self, request: HostCallRequest) -> Result<(), String> {
        let mut custody = self
            .custody
            .lock()
            .map_err(|_| "Chat receipt custody unavailable")?;
        let operation_request_id = custody
            .request_names
            .get_mut(request.request.0 as usize)
            .and_then(Option::take)
            .ok_or("missing prepared Chat request name")?;
        custody
            .ledger
            .finish_front(FaceInteractionDisposition::Accepted {
                operation_request_id,
            })
            .map(|_| ())
            .map_err(|error| format!("retire Chat interaction: {error:?}"))
    }
}
