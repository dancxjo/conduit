//! One prepared effect worker. It executes only requests dispatched by the
//! kernel; it owns no cadence, Gear queue, retries, or cognitive policy.
use super::*;
#[cfg(target_os = "linux")]
use crate::{
    kernel_preparation::ImageMemoryLease,
    selected_native_source::{OwnedLinuxThread as EffectThread, OwnedLinuxThreadJoinFailure},
};
use super::generation_exchange::{Exchange, WorkerExit};
use std::sync::Arc;
#[cfg(not(target_os = "linux"))]
use std::thread::JoinHandle as EffectThread;

#[cfg(target_os = "linux")]
const EFFECT_STACK_BYTES: u32 = 2 * 1024 * 1024;
#[cfg(target_os = "linux")]
const MAXIMUM_EFFECT_MAPPING_BYTES: u32 = EFFECT_STACK_BYTES + 64 * 1024;
const MAXIMUM_PLACEMENTS: usize = 8;

pub(super) struct Slot {
    input: Vec<u8>,
    output: Vec<u8>,
    placement: usize,
    next_sequence: u64,
    terminal: LocalModelAdapterTerminal,
}
pub(super) struct Worker {
    placements: Arc<Vec<PlannedGear>>,
    exchange: Arc<Exchange>,
    slot: Option<Slot>,
    thread: Option<EffectThread>,
    cancelled: bool,
    cancellation: generation_transport::Cancellation,
    pub(super) next_sequence: u64,
    #[cfg(target_os = "linux")]
    prepared_storage_lease: Option<ImageMemoryLease>,
    #[cfg(target_os = "linux")]
    placement_lease: Option<ImageMemoryLease>,
    termination_unknown: bool,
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
        validate_prepared_storage(owner, prepared_storage_lease.as_ref(), input, output)?;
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
        validate_prepared_storage(owner, prepared_storage_lease.as_ref(), input, output)?;
        // The bounded process-group profile is Unix-specific. Other hosted
        // profiles keep their existing publication-only cancellation behavior.
        let transport = if cfg!(unix) {
            Some(generation_transport::Transport::prepare_program(
                &owner.endpoint,
                owner
                    .generation_program
                    .as_deref()
                    .ok_or("generation curl was not initialized")?,
            )?)
        } else {
            None
        };
        let cancellation = transport
            .as_ref()
            .map(generation_transport::Transport::cancellation)
            .unwrap_or_else(generation_transport::Cancellation::new);
        let adapter = Box::new(clone_worker_adapter(owner, transport));
        let table = Arc::clone(&placements);
        let exchange = Arc::new(Exchange::default());
        let worker = WorkerExit(Arc::clone(&exchange));
        let run = move || {
            let mut adapter = adapter;
            let worker = worker;
            while let Some(mut slot) = worker.0.receive() {
                adapter.next_request_sequence =
                    adapter.next_request_sequence.max(slot.next_sequence);
                slot.terminal =
                    adapter.execute(&table[slot.placement], &slot.input, &mut slot.output);
                slot.next_sequence = adapter.next_request_sequence;
                if slot.output.len() > output {
                    slot.output.clear();
                    slot.terminal = LocalModelAdapterTerminal::InvalidStructuredResult;
                }
                worker.0.publish(slot);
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
            exchange,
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
            #[cfg(target_os = "linux")]
            placement_lease: None,
            termination_unknown: false,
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
        match self.exchange.submit(slot) {
            Ok(()) => None,
            Err(slot) => {
                self.slot = Some(slot);
                Some(LocalModelAdapterTerminal::ProviderLost)
            }
        }
    }
    pub(super) fn poll(&mut self, output: &mut Vec<u8>) -> Option<LocalModelAdapterTerminal> {
        let mut slot = match self.exchange.poll() {
            Ok(Some(slot)) => slot,
            Ok(None) => return None,
            Err(()) => {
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
        self.exchange.close();
        if let Some(thread) = self.thread.take() {
            #[cfg(target_os = "linux")]
            if thread.join_with_status() == Err(OwnedLinuxThreadJoinFailure::TerminationUnknown) {
                self.termination_unknown = true;
                if let Some(lease) = self.placement_lease.take() {
                    core::mem::forget(lease);
                }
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
    owner: &OllamaLocalModelAdapter,
    lease: Option<&ImageMemoryLease>,
    input: usize,
    output: usize,
) -> Result<(), String> {
    if let Some(lease) = lease {
        if !cfg!(conduit_prepared_process_layout) {
            return Err("prepared Ollama storage requires a qualified process layout".into());
        }
        if lease.reserved_bytes() < prepared_storage_backing(owner, input, output)? {
            return Err("Ollama prepared storage reservation is too small".into());
        }
    }
    Ok(())
}

/// Fixed provider wire buffers, exchange slots, bounded thread startup,
/// guarded mapping, and charge.
/// The initialized adapter separately owns discovery and the selected path.
#[cfg(target_os = "linux")]
fn prepared_storage_backing(
    owner: &OllamaLocalModelAdapter,
    input: usize,
    output: usize,
) -> Result<usize, &'static str> {
    let program = owner
        .generation_program
        .as_deref()
        .ok_or("generation curl was not initialized")?;
    generation_transport::prepared_transport_backing_bytes(&owner.endpoint, program)?
        .checked_add(adapter_clone_backing(owner)?)
        .and_then(|n| n.checked_add(input))
        .and_then(|n| n.checked_add(output))
        .and_then(|n| n.checked_add(super::prepared_response::decoding_backing_bytes(output)?))
        .and_then(|n| n.checked_add(MAXIMUM_EFFECT_MAPPING_BYTES as usize))
        .and_then(|n| n.checked_add(Exchange::backing_bytes()))
        .and_then(|n| n.checked_add(super::model_result::generation_result_metadata_bytes(owner)))
        .and_then(|n| n.checked_add(EffectThread::STARTUP_CONTROL_MAX_BYTES))
        .and_then(|n| n.checked_add(generation_transport::Cancellation::backing_bytes()))
        .and_then(|n| n.checked_add(ImageMemoryLease::owned_backing_bytes()))
        .ok_or("Ollama prepared storage backing overflow")
}

fn clone_worker_adapter(
    owner: &OllamaLocalModelAdapter,
    transport: Option<generation_transport::Transport>,
) -> OllamaLocalModelAdapter {
    OllamaLocalModelAdapter {
        offer: owner.offer.clone(),
        endpoint: owner.endpoint.clone(),
        model_name: owner.model_name.clone(),
        next_request_sequence: owner.next_request_sequence,
        active_stream: None,
        generation_worker: None,
        generation_transport: transport,
        generation_program: None,
        _image_backing: None,
    }
}

#[cfg(target_os = "linux")]
fn adapter_clone_backing(owner: &OllamaLocalModelAdapter) -> Result<usize, &'static str> {
    let LocalModelOffer {
        identity,
        supported_profiles,
        limits: _,
        initialized: _,
        lifecycle: _,
        determinism: _,
    } = &owner.offer;
    let LocalModelIdentity {
        runtime_name,
        runtime_version,
        runtime_build_identity,
        model_name,
        model_content_identity,
        architecture,
        parameter_profile,
        quantization,
    } = identity;
    [
        runtime_name,
        runtime_version,
        runtime_build_identity,
        model_name,
        model_content_identity,
        architecture,
        parameter_profile,
        quantization,
        &owner.endpoint,
        &owner.model_name,
    ]
    .into_iter()
    .map(|value| value.len())
    .chain([std::mem::size_of_val(supported_profiles.as_slice())])
    .try_fold(std::mem::size_of::<OllamaLocalModelAdapter>(), |bytes, amount| {
        bytes.checked_add(amount).ok_or("generation adapter backing overflow")
    })
}

impl OllamaLocalModelAdapter {
    fn retire_generation_worker(&mut self) -> Result<(), String> {
        if let Some(previous) = self.generation_worker.as_mut() {
            self.next_request_sequence = self.next_request_sequence.max(previous.retire());
            if previous.termination_unknown {
                return Err("previous generation worker termination is unknown".into());
            }
        }
        self.generation_worker.take();
        Ok(())
    }

    pub(super) fn retire_reference_generation_worker(&mut self) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        if self.generation_worker.as_ref().is_some_and(|worker| worker.placement_lease.is_some()) {
            return Err("generation worker belongs to another retained Play".into());
        }
        self.retire_generation_worker()
    }

    pub(super) fn release_shared_worker(
        &mut self,
        placements: &Arc<Vec<PlannedGear>>,
    ) -> Result<(), String> {
        if self.generation_worker.as_ref().is_some_and(|worker| !Arc::ptr_eq(&worker.placements, placements)) {
            return Err("generation worker belongs to another placement table".into());
        }
        self.retire_generation_worker()
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn prepare_funded_shared_worker(
        &mut self,
        placements: &Arc<Vec<PlannedGear>>,
        ledger: &crate::kernel_preparation::KernelResourceLedger,
        placement_lease: &ImageMemoryLease,
    ) -> Result<(), String> {
        if self.generation_worker.is_some() {
            return Err("the model adapter already owns a generation worker".into());
        }
        let (_, input, output) = funding_shape(placements.iter().filter(|placement| {
            placement.kind_id.as_str() == conduit_ai::LLM_GENERATE_FLOW_KIND
        }))?;
        let charge = ledger.fund_tick_preparation(prepared_storage_backing(self, input, output)?)?;
        if !charge.shares_original_counter(placement_lease) {
            return Err("generation worker and placements require the same original IMAGE".into());
        }
        let mut worker = Worker::prepare_shared_with_storage(
            self, Arc::clone(placements), input, output, Some(charge),
        )?;
        worker.placement_lease = Some(placement_lease.clone());
        self.generation_worker = Some(worker);
        Ok(())
    }

    pub(super) fn prepare_reference_generation_worker(
        &mut self,
        placements: &[PlannedGear],
    ) -> Result<(), String> {
        self.retire_reference_generation_worker()?;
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

#[cfg(all(test, target_os = "linux", conduit_prepared_process_layout, feature = "playback-fixture"))]
#[path = "funded_body_test.rs"]
mod funded_body_test;
