//! One prepared effect worker. It executes only requests dispatched by the
//! kernel; it owns no cadence, Gear queue, retries, or cognitive policy.
use super::*;
#[cfg(target_os = "linux")]
use crate::{
    kernel_preparation::ImageMemoryLease,
    selected_native_source::{OwnedLinuxThread as EffectThread, OwnedLinuxThreadJoinFailure},
};
use std::sync::{
    Arc,
    mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
};
#[cfg(not(target_os = "linux"))]
use std::thread::JoinHandle as EffectThread;

#[cfg(target_os = "linux")]
const EFFECT_STACK_BYTES: u32 = 2 * 1024 * 1024;
#[cfg(target_os = "linux")]
const MAXIMUM_EFFECT_MAPPING_BYTES: u32 = EFFECT_STACK_BYTES + 64 * 1024;
const MAXIMUM_PLACEMENTS: usize = 8;

struct Slot {
    input: Vec<u8>,
    output: Vec<u8>,
    placement: usize,
    next_sequence: u64,
    terminal: LocalModelAdapterTerminal,
}
pub(super) struct Worker {
    placements: Arc<Vec<PlannedGear>>,
    submit: Option<SyncSender<Slot>>,
    completed: Receiver<Slot>,
    slot: Option<Slot>,
    thread: Option<EffectThread>,
    cancelled: bool,
    cancellation: generation_transport::Cancellation,
    pub(super) next_sequence: u64,
    #[cfg(target_os = "linux")]
    prepared_storage_lease: Option<ImageMemoryLease>,
}
impl Worker {
    pub(super) fn prepare(
        owner: &OllamaLocalModelAdapter,
        placements: &[PlannedGear],
    ) -> Result<Self, String> {
        Self::prepare_with_storage(
            owner,
            placements,
            #[cfg(target_os = "linux")]
            None,
        )
    }

    fn prepare_with_storage(
        owner: &OllamaLocalModelAdapter,
        placements: &[PlannedGear],
        #[cfg(target_os = "linux")] prepared_storage_lease: Option<ImageMemoryLease>,
    ) -> Result<Self, String> {
        let selected = placements
            .iter()
            .filter(|p| p.kind_id.as_str() == conduit_ai::LLM_GENERATE_FLOW_KIND);
        let (count, input, output) = funding_shape(selected.clone())?;
        #[cfg(target_os = "linux")]
        validate_prepared_storage(prepared_storage_lease.as_ref(), input, output)?;
        let mut admitted = Vec::with_capacity(count);
        admitted.extend(selected.cloned());
        Self::prepare_shared_with_storage(
            owner,
            Arc::new(admitted),
            input,
            output,
            #[cfg(target_os = "linux")]
            prepared_storage_lease,
        )
    }

    pub(super) fn prepare_shared(
        owner: &OllamaLocalModelAdapter,
        placements: &Arc<Vec<PlannedGear>>,
    ) -> Result<Self, String> {
        let (_, input, output) =
            funding_shape(placements.iter().filter(|placement| {
                placement.kind_id.as_str() == conduit_ai::LLM_GENERATE_FLOW_KIND
            }))?;
        Self::prepare_shared_with_storage(
            owner,
            Arc::clone(placements),
            input,
            output,
            #[cfg(target_os = "linux")]
            None,
        )
    }

