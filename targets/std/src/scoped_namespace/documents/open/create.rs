//! One explicit creation grant and one checked edit. No overwrite path.
use super::*;
use crate::{RunControl, StdRunReport};
use conduit_semantic_catalog::TextDocument;
use std::{
    ffi::CString,
    os::unix::fs::MetadataExt,
    sync::atomic::{AtomicBool, Ordering},
};
mod publication;

pub const CREATE_KIND: &str = "documents/create";
pub const CREATE_CALL: &str = "conduit.host/scoped-namespace-create@1";

#[derive(Debug, PartialEq, Eq)]
pub enum CreateRefusal {
    InvalidName,
    WrongRoot,
    StaleEdit,
    StaleScope,
    Exists,
    ShortWrite,
    Stage(std::io::ErrorKind),
    WriteFailed(std::io::ErrorKind),
    Sync,
    Link(std::io::ErrorKind),
    Cancelled,
    PublishedUnconfirmed,
    Indeterminate,
}
impl From<CreateRefusal> for OpenError {
    fn from(e: CreateRefusal) -> Self {
        Self::Create(e)
    }
}
/// Independently authorized by the trusted owner. Supply the selected
/// directory again, even when reusing a currently observed membership.
pub struct CreateGrant<'a> {
    pub parent: File,
    pub name: &'a str,
    pub origin: &'a str,
    pub expected: &'a [u8],
    pub text_bytes: u32,
    pub reference_bytes: u32,
    pub worker_bytes: u32,
    /// Total namespace file descriptors, including retained membership.
    pub maximum_handles: u16,
}
/// Descriptive binding of the original editor and selected destination.
/// Publication invalidates this old membership. Re-list before reading.
#[derive(Debug)]
pub struct CreateDestination {
    pub origin: String,
    pub scope: ResourceCollectionId,
    pub listing_revision: ResourceGenerationId,
    pub name: String,
}
pub struct InstalledCreate {
    destination: Arc<CreateDestination>,
    transfer: Transfer,
    expected: Box<[u8]>,
    publication: Arc<Publication>,
}
struct Publication {
    linked: AtomicBool,
    file: Mutex<Option<(File, directory::FileStamp)>>,
}
pub struct SavedDocument {
    pub destination: Arc<CreateDestination>,
    pub report: StdRunReport,
    pub reference: conduit_data::DataReference,
    pub document_id: String,
    pub revision: u64,
    publication: Arc<Publication>,
    _residence: Arc<Mutex<State>>,
}
impl SavedDocument {
    /// Fresh Open has its own import version. Verify actual retained inode
    /// and immutable content rather than equating two publication sequences.
    pub fn matches_reopened(&self, opened: &OpenedDocument) -> bool {
        let Ok(slot) = self.publication.file.try_lock() else {
            return false;
        };
        let Some((pin, saved)) = slot.as_ref() else {
            return false;
        };
        if *saved != opened.stamp
            || pin.metadata().ok().as_ref().map(directory::stamp) != Some(*saved)
        {
            return false;
        }
        let a = self.reference.reference();
        let b = opened.reference.reference();
        let (Ok(state), Ok(encoded), Ok(text)) = (
            self._residence.try_lock(),
            self.reference.encode(),
            TextDocument::decode(opened.document()),
        ) else {
            return false;
        };
        a.identity == b.identity
            && a.extent == b.extent
            && state.store.load_encoded(&encoded).ok() == Some(text.text)
    }
}
struct Creator {
    parent: File,
    root: Arc<Membership>,
    name: CString,
    request: Box<[u8]>,
    text: Box<[u8]>,
    kind: KindId,
    reference: Vec<u8>,
    state: Arc<Mutex<State>>,
    publication: Arc<Publication>,
}

fn component(name: &str) -> Result<CString, CreateRefusal> {
    if name.is_empty()
        || name.len() > 255
        || matches!(name, "." | "..")
        || name.contains(['/', '\\'])
        || name.chars().any(char::is_control)
    {
        return Err(CreateRefusal::InvalidName);
    }
    CString::new(name).map_err(|_| CreateRefusal::InvalidName)
}

