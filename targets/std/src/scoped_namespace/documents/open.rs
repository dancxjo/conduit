//! Transition a live List to a separately granted, one-shot Open or creation.
use super::*;
use conduit_data::{DataGenerationNamespace, PreparedDataGenerationStore};
use std::{
    os::{fd::AsRawFd, unix::fs::FileExt},
    sync::Mutex,
};
mod create;
pub use create::*;
mod delivery;
pub use delivery::*;

pub const OPEN_KIND: &str = "documents/open";
pub struct Selection<'a> {
    pub scope: &'a str,
    pub revision: &'a str,
    pub entry: &'a str,
    pub name: &'a str,
}
#[derive(Debug)]
pub enum OpenError {
    Create(CreateRefusal),
    Withdrawn,
    ForeignGeneration,
    UnknownEntry,
    WrongName,
    Permission,
    Membership(NamespaceRefusal),
    Limit,
    Pressure,
    Changed,
    InvalidText,
    Replay,
    Cancelled,
    Storage,
    Uncommitted,
    Plan,
    Runtime(String),
    Setup(ListError),
}
impl From<ListError> for OpenError {
    fn from(e: ListError) -> Self {
        Self::Setup(e)
    }
}

pub struct OpenLimits {
    pub text_bytes: u32,
    pub worker_bytes: u32,
    pub reference_bytes: u32,
}
pub struct InstalledOpen {
    stamp: directory::FileStamp,
    transfer: Transfer,
}
struct Transfer {
    document_id: String,
    request: Box<[u8]>,
    output: u32,
    grant: AuthorityGrant,
    state: Arc<Mutex<State>>,
}
struct State {
    armed: bool,
    spent: bool,
    failure: Option<OpenError>,
    store: PreparedDataGenerationStore,
}
struct Reader {
    root: Arc<Membership>,
    index: usize,
    file: File,
    request: Box<[u8]>,
    text: KindId,
    reference: Vec<u8>,
    state: Arc<Mutex<State>>,
}

/// Trusted owner selects one current, independently opened, read-only file.
/// A failed installation after List retirement requires fresh selection.
/// No caller-supplied text is ever used for filesystem resolution.
pub fn install_open(
    host: &mut StdHost,
    list: &InstalledListing,
    s: Selection<'_>,
    file: File,
    limits: OpenLimits,
) -> Result<InstalledOpen, OpenError> {
    let root = list.membership.upgrade().ok_or(OpenError::Withdrawn)?;
    if host.native_source_planning_grant() != Some(&root.grant) {
        return Err(OpenError::Withdrawn);
    }
    if s.scope != root.scope || s.revision != root.revision {
        return Err(OpenError::ForeignGeneration);
    }
    let index = root
        .entries
        .iter()
        .position(|e| e.id.0 == s.entry)
        .ok_or(OpenError::UnknownEntry)?;
    let entry = &root.entries[index];
    if s.name.as_bytes() != entry.name.as_bytes() {
        return Err(OpenError::WrongName);
    }
    // SAFETY: file owns this descriptor for the entire query.
    let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
    if flags < 0 || flags & (libc::O_PATH | libc::O_ACCMODE) != libc::O_RDONLY {
        return Err(OpenError::Permission);
    }
    let len = root
        .directory
        .check_member(entry, &file)
        .map_err(OpenError::Membership)?;
    if !(1..=256).contains(&limits.text_bytes) || len > u64::from(limits.text_bytes) {
        return Err(OpenError::Limit);
    }
    let text = kind_id("value/text");
    let output = conduit_data::maximum_data_reference_encoded_bytes(text.as_str())
        .ok_or(OpenError::Storage)?;
    if output > limits.reference_bytes as usize {
        return Err(OpenError::Pressure);
    }
    let schema = schema::Schema::new()?;
    let document_id = fresh_id()?;
    let request = schema.selector(&document_id, &s)?;
    let generation = fresh_id()?;
    let namespace = DataGenerationNamespace::new(&format!("{}/{}", s.entry, document_id))
        .map_err(|_| OpenError::Storage)?;
    let bytes = limits.text_bytes as usize;
    let store = PreparedDataGenerationStore::new(namespace, text.clone(), 1, bytes, bytes)
        .map_err(|_| OpenError::Storage)?;
    let state = Arc::new(Mutex::new(State {
        armed: false,
        spent: false,
        failure: None,
        store,
    }));
    let budget = worker_budget();
    let kind = schema.open_kind()?;
    let extent = (request.len(), output);
    if budget
        .backing_bytes(extent.0 as u32, output as u32)
        .map_err(|_| OpenError::Limit)?
        > limits.worker_bytes
    {
        return Err(OpenError::Limit);
    }
    retire_list(host)?;
    let mut def = definition::selected(
        host.advertisement(),
        kind,
        s.scope,
        &generation,
        extent,
        budget,
        limits.worker_bytes,
    )?;
    // Prepared immutable residence is additional to the request and reference.
    def.resource_bytes += u64::from(limits.text_bytes);
    let selected = file.metadata().map_err(|_| OpenError::Changed)?;
    let installed = InstalledOpen {
        stamp: directory::stamp(&selected),
        transfer: Transfer {
            document_id,
            request: request.clone(),
            output: output as u32,
            grant: def.grant.clone(),
            state: state.clone(),
        },
    };
    let reader = Reader {
        root,
        index,
        file,
        request,
        text,
        reference: Vec::with_capacity(output),
        state,
    };
    // SAFETY: exact independently held file, one bounded read, fixed prepared
    // publication slot. Cooperative local regular files only.
    unsafe { host.install_native_source_worker(def, budget, Box::new(reader)) }
        .map_err(|(_, _, e)| OpenError::Runtime(e))?;
    Ok(installed)
}