    fn prepare_shared_with_storage(
        owner: &OllamaLocalModelAdapter,
        placements: Arc<Vec<PlannedGear>>,
        input: usize,
        output: usize,
        #[cfg(target_os = "linux")] prepared_storage_lease: Option<ImageMemoryLease>,
    ) -> Result<Self, String> {
        #[cfg(target_os = "linux")]
        validate_prepared_storage(prepared_storage_lease.as_ref(), input, output)?;
        // The bounded process-group profile is Unix-specific. Other hosted
        // profiles keep their existing publication-only cancellation behavior.
        let transport = if cfg!(unix) {
            Some(generation_transport::Transport::prepare(&owner.endpoint)?)
        } else {
            None
        };
        let cancellation = transport
            .as_ref()
            .map(generation_transport::Transport::cancellation)
            .unwrap_or_else(generation_transport::Cancellation::new);
        let adapter = Box::new(OllamaLocalModelAdapter {
            offer: owner.offer.clone(),
            endpoint: owner.endpoint.clone(),
            model_name: owner.model_name.clone(),
            next_request_sequence: owner.next_request_sequence,
            active_stream: None,
            generation_worker: None,
            generation_transport: transport,
        });
        let table = Arc::clone(&placements);
        let (submit, requests) = sync_channel::<Slot>(1);
        let (results, completed) = sync_channel(1);
        let run = move || {
            let mut adapter = adapter;
            while let Ok(mut slot) = requests.recv() {
                adapter.next_request_sequence =
                    adapter.next_request_sequence.max(slot.next_sequence);
                slot.terminal =
                    adapter.execute(&table[slot.placement], &slot.input, &mut slot.output);
                slot.next_sequence = adapter.next_request_sequence;
                if slot.output.len() > output {
                    slot.output.clear();
                    slot.terminal = LocalModelAdapterTerminal::InvalidStructuredResult;
                }
                if results.send(slot).is_err() {
                    break;
                }
            }
        };
        #[cfg(target_os = "linux")]
        let thread = EffectThread::spawn_bounded(
            EFFECT_STACK_BYTES,
            MAXIMUM_EFFECT_MAPPING_BYTES,
            move |_| run(),
        )
        .map_err(|e| format!("prepare bounded model effect worker: {e:?}"))?;
        #[cfg(not(target_os = "linux"))]
        let thread = std::thread::Builder::new()
            .name("conduit-model-effect".into())
            .spawn(run)
            .map_err(|e| format!("prepare model effect worker: {e}"))?;
        Ok(Self {
            placements,
            submit: Some(submit),
            completed,
            slot: Some(Slot {
                input: Vec::with_capacity(input),
                output: Vec::with_capacity(output),
                placement: 0,
                next_sequence: owner.next_request_sequence,
                terminal: LocalModelAdapterTerminal::Failed,
            }),
            thread: Some(thread),
            cancelled: false,
            cancellation,
            next_sequence: owner.next_request_sequence,
            #[cfg(target_os = "linux")]
            prepared_storage_lease,
        })
    }
    pub(super) fn begin(
        &mut self,
        placement: &PlannedGear,
        input: &[u8],
        next_sequence: u64,
    ) -> Option<LocalModelAdapterTerminal> {
        if self.cancelled {
            let _ = self.poll(&mut Vec::new());
        }
        let Some(index) = self.placements.iter().position(|p| {
            p.kind_id.as_str() == conduit_ai::LLM_GENERATE_FLOW_KIND && p == placement
        }) else {
            return Some(LocalModelAdapterTerminal::Refused);
        };
        let Some(mut slot) = self.slot.take() else {
            return Some(LocalModelAdapterTerminal::Refused);
        };
        if input.len() > slot.input.capacity() {
            self.slot = Some(slot);
            return Some(LocalModelAdapterTerminal::Refused);
        }
        slot.input.clear();
        slot.input.extend_from_slice(input);
        slot.output.clear();
        slot.placement = index;
        slot.next_sequence = next_sequence;
        // Only the returned single slot may start another transport. A cancelled
        // request must finish cleanup before this token can be reset.
        self.cancellation.reset();
        self.cancelled = false;
        match self.submit.as_ref().unwrap().try_send(slot) {
            Ok(()) => None,
            Err(
                std::sync::mpsc::TrySendError::Full(slot)
                | std::sync::mpsc::TrySendError::Disconnected(slot),
            ) => {
                self.slot = Some(slot);
                Some(LocalModelAdapterTerminal::ProviderLost)
            }
        }
    }
    pub(super) fn poll(&mut self, output: &mut Vec<u8>) -> Option<LocalModelAdapterTerminal> {
        let mut slot = match self.completed.try_recv() {
            Ok(slot) => slot,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                return Some(LocalModelAdapterTerminal::ProviderLost);
            }
        };
        let terminal = if self.cancelled {
            LocalModelAdapterTerminal::Cancelled
        } else {
            slot.terminal
        };
        output.clear();
        if !self.cancelled {
            output.extend_from_slice(&slot.output);
        }
        self.next_sequence = slot.next_sequence;
        slot.input.clear();
        slot.output.clear();
        self.slot = Some(slot);
        self.cancelled = false;
        Some(terminal)
    }
    pub(super) fn retire(&mut self) -> u64 {
        self.cancel();
        self.submit.take();
        if let Some(thread) = self.thread.take() {
            #[cfg(target_os = "linux")]
            if thread.join_with_status() == Err(OwnedLinuxThreadJoinFailure::TerminationUnknown) {
                if let Some(lease) = self.prepared_storage_lease.take() {
                    // The stack owner also retains its mapping on an unknown join.
                    core::mem::forget(lease);
                }
            }
            #[cfg(not(target_os = "linux"))]
            let _ = thread.join();
        }
        self.cancelled = true;
        let _ = self.poll(&mut Vec::new());
        self.next_sequence
    }
    pub(super) fn cancel(&mut self) {
        self.cancelled = true;
        self.cancellation.cancel();
    }
}

