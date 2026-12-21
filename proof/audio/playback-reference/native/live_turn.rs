//! Bounded recognition round trip for the physical fixture.
//!
//! The authorized turn mode reads synthesized PCM, sends the derived clip,
//! then reads its provider result. Each packet begins with a little-endian
//! u32 byte count. Only the disposition and test counters leave on stderr.

use conduit_audio::{
    encode_contiguous_pcm_clip_into, PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation,
    MAXIMUM_PCM_CLIP_BYTES,
};
use conduit_std_host::{
    hosted_microphone::{
        PlaybackEchoEvidence, PlaybackEchoTurnDisposition, PlaybackEchoTurnLimits,
    },
    spoken_face_mask::ReaderCommand,
};
use std::io::{self, Read, Write};

pub(super) fn read_packet(input: &mut impl Read, maximum: usize) -> io::Result<Vec<u8>> {
    let mut length = [0; 4];
    input.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length) as usize;
    if length == 0 || length > maximum {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "fixture packet extent",
        ));
    }
    let mut bytes = vec![0; length];
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}

pub(super) fn exchange(
    recognition_pcm: &[u8],
    evidence: &PlaybackEchoEvidence,
    reply: Option<&mut super::live_output::FixtureSpeechOutput>,
    microphone: &super::FixturePcm,
    follow_up: bool,
) -> io::Result<()> {
    let mut session = None;
    let mut reply = reply;
    let (played, captured) = run_turn(
        recognition_pcm,
        evidence,
        reply.as_deref_mut(),
        microphone,
        &mut session,
    )?;
    if follow_up {
        if !played {
            return Err(io::Error::other(
                "first recognized turn did not play a clock reading",
            ));
        }
        let summary = evidence.summary();
        let follow_up_start = summary.first_capture_frame + summary.capture_frames + captured;
        eprintln!("OVERLAP_FOLLOW_UP_READY {follow_up_start}");
        let (pcm, follow_up_evidence) =
            super::live_capture::record_follow_up(microphone, follow_up_start)?;
        let (played, _) = run_turn(&pcm, &follow_up_evidence, reply, microphone, &mut session)?;
        if !played {
            return Err(io::Error::other("follow-up did not play a clock reading"));
        }
    }
    Ok(())
}

fn run_turn(
    recognition_pcm: &[u8],
    evidence: &PlaybackEchoEvidence,
    reply: Option<&mut super::live_output::FixtureSpeechOutput>,
    microphone: &super::FixturePcm,
    session: &mut Option<conduit_std_host::spoken_face_mask::SpokenFaceSession>,
) -> io::Result<(bool, u64)> {
    let summary = evidence.summary();
    let header = PcmFrameHeader::new(
        PcmSampleRepresentation::Signed16LittleEndian,
        16_000,
        PcmChannelLayout::Mono,
        1,
        summary.capture_stream,
        summary.first_capture_frame,
        false,
    )
    .unwrap();
    let mut clip = vec![0; MAXIMUM_PCM_CLIP_BYTES];
    let length = encode_contiguous_pcm_clip_into(header, recognition_pcm, &mut clip).unwrap();
    let clip = &clip[..length];
    let bound = evidence.bind_recognition_clip(clip).unwrap();
    std::thread::scope(|scope| {
        let task = scope.spawn(move || route_result(clip, &bound, reply, session));
        let mut capture = super::live_capture::CaptureContinuity::default();
        while !task.is_finished() {
            capture.observe(microphone, super::live_capture::speaker_running())?;
        }
        let played = task.join().expect("fixture reply task panicked")?;
        let captured = capture.finish(microphone, played)?;
        Ok((played, captured))
    })
}

fn route_result(
    clip: &[u8],
    bound: &conduit_std_host::hosted_microphone::BoundPlaybackEcho,
    reply: Option<&mut super::live_output::FixtureSpeechOutput>,
    session: &mut Option<conduit_std_host::spoken_face_mask::SpokenFaceSession>,
) -> io::Result<bool> {
    let playback_selected = reply.is_some();
    let mut output = io::stdout().lock();
    output.write_all(&(clip.len() as u32).to_le_bytes())?;
    output.write_all(clip)?;
    output.flush()?;
    drop(output);
    let result = read_packet(
        &mut io::stdin().lock(),
        conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES,
    )?;
    // This fixed setting belongs to the room fixture. Product preparation
    // must select limits for its actual equipment and acoustic profile.
    let limits = PlaybackEchoTurnLimits {
        minimum_projected_frames: 1_600,
        minimum_projected_power_permille: 950,
        maximum_residual_power_permille: 180,
        minimum_addressing_residual_power_permille: 750,
    };
    let turn = limits.route(&result, bound).unwrap();
    assert!(std::ptr::eq(turn.recognition, result.as_slice()));
    let disposition = match turn.disposition {
        PlaybackEchoTurnDisposition::NoSpeech => "no-speech",
        PlaybackEchoTurnDisposition::EchoCorrelated => "echo-correlated",
        PlaybackEchoTurnDisposition::UnresolvedPlaybackOverlap => "unresolved-playback-overlap",
        PlaybackEchoTurnDisposition::EligibleForAddressing => "eligible-for-addressing",
    };
    let committed = turn.user_event().map(|encoded| {
        let event = conduit_tongues::decode_recognition_event(encoded).unwrap();
        conduit_tongues::committed_user_message(&event)
            .unwrap()
            .unwrap()
    });
    let time_question = committed.is_some_and(|message| {
        ReaderCommand::requested_reading(&message.text) == Some(ReaderCommand::ReadCurrentTime)
    });
    let (admitted, clock_reading) =
        super::live_face::route(&turn, super::wall_millis() as u64, reply, session);
    assert_eq!(admitted, turn.user_event().is_some());
    eprintln!("OVERLAP_CLOCK {clock_reading}");
    eprintln!("OVERLAP_TURN {disposition} {admitted} {time_question}");
    Ok(playback_selected && clock_reading)
}