// SAFETY: no waiting for the owner lock, allocation or callbacks. Only one
// positional read and two bounded descriptor-relative metadata checks.
// As for other cooperative workers the Host retains custody if IO stalls.
unsafe impl NativeSourceWorkerProvider for Reader {
    fn read(
        &mut self,
        input: &[u8],
        output: &mut [u8],
        context: &NativeReadContext<'_>,
    ) -> Result<usize, WorkerFailure> {
        let mut state = self.state.try_lock().map_err(|_| WorkerFailure::Provider)?;
        if !state.armed || state.spent || input != self.request.as_ref() {
            return Err(WorkerFailure::Provider);
        }
        state.spent = true;
        let result = (|| {
            let entry = self
                .root
                .entries
                .get(self.index)
                .ok_or(OpenError::UnknownEntry)?;
            let check = || {
                self.root
                    .directory
                    .check_member(entry, &self.file)
                    .map_err(|_| OpenError::Changed)
            };
            let len = check()?;
            let mut storage = [0; 256];
            let bytes = storage.get_mut(..len as usize).ok_or(OpenError::Limit)?;
            if context.should_stop() {
                return Err(OpenError::Cancelled);
            }
            if self
                .file
                .read_at(bytes, 0)
                .map_err(|_| OpenError::Changed)?
                != bytes.len()
                || check()? != len
            {
                return Err(OpenError::Changed);
            }
            std::str::from_utf8(bytes).map_err(|_| OpenError::InvalidText)?;
            if context.should_stop() {
                return Err(OpenError::Cancelled);
            }
            state
                .store
                .publish_into(&self.text, bytes, &mut self.reference)
                .map_err(|_| OpenError::Storage)?;
            let n = self.reference.len();
            output
                .get_mut(..n)
                .ok_or(OpenError::Pressure)?
                .copy_from_slice(&self.reference);
            Ok(n)
        })();
        result.map_err(|error| {
            state.failure = Some(error);
            WorkerFailure::Provider
        })
    }
}

fn retire_list(host: &mut StdHost) -> Result<(), OpenError> {
    // Retirement first signals the worker and returns Busy until its thread
    // actually exits. Poll only that join, never resubmit a read or a Play.
    for attempt in 0..=100 {
        match host.retire_native_source_worker() {
            Ok(retired) => {
                drop(retired);
                break;
            }
            Err(reason) if reason.ends_with(": Busy") && attempt < 100 => {
                std::thread::sleep(Duration::from_millis(1))
            }
            Err(reason) => return Err(OpenError::Runtime(reason)),
        }
    }
    Ok(())
}

fn worker_budget() -> NativeWorkerBudget {
    NativeWorkerBudget {
        requested_stack_bytes: 2 * 1024 * 1024,
        maximum_stack_mapping_bytes: 2 * 1024 * 1024 + 65536,
        capture_timeout: Duration::from_secs(2),
        cancellation_timeout: Duration::from_millis(100),
    }
}
