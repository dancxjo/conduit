//! Controlled sample offers only. Synthetic consent, speaker and quality
//! facts have no meaning for a microphone or a participant.
use conduit_core::*;
use conduit_std_host::{
    hosted_microphone::{PlaybackEchoSummary, QualifiedRecognitionInterval},
    ExternalForeInput, StdHostConfig,
};
#[path = "../replan_common/expression.rs"]
#[allow(dead_code)]
mod installed;

pub struct Enrollment {
    case: installed::Case,
    program: conduit_plot::PortableExpressionProgram,
    accepted: [[Option<QualifiedRecognitionInterval>; 2]; 2],
    free_first: u64,
}

impl Enrollment {
    pub fn prepare() -> Self {
        let (case, program) = installed::case_for_source(
            StdHostConfig {
                host_id: "host/sample-policy".into(),
                boot_id: "boot/sample-policy".into(),
                offer_generation: OfferGeneration(1),
            },
            include_str!("../../../../plots/live-conversation/familiarity-sample.conduit"),
            "familiarity-sample",
            true,
        );
        Self {
            case,
            program,
            accepted: [[None; 2]; 2],
            free_first: 0,
        }
    }

    // The fixture supplies one ordered capture timeline, with up to two samples per
    // slot. A fresh request is evaluated before any model input is prepared.
    pub fn offer(
        &mut self,
        slot: usize,
        (consent, participant_bound): (bool, bool),
        source_bound: bool,
        interval: QualifiedRecognitionInterval,
        summary: PlaybackEchoSummary,
    ) -> String {
        let StructuredInfoTypeShape::Record { fields, .. } = self.program.input_type.shape() else {
            panic!()
        };
        let end = summary
            .first_capture_frame
            .checked_add(summary.capture_frames)
            .unwrap();
        let fields = fields
            .iter()
            .map(|field| {
                let value = match field.name() {
                    "consent_revision" | "current_consent_revision" => Some(5),
                    "gallery_generation" | "current_gallery_generation" => Some(1),
                    "first_frame" => Some(summary.first_capture_frame),
                    "end_frame" => Some(end),
                    "usable_frames" => Some(summary.capture_frames),
                    "minimum_usable_frames" => Some(16000),
                    "free_first" => Some(self.free_first),
                    "free_end" => Some(u64::MAX),
                    "retained_samples" => Some(self.accepted[slot].iter().flatten().count() as u64),
                    "sample_capacity" => Some(2),
                    _ => None,
                };
                let bytes = if let Some(n) = value {
                    encode_count(n).to_vec()
                } else {
                    vec![u8::from(match field.name() {
                        "local_enrollment_consent" => consent,
                        "unseen_lineage" => !self
                            .accepted
                            .iter()
                            .flatten()
                            .any(|entry| *entry == Some(interval)),
                        "playback_clear" => summary.playback_reference_frames == 0,
                        "source_bound" => source_bound,
                        "participant_bound" => participant_bound,
                        "sample_confirmed"
                        | "session_current"
                        | "compatible_profile"
                        | "live_external_speaker"
                        | "single_speaker"
                        | "quality_passed"
                        | "history_complete" => true,
                        other => panic!("unexpected evidence {other}"),
                    })]
                };
                StructuredFieldValue::new(
                    field.name(),
                    StructuredInfoValue::leaf(field.value_type().clone(), bytes).unwrap(),
                )
                .unwrap()
            })
            .collect();
        let bytes = StructuredInfoValue::record(self.program.input_type.clone(), fields)
            .unwrap()
            .canonical_bytes()
            .unwrap();
        let mut outputs = installed::Outputs::default();
        let report = self
            .case
            .host
            .run_external_plot_to(
                self.case.previous.fragments[0].clone(),
                &[ExternalForeInput {
                    front_port_id: "evidence".into(),
                    track: ConnectionTrack::Payload,
                    bytes,
                }],
                &mut outputs,
                &mut std::io::sink(),
                &mut installed::NoTimer,
            )
            .unwrap();
        assert!(matches!(
            report.observations.last().map(|o| &o.kind),
            Some(ObservationKind::PlanTerminal {
                disposition: TerminalDisposition::Completed
            })
        ));
        let [delivery] = outputs.0.as_slice() else {
            panic!()
        };
        assert_eq!(delivery.front_port_id.as_str(), "decision");
        assert_eq!(delivery.track, ConnectionTrack::Payload);
        let value = StructuredInfoValue::from_canonical_bytes(&delivery.bytes).unwrap();
        let StructuredInfoValueShape::Variant { tag, .. } = value.shape() else {
            panic!()
        };
        if tag == "eligible" {
            *self.accepted[slot]
                .iter_mut()
                .find(|item| item.is_none())
                .unwrap() = Some(interval);
            self.free_first = end;
        }
        tag.into()
    }
}
