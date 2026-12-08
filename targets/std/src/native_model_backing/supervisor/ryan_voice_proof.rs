//! Render two finite utterances through Conduit's native Ryan worker into a WAV fixture.
use super::*;
use crate::native_model_backing::{
    profile::RUNTIME_SHA256, ryan_local::load_checkpoint, speech_frontend::RyanSpeechFrontend,
};
use conduit_audio::{PcmChannelLayout, PcmSampleRepresentation, PCM_FRAME_HEADER_ENCODED_LEN};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Deserialize)]
struct Assets {
    checkpoint: PathBuf,
    config: PathBuf,
    pronunciation_library: PathBuf,
    runtime_library: String,
}

#[test]
#[ignore = "requires the reviewed Ryan checkpoint, phonemizer, runtime and native worker"]
fn reviewed_ryan_workers_handoff_contiguous_pcm() {
    let manifest = PathBuf::from(std::env::var_os("CONDUIT_RYAN_PROOF_ASSETS").unwrap());
    let worker = PathBuf::from(std::env::var_os("CONDUIT_RYAN_PROOF_WORKER").unwrap());
    let output = PathBuf::from(std::env::var_os("CONDUIT_RYAN_PROOF_WAV").unwrap());
    let assets: Assets = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
    let config = fs::read(&assets.config).unwrap();
    let frontend = RyanSpeechFrontend::prepare(&assets.pronunciation_library, &config).unwrap();
    let checkpoint = load_checkpoint(&assets.checkpoint).unwrap();
    const RATE: u32 = 22_050;
    const MAX_FRAMES: u64 = 16 * RATE as u64;
    let mut pcm = Vec::with_capacity(MAX_FRAMES as usize * 2);
    let mut block = [0; conduit_std_offers::RYAN_PCM_BLOCK_BYTES as usize];
    let mut tokens = [0; TOKEN_LIMIT];
    let mut frames = 0;
    let mut resume_frame = 0;
    let mut largest_block = 0;
    let mut utterance_frames = Vec::with_capacity(2);
    for text in ["Cobalt heron.", "Amber finch."] {
        let mut session = PreparedNativeSpeech::prepare_at(
            &worker,
            NativeCpuProfile {
                runtime_library: assets.runtime_library.clone(),
                runtime_sha256: RUNTIME_SHA256,
                maximum_calls: 1,
            },
            NativeBackingGrant {
                maximum_private_bytes: 256 * 1024 * 1024,
                maximum_fixed_mapping_bytes: 512 * 1024 * 1024,
            },
            &checkpoint,
            7,
            resume_frame,
        )
        .unwrap();
        let backing = session.ledger().unwrap();
        println!(
            "Ryan native backing private={} image_mappings={} other_mappings={} host_pcm_exchange={}",
            backing.private_bytes,
            backing.image_mapping_bytes,
            backing.other_mapping_bytes,
            PreparedNativeSpeech::pcm_exchange_backing_bytes().unwrap(),
        );
        let start_frame = frames;
        let count = frontend.encode(text, &mut tokens).unwrap();
        session.begin(&tokens[..count]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while !session.poll().unwrap() {
            assert!(Instant::now() < deadline, "Ryan did not return a waveform");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(matches!(
            session.unload_for_handoff(),
            Err(Refusal::Protocol)
        ));
        while let Some(header) = session.write_next(&mut block).unwrap() {
            assert_eq!(header.sample_rate_hz, RATE);
            assert_eq!(header.layout, PcmChannelLayout::Mono);
            assert_eq!(
                header.representation,
                PcmSampleRepresentation::Signed16LittleEndian
            );
            assert_eq!(header.start_frame, frames);
            largest_block = largest_block.max(header.frame_count);
            frames += u64::from(header.frame_count);
            assert!(frames <= MAX_FRAMES);
            let end = PCM_FRAME_HEADER_ENCODED_LEN + header.payload_bytes() as usize;
            pcm.extend_from_slice(&block[PCM_FRAME_HEADER_ENCODED_LEN..end]);
            session.acknowledge_block(header).unwrap();
        }
        assert!(frames > start_frame);
        assert!(pcm[start_frame as usize * 2..]
            .iter()
            .any(|byte| *byte != 0));
        utterance_frames.push(frames - start_frame);
        resume_frame = session.unload_for_handoff().unwrap();
        assert_eq!(resume_frame, frames);
    }
    assert_eq!(largest_block, 100);
    write_wav(&output, RATE, &pcm);
    println!(
        "CONDUIT_RYAN_VOICE_PROOF={}",
        serde_json::json!({
            "proof_class": "native_checkpoint_worker_handoff_waveform",
            "sample_rate_hz": RATE,
            "frames": frames,
            "utterance_frames": utterance_frames,
            "largest_block_frames": largest_block,
            "pcm_sha256": format!("{:x}", Sha256::digest(&pcm)),
            "wav_sha256": format!("{:x}", Sha256::digest(fs::read(output).unwrap())),
        })
    );
}

fn write_wav(path: &Path, sample_rate: u32, pcm: &[u8]) {
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .unwrap();
    let length = u32::try_from(pcm.len()).unwrap();
    out.write_all(b"RIFF").unwrap();
    out.write_all(&(36 + length).to_le_bytes()).unwrap();
    out.write_all(b"WAVEfmt ").unwrap();
    out.write_all(&16_u32.to_le_bytes()).unwrap();
    out.write_all(&1_u16.to_le_bytes()).unwrap();
    out.write_all(&1_u16.to_le_bytes()).unwrap();
    out.write_all(&sample_rate.to_le_bytes()).unwrap();
    out.write_all(&(sample_rate * 2).to_le_bytes()).unwrap();
    out.write_all(&2_u16.to_le_bytes()).unwrap();
    out.write_all(&16_u16.to_le_bytes()).unwrap();
    out.write_all(b"data").unwrap();
    out.write_all(&length.to_le_bytes()).unwrap();
    out.write_all(pcm).unwrap();
    out.sync_all().unwrap();
}
