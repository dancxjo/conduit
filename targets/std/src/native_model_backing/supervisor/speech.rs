//! Owns the admitted worker and the single bounded speech exchange.

use super::{
    start_worker, NativeBackingGrant, NativeBackingRefusal as Refusal, NativeCpuProfile, Path,
    WorkerPipes,
};
use crate::native_model_backing::{
    profile::{RYAN_IMAGE, RYAN_MAXIMUM_WAVEFORM_FRAMES, RYAN_PROFILE},
    speech_pcm::NativeSpeechPcm,
    BackingLedger,
};
use conduit_ai::imported_onnx::ImportedOnnxResource;
use conduit_audio::PcmFrameHeader;

use crate::native_model_backing::speech_tokens::TOKEN_LIMIT;
const REQUEST_BYTES: usize = 2 + TOKEN_LIMIT * 8 + 12;
const WAVEFORM_BYTES: u32 = (RYAN_MAXIMUM_WAVEFORM_FRAMES * 2) as u32;

pub struct PreparedNativeSpeech {
    worker: Option<WorkerPipes>,
    pcm: NativeSpeechPcm,
    next: u32,
}

impl PreparedNativeSpeech {
    pub fn prepare(
        executable: &Path,
        profile: NativeCpuProfile,
        grant: NativeBackingGrant,
        resource: &ImportedOnnxResource,
        clock: u64,
    ) -> Result<Self, Refusal> {
        Self::prepare_at(executable, profile, grant, resource, clock, 0)
    }

    pub fn prepare_at(
        executable: &Path,
        profile: NativeCpuProfile,
        grant: NativeBackingGrant,
        resource: &ImportedOnnxResource,
        clock: u64,
        origin_frame: u64,
    ) -> Result<Self, Refusal> {
        let pcm = Self::prepare_pcm_exchange(clock, origin_frame)?;
        let worker = start_worker(
            executable,
            profile,
            grant,
            resource.resource().bytes(),
            RYAN_IMAGE,
            RYAN_PROFILE,
            Some("--ryan-medium"),
        )?;
        Ok(Self {
            worker: Some(worker),
            pcm,
            next: 1,
        })
    }

    /// Host heap for Ryan's prepared exchange, exclusive of the worker's
    /// private mappings, the frontend, and the surrounding Play.
    pub fn pcm_exchange_backing_bytes() -> Result<usize, Refusal> {
        NativeSpeechPcm::stream_backing_bytes(REQUEST_BYTES, WAVEFORM_BYTES)
    }

    fn prepare_pcm_exchange(clock: u64, origin_frame: u64) -> Result<NativeSpeechPcm, Refusal> {
        NativeSpeechPcm::prepare_stream(
            REQUEST_BYTES,
            22_050,
            clock,
            conduit_std_offers::AUDIO_CONVERT_PCM_INPUT_FRAMES_PER_BLOCK,
            WAVEFORM_BYTES,
            origin_frame,
        )
    }

    pub fn ledger(&self) -> Option<&BackingLedger> {
        self.worker.as_ref().map(|worker| &worker.ledger)
    }

    pub(in crate::native_model_backing) fn begin_reply(
        &mut self,
        maximum_reply_bytes: u32,
    ) -> Result<(), Refusal> {
        self.worker.as_ref().ok_or(Refusal::ProviderLost)?;
        self.pcm.begin_reply(maximum_reply_bytes)
    }

    pub fn begin(&mut self, tokens: &[i64]) -> Result<(), Refusal> {
        let worker = self.worker.as_ref().ok_or(Refusal::ProviderLost)?;
        if self.next > worker.maximum {
            return Err(Refusal::Capacity);
        }
        if tokens.is_empty()
            || tokens.len() > TOKEN_LIMIT
            || tokens.iter().any(|token| !(0..256).contains(token))
        {
            return Err(Refusal::InvalidInput);
        }
        let mut bytes = [0; REQUEST_BYTES];
        bytes[..2].copy_from_slice(&(tokens.len() as u16).to_le_bytes());
        let tokens_end = 2 + tokens.len() * 8;
        for (encoded, token) in bytes[2..tokens_end].chunks_exact_mut(8).zip(tokens) {
            encoded.copy_from_slice(&token.to_le_bytes());
        }
        bytes[tokens_end + 4..tokens_end + 8].copy_from_slice(&1.0f32.to_le_bytes());
        self.pcm.begin(self.next, &bytes[..tokens_end + 12])?;
        self.next += 1;
        Ok(())
    }

