use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};
use conduit_body::{Body, BodyPlan, BodyPlotPlan, ResidentPlot};
use conduit_core::{BaseImplementationId, ConnectionTrack, PortDirection, TerminalDisposition};
use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};
use conduit_std_host::{
    body_execution::{BodyForeOutputAdapter, BodyRunRequest},
    hosted_wav_artifact::WavArtifactSelection,
    BodyLiveForeAdmission, BodyLiveForeQueue, ExternalForeDelivery, ExternalForeInput, RunControl,
    StdHost, ThreadTimer,
};
use std::{collections::BTreeMap, sync::mpsc, time::Duration};

#[test]
fn ordinary_body_converts_pcm_across_a_short_final_block() {
    std::thread::Builder::new()
        .stack_size(4 * 1024 * 1024)
        .spawn(check_body_conversion)
        .unwrap()
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
}

fn check_body_conversion() {
    let source = r#"plot convert (
        >> pcm: PcmFrames...|
        >> messages: ChatMessage...|
        stereo: PcmFrames...| >>
        words: Text...| >>
    ) {
        project: speech/committed-turn-to-text
        convert: audio/convert-pcm-stream
        messages >> project.message
        project.text >> words
        pcm >> convert.audio
        convert.converted >> stereo
    }."#;
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_semantic_catalog::install_sound_catalogs(&mut startup, &mut profiles).unwrap();
    conduit_text::install_text_catalogs(&mut startup, &mut profiles).unwrap();
    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut profiles).unwrap();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authoring = expand_canonical_plot_for_authoring(&checked, "convert", &profiles).unwrap();
    let mut host = StdHost::new();
    let boot = host.advertisement().boot_id.clone();
    let generation = host.advertisement().offer_generation;
    let temp = tempfile::tempdir().unwrap();
    let unused_wav = temp.path().join("unused.wav");
    host.attach_deterministic_speech_and_wav_artifact(
        WavArtifactSelection::new(&unused_wav, boot, generation).unwrap(),
    )
    .unwrap();
    let hosts = [host.advertisement().clone()];
    let placements =
        conduit_planner::default_expanded_placements(&authoring.expanded, &hosts).unwrap();
    let limits = BTreeMap::from([
        boundary(
            PortDirection::Input,
            "messages",
            conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES as u32,
        ),
        boundary(
            PortDirection::Output,
            "words",
            conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u32,
        ),
        boundary(
            PortDirection::Input,
            "pcm",
            conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_INPUT_BYTES,
        ),
        boundary(
            PortDirection::Output,
            "stereo",
            conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES,
        ),
    ]);
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &authoring,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 4096,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &limits,
    )
    .unwrap();
    let control = RunControl::default();
    assert!(
        BodyLiveForeQueue::for_conversation_audio_plan(&plan, control.clone(), 1, 1, 0).is_err()
    );
    let (speech, queue) =
        BodyLiveForeQueue::for_conversation_audio_plan(&plan, control.clone(), 1, 1, 1).unwrap();
    let words = "Pete, are you there?";
    let message =
        conduit_tongues::encode_committed_user_message(&conduit_tongues::CommittedUserMessage {
            turn_identity: "tongues/fixture/turn".into(),
            role: "user".into(),
            source: "committed-external-speech".into(),
            text: words.into(),
        })
        .unwrap();
    assert_eq!(
        speech.submit(&message).unwrap(),
        BodyLiveForeAdmission::Accepted { sequence: 0 }
    );
    speech.close().unwrap();
    let first = pcm(0, 25, 19);
    let second = pcm(25, 2, -20);
    assert!(queue.submit(b"malformed").is_err());
    assert_eq!(
        queue.submit(&first.bytes).unwrap(),
        BodyLiveForeAdmission::Accepted { sequence: 0 },
    );
    assert_eq!(
        queue.submit(&second.bytes).unwrap(),
        BodyLiveForeAdmission::Full
    );
    let body = Body::born(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
        1,
        "sign/pcm-born".into(),
    )
    .unwrap();
    let (_, wake) = body.wake(2, "sign/pcm-woke".into()).unwrap();
    let resident = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let body_plan = BodyPlan::seal(
        &wake,
        vec![BodyPlotPlan {
            plot: resident,
            plan,
        }],
    )
    .unwrap();
    let (ack, wait_for_output) = mpsc::channel();
    let mut output = Output {
        values: Vec::new(),
        first: Some(ack),
    };
    let producer_queue = queue.clone();
    let producer = std::thread::spawn(move || {
        wait_for_output
            .recv_timeout(Duration::from_secs(10))
            .unwrap();
        assert_eq!(
            producer_queue.submit(&second.bytes).unwrap(),
            BodyLiveForeAdmission::Accepted { sequence: 1 }
        );
        producer_queue.close().unwrap();
    });
    let report = host
        .run_body_plan_with_live_fore_to(
            BodyRunRequest {
                wake: &wake,
                plan: &body_plan,
                control: &control,
                keyboard: None,
            },
            &speech,
            &mut output,
            &mut std::io::sink(),
            &mut ThreadTimer,
        )
        .unwrap();
    assert_eq!(report.terminal, TerminalDisposition::Completed);
    producer.join().unwrap();
    let status = queue.status();
    assert_eq!(
        (status.queue_accepted, status.kernel_admitted, status.queued),
        (2, 2, 0)
    );
    assert!(status.close_requested && status.kernel_closed && status.play_terminal);
    let mut values = output.values.iter();
    let transcript = values
        .find(|delivery| delivery.front_port_id.as_str() == "words")
        .unwrap();
    assert_eq!(transcript.bytes.as_slice(), words.as_bytes());
    let stereo: Vec<_> = output
        .values
        .iter()
        .filter(|delivery| delivery.front_port_id.as_str() == "stereo")
        .collect();
    let [first, second] = stereo.as_slice() else {
        panic!("expected two stereo blocks");
    };
    let speech_status = report.live_fore_status.unwrap();
    assert_eq!(speech_status.kernel_admitted, 1);
    assert!(speech_status.kernel_closed && speech_status.play_terminal);
    for (delivery, start, frames, sample) in [(first, 0, 55, 19_i16), (second, 55, 4, -20)] {
        assert_eq!(delivery.front_port_id.as_str(), "stereo");
        let (header, payload) = PcmFrameHeader::decode_frame(&delivery.bytes).unwrap();
        assert_eq!(header.start_frame, start);
        assert_eq!(header.frame_count, frames);
        assert_eq!(header.sample_rate_hz, 48000);
        assert_eq!(header.layout, PcmChannelLayout::StereoLeftRight);
        assert!(payload.chunks_exact(2).all(|s| s == sample.to_le_bytes()));
    }
    assert!(!unused_wav.exists());
}