/// Trusted, idle owner entrance. The live membership and separately granted
/// parent must agree. Only an existing revisioned Notebook output is accepted.
pub fn install_create(
    host: &mut StdHost,
    list: &InstalledListing,
    g: CreateGrant<'_>,
) -> Result<InstalledCreate, OpenError> {
    let name = component(g.name)?;
    let root = list.membership.upgrade().ok_or(OpenError::Withdrawn)?;
    if host.native_source_planning_grant() != Some(&root.grant) {
        return Err(OpenError::Withdrawn);
    }
    // List root and identities, supplied parent, candidate and metadata pin.
    if root.entries.len() + 4 > usize::from(g.maximum_handles) {
        return Err(OpenError::Limit);
    }
    if !root
        .directory
        .same_root(&g.parent)
        .map_err(OpenError::Membership)?
    {
        return Err(CreateRefusal::WrongRoot.into());
    }
    // A directory O_PATH descriptor cannot sync the publication.
    // SAFETY: the grant retains the descriptor throughout this query.
    let flags = unsafe { libc::fcntl(g.parent.as_raw_fd(), libc::F_GETFL) };
    if flags < 0 || flags & libc::O_PATH != 0 {
        return Err(OpenError::Permission);
    }
    root.directory
        .check_collection()
        .map_err(|_| CreateRefusal::StaleScope)?;
    if root.entries.iter().any(|e| e.name == name) {
        return Err(CreateRefusal::Exists.into());
    }
    if g.origin.is_empty()
        || g.origin.len() > 64
        || !g.origin.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(OpenError::InvalidText);
    }
    let edit = TextDocument::decode(g.expected).map_err(|_| OpenError::InvalidText)?;
    if edit.revision == 0 {
        return Err(CreateRefusal::StaleEdit.into());
    }
    if !(1..=256).contains(&g.text_bytes) || edit.text.len() > g.text_bytes as usize {
        return Err(OpenError::Limit);
    }
    let text = kind_id("value/text");
    let output = conduit_data::maximum_data_reference_encoded_bytes(text.as_str())
        .ok_or(OpenError::Storage)?;
    if output > g.reference_bytes as usize {
        return Err(OpenError::Pressure);
    }
    let schema = schema::Schema::new()?;
    let document_id = fresh_id()?;
    let request = schema.create_request(&root, g.name, g.origin, &document_id, edit)?;
    let budget = worker_budget();
    let extent = (request.len(), output);
    if budget
        .backing_bytes(extent.0 as u32, output as u32)
        .map_err(|_| OpenError::Limit)?
        > g.worker_bytes
    {
        return Err(OpenError::Limit);
    }
    let namespace = DataGenerationNamespace::new(&document_id).map_err(|_| OpenError::Storage)?;
    let bytes = g.text_bytes as usize;
    let store = PreparedDataGenerationStore::new(namespace, text.clone(), 1, bytes, bytes)
        .map_err(|_| OpenError::Storage)?;
    let state = Arc::new(Mutex::new(State {
        armed: false,
        spent: false,
        failure: None,
        store,
    }));
    let publication = Arc::new(Publication {
        linked: AtomicBool::new(false),
        file: Mutex::new(None),
    });
    let kind = schema.create_kind()?;
    let generation = fresh_id()?;
    retire_list(host)?;
    let mut def = definition::selected(
        host.advertisement(),
        kind,
        &root.scope,
        &generation,
        extent,
        budget,
        g.worker_bytes,
    )?;
    def.resource_bytes += 2 * u64::from(g.text_bytes);
    let transfer = Transfer {
        document_id,
        request: request.clone(),
        output: output as u32,
        grant: def.grant.clone(),
        state: state.clone(),
    };
    let installed = InstalledCreate {
        destination: Arc::new(CreateDestination {
            origin: g.origin.into(),
            scope: ResourceCollectionId(root.scope.clone()),
            listing_revision: ResourceGenerationId(root.revision.clone()),
            name: g.name.into(),
        }),
        transfer,
        expected: g.expected.into(),
        publication: publication.clone(),
    };
    let worker = Creator {
        root,
        parent: g.parent,
        name,
        request,
        text: edit.text.into(),
        kind: text,
        reference: Vec::with_capacity(output),
        state,
        publication,
    };
    // SAFETY: the one-shot provider owns the exact independently supplied
    // parent, immutable candidate and operation bounds before advertisement.
    unsafe { host.install_native_source_worker(def, budget, Box::new(worker)) }
        .map_err(|(_, _, e)| OpenError::Runtime(e))?;
    Ok(installed)
}
impl InstalledCreate {
    pub fn plan(&self, host: &StdHost) -> Result<Plan, OpenError> {
        self.transfer.plan(host)
    }
    pub fn request(&self) -> &[u8] {
        &self.transfer.request
    }
    pub fn run(
        &mut self,
        host: &mut StdHost,
        plan: &Plan,
        current: &[u8],
        control: &RunControl,
    ) -> Result<SavedDocument, OpenError> {
        if current != self.expected.as_ref() {
            return Err(CreateRefusal::StaleEdit.into());
        }
        let edit = TextDocument::decode(current).map_err(|_| OpenError::InvalidText)?;
        let (report, wire) = self
            .transfer
            .dispatch(host, plan, control, "created")
            .map_err(|err| {
                if matches!(err, OpenError::Replay | OpenError::Withdrawn) {
                    return err;
                }
                if self.publication.linked.load(Ordering::Acquire) {
                    return CreateRefusal::PublishedUnconfirmed.into();
                }
                if matches!(err, OpenError::Uncommitted) {
                    return CreateRefusal::Indeterminate.into();
                }
                err
            })?;
        let state = self
            .transfer
            .state
            .try_lock()
            .map_err(|_| CreateRefusal::PublishedUnconfirmed)?;
        let reference = conduit_data::DataReference::decode_for(&kind_id("value/text"), &wire)
            .map_err(|_| CreateRefusal::PublishedUnconfirmed)?;
        if !self.publication.linked.load(Ordering::Acquire)
            || state.store.load_encoded(&wire).ok() != Some(edit.text)
        {
            return Err(CreateRefusal::PublishedUnconfirmed.into());
        }
        Ok(SavedDocument {
            destination: self.destination.clone(),
            report,
            reference,
            document_id: self.transfer.document_id.clone(),
            revision: edit.revision,
            publication: self.publication.clone(),
            _residence: self.transfer.state.clone(),
        })
    }
}

// SAFETY: cooperative local filesystem only. One staged write, one link,
// fixed sync and metadata work. No waiting on locks, allocation or retries.
// A late commit is never reported as safely cancelled.
unsafe impl NativeSourceWorkerProvider for Creator {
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
            let mut slot = self
                .publication
                .file
                .try_lock()
                .map_err(|_| OpenError::Storage)?;
            state
                .store
                .publish_into(&self.kind, &self.text, &mut self.reference)
                .map_err(|_| OpenError::Storage)?;
            let n = self.reference.len();
            let destination = output.get_mut(..n).ok_or(OpenError::Pressure)?;
            let check = || {
                if context.should_stop() {
                    return Err(CreateRefusal::Cancelled);
                }
                self.root
                    .directory
                    .check_collection()
                    .map_err(|_| CreateRefusal::StaleScope)
            };
            *slot = Some(publication::publish(
                &self.parent,
                &self.name,
                &self.text,
                check,
                publication::write_once,
                &self.publication.linked,
            )?);
            destination.copy_from_slice(&self.reference);
            Ok(n)
        })();
        result.map_err(|e| {
            state.failure = Some(e);
            WorkerFailure::Provider
        })
    }
}