    pub fn poll(&mut self) -> Result<bool, Refusal> {
        self.poll_with_frame_limit(u64::MAX)
    }

    pub(in crate::native_model_backing) fn poll_with_frame_limit(
        &mut self,
        remaining_frames: u64,
    ) -> Result<bool, Refusal> {
        let worker = self.worker.as_mut().ok_or(Refusal::ProviderLost)?;
        let result = self
            .pcm
            .poll_with_frame_limit(&mut worker.input, &mut worker.output, remaining_frames)
            .map_err(|error| super::classify(&mut worker.child, error));
        if result.is_err() {
            let _ = self.unload();
        }
        result
    }

    pub(in crate::native_model_backing) fn pending_frames(&self) -> usize {
        self.pcm.pending_frames()
    }

    pub fn write_next(&self, output: &mut [u8]) -> Result<Option<PcmFrameHeader>, Refusal> {
        self.pcm.write_next(output)
    }

    pub fn acknowledge_block(&mut self, block: PcmFrameHeader) -> Result<(), Refusal> {
        self.pcm.acknowledge_block(block)
    }

    /// Retire a drained worker and return the committed endpoint for its replacement.
    pub fn unload_for_handoff(&mut self) -> Result<u64, Refusal> {
        let endpoint = self.pcm.drained_end_frame()?;
        self.unload()?;
        Ok(endpoint)
    }

    pub fn unload(&mut self) -> Result<(), Refusal> {
        self.pcm.retire();
        if let Some(WorkerPipes {
            mut child,
            input,
            output,
            ..
        }) = self.worker.take()
        {
            drop(input);
            drop(output);
            let _ = child.kill();
            child.wait().map_err(|_| Refusal::Io)?;
        }
        Ok(())
    }
}

impl Drop for PreparedNativeSpeech {
    fn drop(&mut self) {
        let _ = self.unload();
    }
}

#[cfg(all(
    test,
    feature = "native-model-backing",
    target_os = "linux",
    target_arch = "x86_64",
    target_env = "gnu"
))]
#[path = "ryan_voice_proof.rs"]
mod ryan_voice_proof;

#[cfg(test)]
mod pcm_backing_tests {
    use super::*;
    use crate::kernel_preparation::ImageMemoryLease;
    use std::sync::atomic::Ordering;

    #[test]
    fn ryan_pcm_exchange_matches_original_image_charge() {
        let mut host = crate::StdHost::new();
        let ledger = &mut host.kernel_resources;
        let expected = PreparedNativeSpeech::pcm_exchange_backing_bytes().unwrap();
        let charge = expected + ImageMemoryLease::owned_backing_bytes();
        let mut bounds = crate::kernel_preparation::image_test_fixture::bounds();
        let mut baseline_host = crate::StdHost::new();
        baseline_host.kernel_resources.bind_image_bounds(&bounds).unwrap();
        let baseline = baseline_host.kernel_resources.image_memory_observer().load(Ordering::Acquire);
        let mut short = crate::StdHost::new();
        bounds.heap_arena_bytes = (baseline + charge - 1) as u64;
        short.kernel_resources.bind_image_bounds(&bounds).unwrap();
        assert!(short.kernel_resources.fund_tick_preparation(charge).is_err());

        bounds.heap_arena_bytes = (baseline + charge) as u64;
        ledger.bind_image_bounds(&bounds).unwrap();
        let observer = ledger.image_memory_observer();
        assert_eq!(observer.load(Ordering::Acquire), baseline);
        let lease = ledger.fund_tick_preparation(charge).unwrap();
        assert!(ledger.fund_tick_preparation(ImageMemoryLease::owned_backing_bytes()).is_err());
        let probe = crate::allocation_probe::begin();
        let pcm = PreparedNativeSpeech::prepare_pcm_exchange(1, 0).unwrap();
        let requested = probe.finish_bytes();
        assert_eq!(requested, expected);
        println!("Ryan PCM exchange requested={requested} charge={charge}");
        drop(pcm);
        drop(lease);
        assert_eq!(observer.load(Ordering::Acquire), baseline);
    }
}