#[cfg(target_os = "linux")]
fn validate_prepared_storage(
    lease: Option<&ImageMemoryLease>,
    input: usize,
    output: usize,
) -> Result<(), String> {
    if let Some(lease) = lease {
        if !cfg!(conduit_prepared_process_layout) {
            return Err("prepared Ollama storage requires a qualified process layout".into());
        }
        if lease.reserved_bytes() < prepared_storage_backing(input, output)? {
            return Err("Ollama prepared storage reservation is too small".into());
        }
    }
    Ok(())
}

/// Fixed provider wire buffers, exchange slots, guarded mapping, and charge.
/// Full admission additionally requires the worker's metadata and per-call work.
#[cfg(target_os = "linux")]
fn prepared_storage_backing(input: usize, output: usize) -> Result<usize, &'static str> {
    generation_transport::wire_buffer_backing_bytes()
        .checked_add(input)
        .and_then(|n| n.checked_add(output))
        .and_then(|n| n.checked_add(MAXIMUM_EFFECT_MAPPING_BYTES as usize))
        .and_then(|n| n.checked_add(ImageMemoryLease::owned_backing_bytes()))
        .ok_or("Ollama prepared storage backing overflow")
}

impl OllamaLocalModelAdapter {
    pub(super) fn retire_generation_worker(&mut self) {
        if let Some(mut previous) = self.generation_worker.take() {
            self.next_request_sequence = self.next_request_sequence.max(previous.retire());
        }
    }

    pub(super) fn prepare_reference_generation_worker(
        &mut self,
        placements: &[PlannedGear],
    ) -> Result<(), String> {
        self.retire_generation_worker();
        if placements
            .iter()
            .any(|p| p.kind_id.as_str() == conduit_ai::LLM_GENERATE_FLOW_KIND)
        {
            self.generation_worker = Some(Worker::prepare(self, placements)?);
        }
        Ok(())
    }
}

fn funding_shape<'a>(
    selected: impl Iterator<Item = &'a PlannedGear>,
) -> Result<(usize, usize, usize), &'static str> {
    let mut count = 0;
    let mut input = 0;
    let mut output = 0;
    for placement in selected {
        count += 1;
        if count > MAXIMUM_PLACEMENTS {
            return Err("generation worker requires 1 to 8 admitted placements");
        }
        input = input.max(
            configuration_count(placement, "maximum-input-bytes")
                .ok_or("worker input bound missing")?,
        );
        output = output.max(
            configuration_count(placement, "maximum-output-bytes")
                .ok_or("worker output bound missing")?,
        );
    }
    if count == 0 {
        return Err("generation worker requires 1 to 8 admitted placements");
    }
    if input > conduit_ai::MAXIMUM_LLM_INPUT_BYTES as u64
        || output > conduit_ai::MAXIMUM_LLM_OUTPUT_BYTES as u64
    {
        return Err("generation worker envelope exceeds the model profile");
    }
    Ok((count, input as usize, output as usize))
}

#[cfg(test)]
#[path = "generation_worker_tests.rs"]
mod tests;
impl Drop for Worker {
    fn drop(&mut self) {
        self.retire();
    }
}
