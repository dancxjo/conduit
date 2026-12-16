//! Withhold later model text until an ordinary committed Fore offers a prefix.
use super::*;
use crate::{BodyLiveForeAdmission, BodyLiveForeQueue, RunControl, RunControlRequestId, StdHost};
use conduit_core::PlanFragment;
use std::{sync::mpsc, time::Duration};

pub(super) fn assert_prefix_before_model_input_closes(mut host: StdHost, fragment: PlanFragment) {
    let control = RunControl::default();
    let queue = BodyLiveForeQueue::for_local_unseeded_flow_fragment(
        &fragment,
        "text",
        control.clone(),
        1,
        2,
    )
    .unwrap();
    assert_eq!(
        queue.submit(b"First sentence. Here is the").unwrap(),
        BodyLiveForeAdmission::Accepted { sequence: 0 }
    );
    let mut output = WithheldSuffix {
        queue: &queue,
        segments: Vec::new(),
        offers: std::cell::Cell::new(0),
    };

    std::thread::scope(|scope| {
        let (done, wait) = mpsc::channel::<()>();
        let control_ref = &control;
        scope.spawn(move || {
            if wait.recv_timeout(Duration::from_secs(5)).is_err() {
                let _ = control_ref.request_stop(
                    RunControlRequestId::new("proof/missing-early-speech-prefix").unwrap(),
                );
            }
        });
        let report = host.run_external_plot_live_to(
            fragment,
            &queue,
            &mut output,
            &mut std::io::sink(),
            &mut RecordingTimer { waits: Vec::new() },
            &control,
        );
        let _ = done.send(());
        let report = report.unwrap();
        assert!(matches!(
            report.observations.last().map(|event| &event.kind),
            Some(conduit_core::ObservationKind::PlanTerminal {
                disposition: conduit_core::TerminalDisposition::Completed
            })
        ));
    });
    assert_eq!(
        output.segments,
        [
            "First sentence. ",
            "Here is the rest of the second sentence."
        ]
    );
    assert_eq!(output.offers.get(), 4);
    assert!(queue.status().kernel_closed);
}

struct WithheldSuffix<'a> {
    queue: &'a BodyLiveForeQueue,
    segments: Vec<String>,
    offers: std::cell::Cell<usize>,
}

impl ExternalForeOutputAdapter for WithheldSuffix<'_> {
    fn ready(&self, _: &conduit_core::PortId, _: ConnectionTrack, _: usize) -> bool {
        self.offers.set(self.offers.get() + 1);
        self.offers.get() >= 3
    }

    fn deliver(&mut self, output: ExternalForeDelivery) -> Result<(), String> {
        if output.track != ConnectionTrack::Payload {
            return Ok(());
        }
        let segment = conduit_tongues::decode_speakable_segment(&output.bytes)
            .map_err(|error| format!("decode committed speech segment: {error:?}"))?;
        if self.segments.is_empty() {
            assert!(!self.queue.status().close_requested);
            assert_eq!(
                self.queue.submit(b" rest of the second sentence.")?,
                BodyLiveForeAdmission::Accepted { sequence: 1 }
            );
            self.queue.close()?;
        }
        assert_eq!(output.sequence as usize, self.segments.len());
        self.segments.push(segment.text);
        Ok(())
    }
}
