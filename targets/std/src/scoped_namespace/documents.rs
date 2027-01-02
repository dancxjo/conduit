//! One explicitly selected Linux membership generation. Directory IO belongs
//! to authorized preparation. The installed Base serves immutable metadata
//! through the existing native Source slot, one List per admitted Play.
use super::*;
use crate::{
    NativeReadContext, NativeSourceWorkerProvider, NativeWorkerBudget, StdHost, WorkerFailure,
};
use std::time::Duration;
mod definition;
mod execution;
mod open;
mod planning;
pub use open::*;
use std::sync::{Arc, Weak};
mod schema;
pub use schema::declare;

pub const KIND: &str = "documents/list";
pub const MAX_OUTPUT: u32 = 16 * 1024;
const MAX_ENTRIES: u16 = 8;

#[derive(Debug)]
pub enum ListError {
    Directory(NamespaceRefusal),
    InvalidName,
    ByteBound,
    InvalidLimits,
    InvalidPlan,
    Pressure,
    Unavailable,
    Shape,
    Schema(String),
    Encoding(StructuredInfoRefusal),
    Installation(String),
    Runtime(String),
}
impl From<NamespaceRefusal> for ListError {
    fn from(error: NamespaceRefusal) -> Self {
        Self::Directory(error)
    }
}
impl From<StructuredInfoRefusal> for ListError {
    fn from(error: StructuredInfoRefusal) -> Self {
        Self::Encoding(error)
    }
}

/// Independent owner ceilings. Name bytes cover the entire directory window.
/// Result bytes include the complete canonical type and every value node.
#[derive(Clone, Copy)]
pub struct ListLimits {
    pub entries: u16,
    pub name_bytes: u32,
    pub result_bytes: u32,
    pub worker_bytes: u32,
}

/// Descriptive input for one listing generation. Possession remains in StdHost.
#[derive(Debug)]
pub struct InstalledListing {
    membership: Weak<Membership>,
    pub request: Box<[u8]>,
    pub result_bytes: u32,
    grant_id: AuthorityGrantId,
    input_bytes: u32,
    output_bytes: u32,
}

struct Packets {
    request: Box<[u8]>,
    reply: Box<[u8]>,
}

struct Membership {
    directory: directory::Directory,
    entries: Vec<directory::Entry>,
    scope: String,
    revision: String,
    grant: AuthorityGrant,
}
struct Provider {
    _membership: Arc<Membership>,
    packets: Packets,
}

// SAFETY: All directory access and validation finished before installation.
// One bounded comparison and one fixed copy, no IO, allocation or waiting.
// The Std owner binds the real Play and exact grant before every call.
unsafe impl NativeSourceWorkerProvider for Provider {
    fn read(
        &mut self,
        input: &[u8],
        output: &mut [u8],
        context: &NativeReadContext<'_>,
    ) -> Result<usize, WorkerFailure> {
        if context.should_stop() {
            return Err(WorkerFailure::Cancelled);
        }
        if input != self.packets.request.as_ref() {
            return Err(WorkerFailure::Provider);
        }
        let n = self.packets.reply.len();
        let slot = output.get_mut(..n).ok_or(WorkerFailure::InvalidOutput)?;
        slot.copy_from_slice(&self.packets.reply);
        Ok(n)
    }
}

fn fresh_id() -> Result<String, ListError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| ListError::Unavailable)?;
    Ok(format!("{:032x}", u128::from_le_bytes(bytes)))
}

/// Owner entrance. Moving the independently opened directory here explicitly
/// grants metadata preparation and one request per Play until withdrawal.
/// No name, Plan, or receipt can select a directory. This snapshot does not
/// track later changes. Retire with StdHost::retire_native_source_worker at
/// quiescence before selecting again. Keep the owner on a busy retirement.
pub fn install_list(
    host: &mut StdHost,
    root: File,
    limits: ListLimits,
) -> Result<InstalledListing, ListError> {
    if !(1..=MAX_ENTRIES).contains(&limits.entries)
        || !(1..=255 * u32::from(MAX_ENTRIES)).contains(&limits.name_bytes)
        || !(1..=MAX_OUTPUT).contains(&limits.result_bytes)
    {
        return Err(ListError::InvalidLimits);
    }
    let directory = directory::Directory::prepare(root)?;
    let scope = fresh_id()?;
    let revision = fresh_id()?;
    let advertisement = host.advertisement();
    let entries = directory.metadata_snapshot(
        NamespaceLimits {
            maximum_entries: limits.entries,
            maximum_name_bytes: limits.name_bytes,
            maximum_read_bytes: 0,
            maximum_capabilities: 1,
            maximum_handles: limits.entries + 3,
            maximum_operations: 1,
        },
        &[
            advertisement.host_id.as_str(),
            advertisement.boot_id.as_str(),
            &scope,
            &revision,
        ],
    )?;
    let schema = schema::Schema::new()?;
    let packets = schema.packets(&scope, &revision, &entries, limits.result_bytes)?;
    let budget = NativeWorkerBudget {
        requested_stack_bytes: 2 * 1024 * 1024,
        maximum_stack_mapping_bytes: 2 * 1024 * 1024 + 64 * 1024,
        capture_timeout: Duration::from_secs(2),
        cancellation_timeout: Duration::from_millis(100),
    };
    let definition = definition::selected(
        advertisement,
        schema.kind()?,
        &scope,
        &revision,
        (packets.request.len(), packets.reply.len()),
        budget,
        limits.worker_bytes,
    )?;
    let membership = Arc::new(Membership {
        directory,
        entries,
        scope,
        revision,
        grant: definition.grant.clone(),
    });
    let installed = InstalledListing {
        membership: Arc::downgrade(&membership),
        request: packets.request.clone(),
        result_bytes: definition.output_bytes,
        grant_id: definition.grant.grant_id.clone(),
        input_bytes: definition.input_bytes,
        output_bytes: definition.output_bytes,
    };
    let provider = Provider {
        _membership: membership,
        packets,
    };
    // SAFETY: The owner supplied the descriptor and ceilings before planning.
    // This private provider retains those exact identities and checked bytes.
    // The existing installation reserves the fixed worker slot before spawn.
    unsafe { host.install_native_source_worker(definition, budget, Box::new(provider)) }
        .map_err(|(_, _, reason)| ListError::Installation(reason))?;
    Ok(installed)
}
