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
    use crate::kernel_preparation::ImageMemoryLease;
    use std::sync::atomic::Ordering;
    let grant = NativeBackingGrant {
        maximum_private_bytes: 256 * 1024 * 1024,
        maximum_fixed_mapping_bytes: 512 * 1024 * 1024,
    };
    let mut host = crate::StdHost::new();
    let mut bounds = crate::kernel_preparation::image_test_fixture::bounds();
    bounds.heap_arena_bytes = 800 * 1024 * 1024;
    host.kernel_resources.bind_image_bounds(&bounds).unwrap();
    let ledger = &host.kernel_resources;
    let memory = ledger.image_memory_observer();
    let baseline = memory.load(Ordering::Acquire);
    let worker_charge = PreparedNativeSpeech::worker_backing_bytes(grant).unwrap();
    let pcm_charge = PreparedNativeSpeech::pcm_exchange_backing_bytes().unwrap()
        + ImageMemoryLease::owned_backing_bytes();
    let profile = NativeCpuProfile {
        runtime_library: assets.runtime_library.clone(),
        runtime_sha256: RUNTIME_SHA256,
        maximum_calls: 1,
    };

    // Reservation failure releases the partial charge before a launch can occur.
    let blocker = ledger
        .fund_tick_preparation(
            bounds.heap_arena_bytes as usize - baseline - pcm_charge - worker_charge + 1,
        )
        .unwrap();
    let before_refusal = memory.load(Ordering::Acquire);
    assert!(PreparedNativeSpeech::prepare_funded_at(
        &worker,
        profile.clone(),
        grant,
        &checkpoint,
        7,
        0,
        ledger,
    )
    .err()
    .unwrap()
    .contains("capacity is unavailable"));
    assert_eq!(memory.load(Ordering::Acquire), before_refusal);
    drop(blocker);

    let missing = worker.with_extension("missing-proof-executable");
    assert!(!missing.exists());
    assert!(PreparedNativeSpeech::prepare_funded_at(
        &missing,
        profile.clone(),
        grant,
        &checkpoint,
        7,
        0,
        ledger,
    )
    .is_err());
    assert_eq!(memory.load(Ordering::Acquire), baseline);

    // This executable starts and exits before the native readiness handshake.
    let early_exit = Path::new("/bin/false");
    assert!(early_exit.is_file());
    assert!(PreparedNativeSpeech::prepare_funded_at(
        early_exit,
        profile.clone(),
        grant,
        &checkpoint,
        7,
        0,
        ledger,
    )
    .is_err());
    assert_eq!(memory.load(Ordering::Acquire), baseline);

    for text in ["Cobalt heron.", "Amber finch."] {
        let mut session = PreparedNativeSpeech::prepare_funded_at(
            &worker,
            profile.clone(),
            grant,
            &checkpoint,
            7,
            resume_frame,
            ledger,
        )
        .unwrap();
        assert_eq!(
            memory.load(Ordering::Acquire),
            baseline + worker_charge + pcm_charge
        );
        let backing = session.ledger().unwrap();
        println!(
            "Ryan native backing private={} image_mappings={} other_mappings={} host_pcm_exchange={}",
            backing.private_bytes,
            backing.image_mapping_bytes,
            backing.other_mapping_bytes,
            PreparedNativeSpeech::pcm_exchange_backing_bytes().unwrap(),
        );
        let start_frame = frames;
        let probe = crate::allocation_probe::begin();
        let prepared_frontend = frontend.clone();
        let count = prepared_frontend.encode(text, &mut tokens).unwrap();
        assert_eq!(probe.finish_bytes(), 0);
        println!(
            "Ryan prepared frontend inline={} Rust heap per utterance=0",
            std::mem::size_of_val(&prepared_frontend)
        );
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
        assert_eq!(memory.load(Ordering::Acquire), baseline + pcm_charge);
        drop(session);
        assert_eq!(memory.load(Ordering::Acquire), baseline);
    }
    assert_eq!(largest_block, 100);
    println!("Ryan worker reservation={worker_charge} host PCM reservation={pcm_charge} returned to baseline");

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