fn boundary(
    direction: PortDirection,
    name: &str,
    byte_capacity: u32,
) -> (ForeBoundaryKey, ConnectionQueueLimits) {
    (
        ForeBoundaryKey {
            direction,
            front_port_id: name.into(),
            track: ConnectionTrack::Payload,
        },
        ConnectionQueueLimits {
            item_capacity: 1,
            byte_capacity,
        },
    )
}

fn pcm(start: u64, frames: u16, sample: i16) -> ExternalForeInput {
    let bytes = PcmFrameHeader::new(
        PcmSampleRepresentation::Signed16LittleEndian,
        22050,
        PcmChannelLayout::Mono,
        frames,
        7,
        start,
        false,
    )
    .unwrap()
    .encode_frame(&sample.to_le_bytes().repeat(usize::from(frames)))
    .unwrap();
    ExternalForeInput {
        front_port_id: "pcm".into(),
        track: ConnectionTrack::Payload,
        bytes,
    }
}

struct Output {
    values: Vec<ExternalForeDelivery>,
    first: Option<mpsc::Sender<()>>,
}
impl BodyForeOutputAdapter for Output {
    fn deliver(&mut self, delivery: &ExternalForeDelivery) -> Result<(), String> {
        self.values.push(delivery.clone());
        if let Some(first) = self.first.take() {
            first.send(()).map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}
