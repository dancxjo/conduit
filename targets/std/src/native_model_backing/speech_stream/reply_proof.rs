use super::super::{
    profile::RUNTIME_SHA256, ryan_local::load_checkpoint, NativeBackingGrant, NativeCpuProfile,
};
use super::*;
use conduit_ai::{GeneratedReplyEvent, GeneratedTextChunk};
use conduit_tongues::{CommittedReplySpeech, ReplySpeechCommitter};
use serde::Deserialize;
use std::{fs, path::PathBuf};

#[derive(Deserialize)]
struct Assets {
    checkpoint: PathBuf,
    config: PathBuf,
    pronunciation_library: PathBuf,
    runtime_library: String,
}

#[test]
#[ignore = "requires reviewed local Ryan assets and the native worker"]
fn native_ryan_renews_one_segment_per_reply_without_resetting_pcm() {
    let manifest = std::env::var_os("CONDUIT_RYAN_PROOF_ASSETS").unwrap();
    let worker_path = PathBuf::from(std::env::var_os("CONDUIT_RYAN_PROOF_WORKER").unwrap());
    let assets: Assets = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
    let frontend = RyanSpeechFrontend::prepare(
        &assets.pronunciation_library,
        &fs::read(assets.config).unwrap(),
    )
    .unwrap();
    let worker = PreparedNativeSpeech::prepare(
        &worker_path,
        NativeCpuProfile {
            runtime_library: assets.runtime_library,
            runtime_sha256: RUNTIME_SHA256,
            maximum_calls: 3,
        },
        NativeBackingGrant {
            maximum_private_bytes: 256 * 1024 * 1024,
            maximum_fixed_mapping_bytes: 512 * 1024 * 1024,
        },
        &load_checkpoint(&assets.checkpoint).unwrap(),
        7,
    )
    .unwrap();
    let mut voice = PreparedRyanStream {
        frontend: SpeechFrontend::Reference(frontend),
        worker,
        identity: None,
        segments: 0,
        frames: 0,
        maximum_segments: 1,
        maximum_frames: 44_100,
        timeout: Duration::from_secs(15),
        pending: None,
        pending_synthesis: None,
        next_reply: 0,
        maximum_replies: 3,
        block: [0; conduit_std_offers::RYAN_REPLY_PCM_BLOCK_BYTES as usize],
    };
    let mut commit = ReplySpeechCommitter::prepare("pete/voice-proof".into()).unwrap();
    let mut endpoint = 0;
    for (reply, text) in ["Copper kite.", "Amber finch.", "Cobalt heron."]
        .into_iter()
        .enumerate()
    {
        let reply = reply as u64;
        let start = endpoint;
        let mut events = commit
            .accept(GeneratedReplyEvent::Delta {
                reply,
                chunk: GeneratedTextChunk::new(0, text.into()).unwrap(),
            })
            .unwrap();
        events.extend(
            commit
                .accept(GeneratedReplyEvent::Completed { reply })
                .unwrap(),
        );
        for event in events {
            let mut block = voice.next_reply_event(event, || false).unwrap();
            while let Some(bytes) = block {
                let (header, _) = PcmFrameHeader::decode_frame(bytes).unwrap();
                assert_eq!(header.start_frame, endpoint);
                endpoint += u64::from(header.frame_count);
                if endpoint == u64::from(header.frame_count) {
                    assert_eq!(
                        voice.advance_reply(CommittedReplySpeech::Completed { reply }, || false),
                        Err(RyanStreamFailure::InvalidInput)
                    );
                }
                block = voice.next(&[0], || false).unwrap();
            }
        }
        assert_eq!(voice.next_reply, reply + 1);
        assert!(endpoint > start);
        println!("Reply {reply} committed frames {start} through {endpoint}");
    }
    assert_eq!(voice.worker.unload_for_handoff().unwrap(), endpoint);
}