#[test]
#[ignore = "requires the reviewed Ryan checkpoint, phonemizer, runtime and native worker"]
fn reviewed_ryan_one_worker_completes_twelve_varied_segments() {
    let manifest = PathBuf::from(std::env::var_os("CONDUIT_RYAN_PROOF_ASSETS").unwrap());
    let worker = PathBuf::from(std::env::var_os("CONDUIT_RYAN_PROOF_WORKER").unwrap());
    let assets: Assets = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
    let config = fs::read(&assets.config).unwrap();
    let frontend = RyanSpeechFrontend::prepare(&assets.pronunciation_library, &config).unwrap();
    let checkpoint = load_checkpoint(&assets.checkpoint).unwrap();
    let limits = NativeBackingGrant {
        maximum_private_bytes: 352 * 1024 * 1024,
        maximum_fixed_mapping_bytes: 512 * 1024 * 1024,
    };
    let mut host = crate::StdHost::new();
    let mut bounds = crate::kernel_preparation::image_test_fixture::bounds();
    bounds.heap_arena_bytes = 2 * 1024 * 1024 * 1024;
    host.kernel_resources.bind_image_bounds(&bounds).unwrap();
    let ledger = &host.kernel_resources;
    let memory = ledger.image_memory_observer();
    use crate::kernel_preparation::ImageMemoryLease;
    use std::sync::atomic::Ordering;
    let baseline = memory.load(Ordering::Acquire);
    let worker_charge = PreparedNativeSpeech::worker_backing_bytes(limits).unwrap();
    let pcm_charge = PreparedNativeSpeech::pcm_exchange_backing_bytes().unwrap()
        + ImageMemoryLease::owned_backing_bytes();
    let profile = NativeCpuProfile {
        runtime_library: assets.runtime_library,
        runtime_sha256: RUNTIME_SHA256,
        maximum_calls: 12,
    };
    let below_measured_limit = NativeBackingGrant {
        maximum_private_bytes: 224 * 1024 * 1024,
        ..limits
    };
    let old = PreparedNativeSpeech::prepare_funded_at(
        &worker,
        profile.clone(),
        below_measured_limit,
        &checkpoint,
        7,
        0,
        ledger,
    )
    .err()
    .expect("the undersized private grant must refuse this measured worker");
    assert!(old.contains("InsufficientBacking"), "{old}");
    assert_eq!(memory.load(Ordering::Acquire), baseline);
    let blocker = ledger
        .fund_tick_preparation(
            bounds.heap_arena_bytes as usize - baseline - pcm_charge - worker_charge + 1,
        )
        .unwrap();
    let occupied = memory.load(Ordering::Acquire);
    let refusal = PreparedNativeSpeech::prepare_funded_at(
        &worker,
        profile.clone(),
        limits,
        &checkpoint,
        7,
        0,
        ledger,
    )
    .err()
    .expect("the aggregate ledger must refuse a grant one byte short");
    assert!(refusal.contains("capacity is unavailable"), "{refusal}");
    assert_eq!(memory.load(Ordering::Acquire), occupied);
    drop(blocker);
    let mut session = PreparedNativeSpeech::prepare_funded_at(
        &worker,
        profile,
        limits,
        &checkpoint,
        7,
        0,
        ledger,
    )
    .unwrap();
    assert_eq!(
        memory.load(Ordering::Acquire),
        baseline + worker_charge + pcm_charge
    );
    let backing = session.ledger().expect("prepared worker backing");
    println!(
        "Ryan admitted rehearsal private={} image_mappings={} other_mappings={}",
        backing.private_bytes, backing.image_mapping_bytes, backing.other_mapping_bytes,
    );
    let maximum_frames_per_segment = 16 * 22_050;
    let mut frame_cursor = 0;
    let mut tokens = [0; TOKEN_LIMIT];
    let mut block = [0; conduit_std_offers::RYAN_PCM_BLOCK_BYTES as usize];
    for (segment, text) in [
        "My name is Pete Oakesworth.",
        "I can answer questions about this conversation.",
        "I can explain which facts are available in this conversation.",
        "I can explain the facts, answer your question, and say which details are missing.",
        "I'm replying to your question.",
        "The recording has a short introduction and some questions about the conversation.",
        "My full name is Pete Oakesworth.",
        "There are no temperature readings in the information available to me.",
        "I can describe what you said and explain which details are still unavailable.",
        "I don't have that information.",
        "I will give a short answer and then explain the reason using the facts available.",
        "We can continue when you are ready.",
    ]
    .into_iter()
    .enumerate()
    {
        let count = frontend.encode(text, &mut tokens).unwrap();
        let started = Instant::now();
        println!(
            "Ryan segment {} submitted with {} tokens",
            segment + 1,
            count
        );
        session.begin(&tokens[..count]).unwrap();
        loop {
            match session.poll_with_frame_limit(maximum_frames_per_segment) {
                Ok(true) => break,
                Ok(false) => {
                    assert!(started.elapsed() < Duration::from_secs(30));
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(error) => panic!("Ryan segment {} failed: {error:?}", segment + 1),
            }
        }
        let before = frame_cursor;
        while let Some(header) = session.write_next(&mut block).unwrap() {
            assert_eq!(header.start_frame(), frame_cursor);
            frame_cursor += u64::from(header.frame_count());
            session.acknowledge_block(header).unwrap();
        }
        assert!((1..=maximum_frames_per_segment).contains(&(frame_cursor - before)));
        println!(
            "Ryan segment {} completed with {} tokens and {} frames",
            segment + 1,
            count,
            frame_cursor - before
        );
    }
    assert_eq!(session.unload_for_handoff().unwrap(), frame_cursor);
    drop(session);
    assert_eq!(memory.load(Ordering::Acquire), baseline);
}
