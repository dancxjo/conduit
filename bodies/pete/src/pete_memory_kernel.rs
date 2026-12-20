//! Native memory projection and bounded storage for the authored retention Plot.

use conduit_composite::{KernelOperationBudget, KernelOperationFactory};
use conduit_core::{ImplementationId, PlannedGear};
use conduit_kernel::{scheduler::StepBack, HostedValueStore, RequestId};
use conduit_plan_lowering::lowering::FIXED_KERNEL_STORAGE_PORTS_PER_NODE as PORTS;

use crate::{
    homeostasis_kernel::CollectingHostBack,
    homeostasis_projection::ForwardProjectionBack,
    pete_memory_policy::{retention_decision_type, retention_request_type},
    BoundedAutobiography, ExperienceCandidate, MemoryRefusal, PETE_MEMORY_PROJECT_KIND,
    PETE_MEMORY_STORE_KIND,
};

pub const PETE_MEMORY_PROJECT_IMPLEMENTATION: &str = "conduit.pete/project-retention@1";
pub const PETE_MEMORY_STORE_IMPLEMENTATION: &str = "conduit.pete/store-selected-memory@1";
pub const PETE_MEMORY_PROJECT_CALL: &str = "conduit.pete/project-retention-host@1";
pub const PETE_MEMORY_STORE_CALL: &str = "conduit.pete/store-selected-memory-host@1";
pub const MAXIMUM_MEMORY_CANDIDATE_WIRE_BYTES: usize = 65_536;
pub const MAXIMUM_MEMORY_RESULT_WIRE_BYTES: usize = MAXIMUM_MEMORY_CANDIDATE_WIRE_BYTES + 64;

pub struct MemoryKernelFactory {
    kind: &'static str,
    implementation: ImplementationId,
}

impl MemoryKernelFactory {
    pub fn projection() -> Self {
        Self {
            kind: PETE_MEMORY_PROJECT_KIND,
            implementation: PETE_MEMORY_PROJECT_IMPLEMENTATION.into(),
        }
    }

    pub fn storage() -> Self {
        Self {
            kind: PETE_MEMORY_STORE_KIND,
            implementation: PETE_MEMORY_STORE_IMPLEMENTATION.into(),
        }
    }

    fn validate(&self, gear: &PlannedGear) -> Result<(), String> {
        if gear.kind_id.as_str() != self.kind || gear.implementation_id != self.implementation {
            return Err("memory Back differs from its planned Kind and implementation".into());
        }
        Ok(())
    }
}

impl KernelOperationFactory for MemoryKernelFactory {
    fn implementation_id(&self) -> &ImplementationId {
        &self.implementation
    }

    fn budget(&self, gear: &PlannedGear) -> Result<KernelOperationBudget, String> {
        self.validate(gear)?;
        Ok(KernelOperationBudget {
            value_items: 1,
            value_bytes: MAXIMUM_MEMORY_RESULT_WIRE_BYTES as u32,
            maximum_value_bytes: MAXIMUM_MEMORY_RESULT_WIRE_BYTES as u32,
            host_requests: 1,
            sign_items: 16,
        })
    }

    fn prepare(
        &self,
        gear: &PlannedGear,
        _: &mut HostedValueStore,
    ) -> Result<Box<dyn StepBack<PORTS> + Send>, String> {
        self.validate(gear)?;
        if self.kind == PETE_MEMORY_PROJECT_KIND {
            Ok(Box::new(ForwardProjectionBack::default()))
        } else {
            Ok(Box::new(CollectingHostBack::new(2)))
        }
    }
}

/// Encode the opaque candidate Value used by the existing memory Fore.
/// Storage accepts only this canonical representation and its exact bound.
pub fn encode_memory_candidate(candidate: &ExperienceCandidate) -> Result<Vec<u8>, MemoryRefusal> {
    let mut encoded = BoundedCandidateEncoding::default();
    serde_json::to_writer(&mut encoded, candidate).map_err(|_| {
        if encoded.exceeded {
            MemoryRefusal::TooLarge
        } else {
            MemoryRefusal::InvalidSource
        }
    })?;
    Ok(encoded.bytes)
}

#[derive(Default)]
struct BoundedCandidateEncoding {
    bytes: Vec<u8>,
    exceeded: bool,
}

impl std::io::Write for BoundedCandidateEncoding {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > MAXIMUM_MEMORY_CANDIDATE_WIRE_BYTES - self.bytes.len() {
            self.exceeded = true;
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn decode_memory_candidate(bytes: &[u8]) -> Result<ExperienceCandidate, MemoryRefusal> {
    if bytes.len() > MAXIMUM_MEMORY_CANDIDATE_WIRE_BYTES {
        return Err(MemoryRefusal::TooLarge);
    }
    let candidate = serde_json::from_slice(bytes).map_err(|_| MemoryRefusal::InvalidSource)?;
    if encode_memory_candidate(&candidate)? != bytes {
        return Err(MemoryRefusal::InvalidSource);
    }
    Ok(candidate)
}

pub fn project_memory_candidate(bytes: &[u8]) -> Result<Vec<u8>, MemoryRefusal> {
    decode_memory_candidate(bytes)?.retention_policy_input(&retention_request_type()?)
}

/// An admitted storage instance borrows the Body's existing bounded store.
pub struct MemoryStorageAdapter<'a> {
    memory: &'a mut BoundedAutobiography,
    write_authorized: bool,
    pending: Option<ExperienceCandidate>,
}

impl<'a> MemoryStorageAdapter<'a> {
    pub fn new(memory: &'a mut BoundedAutobiography, write_authorized: bool) -> Self {
        Self {
            memory,
            write_authorized,
            pending: None,
        }
    }

    pub fn handle(
        &mut self,
        request: RequestId,
        bytes: &[u8],
    ) -> Result<Option<Vec<u8>>, MemoryRefusal> {
        match request.0 {
            1 if self.pending.is_none() => {
                self.pending = Some(decode_memory_candidate(bytes)?);
                Ok(None)
            }
            2 => {
                let candidate = self.pending.take().ok_or(MemoryRefusal::InvalidSelection)?;
                let retained = self.memory.retain_policy_result(
                    candidate,
                    self.write_authorized,
                    &retention_decision_type()?,
                    bytes,
                )?;
                // Canonical candidate JSON is bounded on admission. The enclosing
                // record adds fixed field names and at most 20 sequence digits.
                let encoded =
                    serde_json::to_vec(retained).map_err(|_| MemoryRefusal::InvalidSource)?;
                debug_assert!(encoded.len() <= MAXIMUM_MEMORY_RESULT_WIRE_BYTES);
                Ok(Some(encoded))
            }
            _ => Err(MemoryRefusal::InvalidSelection),
        }
    }
}
