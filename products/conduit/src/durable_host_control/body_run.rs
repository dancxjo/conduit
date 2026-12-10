//! Service-owned finite Body Play control and its local client entrance.
use super::body::HostSource;
#[cfg(any(unix, windows))]
use super::body::{call, token};
use super::DurableHostRuntime;
#[cfg(any(unix, windows))]
use super::{Request, Response, PROTOCOL};
use conduit_face::{FaceInteraction, MaskShow};
use conduit_std_host::BodyLiveForeAdmission;
use std::{
    path::Path,
    time::{Duration, Instant},
};

pub(super) struct BodyRenewal {
    maximum_millis: u64,
    remaining: u16,
    cohort: Option<Box<crate::durable_host::owner::CohortSelection>>,
}

pub(super) enum OwnedRunWorker {
    Notebook(Box<crate::durable_host::owner::NotebookWaitingWorker>),
    General(crate::durable_host::owner::RunWorker),
    Cohort(Box<crate::durable_host::owner::CohortWorker>),
    Todo(Box<crate::durable_host::owner::TodoWaitingWorker>),
    Thermostat(Box<crate::durable_host::owner::ThermostatWorker>),
}

impl OwnedRunWorker {
    fn progress(
        &mut self,
        owner: &mut crate::durable_host::owner::Owner,
        root: &Path,
    ) -> Result<bool, String> {
        match self {
            Self::Notebook(worker) => worker.progress(owner, root).map(|result| result.is_some()),
            Self::General(worker) => worker.progress(owner, root),
            Self::Cohort(worker) => worker.progress(owner, root),
            Self::Thermostat(worker) => worker.progress(owner, root),
            Self::Todo(worker) => {
                let committed = worker.progress(owner, root)?;
                Ok(committed.is_some() || worker.is_finished())
            }
        }
    }

    fn request_lull(&self) -> Result<(), String> {
        match self {
            Self::Notebook(worker) => worker.request_lull(),
            Self::General(worker) => worker.request_lull(),
            Self::Cohort(worker) => worker.request_lull(),
            Self::Thermostat(worker) => worker.request_lull(),
            Self::Todo(worker) => worker.request_lull(),
        }
    }
}

impl DurableHostRuntime {
    /// A returned success means the exact checkpoint output and terminal Sign
    /// were retained. A slow or lost local reply is outcome-unknown, never an
    /// acknowledgement of mere Host queue staging.
    pub(super) fn submit_owned_todo_action(
        &mut self,
        show: &MaskShow,
        interaction: &FaceInteraction,
    ) -> Result<serde_json::Value, String> {
        let committed = match &self.host {
            HostSource::Body {
                owner,
                running: None,
                ..
            } if owner.has_verified_todo() => {
                Some(owner.resolve_committed_todo_interaction(show, interaction)?)
            }
            _ => None,
        };
        if let Some(resolved) = committed {
            return self.submit_committed_todo_action(show, interaction, resolved);
        }
        self.submit_waiting_todo_action(show, interaction, None)
    }

    pub(super) fn submit_committed_todo_action(
        &mut self,
        show: &MaskShow,
        interaction: &FaceInteraction,
        resolved: (conduit_todo_plot::TodoState, conduit_todo_plot::TodoCommand),
    ) -> Result<serde_json::Value, String> {
        self.start_owned_body(5_000, None)?;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            self.progress_owned_body()?;
            if matches!(&self.host, HostSource::Body { owner, .. } if owner.current_play_id().is_some())
            {
                break;
            }
            if Instant::now() >= deadline {
                return Err(super::CONTROL_OUTCOME_UNKNOWN.into());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut result = self.submit_waiting_todo_action(show, interaction, Some(resolved))?;
        result["initiating_show"] =
            serde_json::to_value(show).map_err(|error| error.to_string())?;
        result["initiating_action"] =
            serde_json::to_value(interaction).map_err(|error| error.to_string())?;
        Ok(result)
    }

    fn submit_waiting_todo_action(
        &mut self,
        show: &MaskShow,
        interaction: &FaceInteraction,
        resolved: Option<(conduit_todo_plot::TodoState, conduit_todo_plot::TodoCommand)>,
    ) -> Result<serde_json::Value, String> {
        let selected = crate::durable_host::selected_todo_checkpoint(match &self.host {
            HostSource::Body { root, .. } => root,
            _ => return Err("installed Todo does not own a Body".into()),
        })?
        .ok_or("installed Todo has no selected checkpoint residence")?;
        let HostSource::Body {
            owner,
            root,
            running,
        } = &mut self.host
        else {
            return Err("installed Todo has no current waiting Play".into());
        };
        let Some(OwnedRunWorker::Todo(worker)) = running else {
            return Err("installed Todo has no current waiting Play".into());
        };
        let previous_generation = owner.host.advertisement().offer_generation;
        let admitted = match resolved {
            Some((state, command)) => {
                worker.submit_committed_action(owner, &state, &command, show, interaction)?
            }
            None => worker.submit_interaction(owner, show, interaction)?,
        };
        if admitted == BodyLiveForeAdmission::Full {
            return Err("Todo command Fore is full".into());
        }
        let deadline = Instant::now()
            + super::body::CONTROL_DEADLINE.saturating_sub(Duration::from_millis(250));
        loop {
            if let Some(committed) = worker.progress(owner, root)? {
                let receipt = owner
                    .todo_commit_receipt()
                    .ok_or("Todo commit receipt was not retained")?
                    .clone();
                *running = None;
                let restored = owner.read_committed_todo(
                    root,
                    &selected.root,
                    &selected.content,
                    &committed,
                    5_000,
                )?;
                let current = owner.host.advertisement();
                if current.offer_generation != previous_generation {
                    crate::durable_host::refresh_offer_generation(
                        root,
                        &current.host_id,
                        &current.boot_id,
                        current.offer_generation,
                    )?;
                }
                if let Some(equipment) = &mut self.selected_speech_equipment {
                    equipment.advance_offer_generation(owner.host.current())?;
                }
                let read_receipt = owner
                    .todo_verified_read_receipt()
                    .ok_or("Todo read receipt was not retained")?
                    .clone();
                return Ok(serde_json::json!({
                    "schema":"conduit.todo/committed-action@1",
                    "interaction_id":interaction.identity,
                    "state_revision":restored.revision,
                    "receipt":receipt,
                    "read_receipt":read_receipt,
                }));
            }
            if Instant::now() >= deadline {
                return Err(super::CONTROL_OUTCOME_UNKNOWN.into());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub(super) fn progress_owned_body(&mut self) -> Result<(), String> {
        let HostSource::Body {
            owner,
            root,
            running,
        } = &mut self.host
        else {
            return Ok(());
        };
        let Some(worker) = running else {
            return Ok(());
        };
        if worker.progress(owner, root)? {
            let can_renew = match worker {
                OwnedRunWorker::General(worker) => worker.retained_clean_deadline(),
                OwnedRunWorker::Cohort(worker) => self
                    .body_renewal
                    .as_ref()
                    .and_then(|renewal| renewal.cohort.as_deref())
                    .is_some_and(|selection| worker.retained_renewal_boundary(owner, selection)),
                _ => false,
            };
            *running = None;
            if let Some(renewal) = self.body_renewal.take().filter(|_| can_renew) {
                let selection = renewal
                    .cohort
                    .map(|mut cohort| -> Result<_, String> {
                        cohort.select_successor_rendezvous()?;
                        Ok(crate::durable_host::owner::StartupSelection::Cohort(
                            *cohort,
                        ))
                    })
                    .transpose()?;

                if let Err(error) = self.start_owned_body_selected(
                    renewal.maximum_millis,
                    None,
                    selection,
                    renewal.remaining - 1,
                    false,
                ) {
                    eprintln!("Body Play renewal refused: {error}");
                }
            }
        }
        Ok(())
    }

    pub(super) fn start_owned_body(
        &mut self,
        maximum_millis: u64,
        todo_new_list: Option<String>,
    ) -> Result<(), String> {
        self.start_owned_body_selected(maximum_millis, todo_new_list, None, 0, false)
    }

    pub(super) fn start_owned_body_selected(
        &mut self,
        maximum_millis: u64,
        todo_new_list: Option<String>,
        startup_member: Option<crate::durable_host::owner::StartupSelection>,
        renewals: u16,
        authorize_startup_chime: bool,
    ) -> Result<(), String> {
        if authorize_startup_chime
            && (renewals > 0 || startup_member.is_some() || todo_new_list.is_some())
        {
            return Err("startup chime authorization requires a single local Wake".into());
        }
        if renewals > 96
            || (renewals > 0
                && (matches!(
                    &startup_member,
                    Some(crate::durable_host::owner::StartupSelection::Single(_))
                ) || todo_new_list.is_some()))
        {
            return Err("renewal requires a general local run or a member cohort and at most 96 additional Plays".into());
        }
        if startup_member.is_some() && todo_new_list.is_some() {
            return Err("member startup cannot mutate the retained workset".into());
        }
        let next_todo = match &self.host {
            HostSource::Body { owner, root, .. }
                if todo_new_list.is_none() && owner.has_verified_todo() =>
            {
                Some(crate::durable_host::next_selected_todo_checkpoint(root)?)
            }
            _ => None,
        };
        let selected = if todo_new_list.is_some() {
            Some(
                crate::durable_host::selected_todo_checkpoint(match &self.host {
                    HostSource::Body { root, .. } => root,
                    _ => return Err("installed Host does not own a Body".into()),
                })?
                .ok_or("installed Host has no selected Todo checkpoint residence")?,
            )
        } else {
            None
        };
        #[cfg(unix)]
        if super::terminal_attach::is_attached(self) {
            return Err("terminal-attachment-must-detach-before-start".into());
        }
        let HostSource::Body {
            owner,
            root,
            running,
        } = &mut self.host
        else {
            return Err("installed Host does not own a live Body session".into());
        };
        if running.is_some() {
            return Err("Body Play is already running".into());
        }
        if authorize_startup_chime
            && (next_todo.is_some() || owner.has_open_notebook() || owner.is_thermostat())
        {
            return Err("startup chime authorization requires a general local Body Play".into());
        }
        if let Some(selection) = startup_member {
            use crate::durable_host::owner::StartupSelection;
            *running = Some(match selection {
                StartupSelection::Single(selection) => OwnedRunWorker::General(
                    owner.start_member_service_run(root, maximum_millis, *selection)?,
                ),
                StartupSelection::Cohort(selection) => {
                    selection.validate_renewal_rendezvous(renewals)?;
                    let worker =
                        owner.start_cohort_service_run(root, maximum_millis, &selection)?;
                    self.body_renewal = (renewals > 0).then(|| BodyRenewal {
                        maximum_millis,
                        remaining: renewals,
                        cohort: Some(Box::new(selection)),
                    });
                    OwnedRunWorker::Cohort(Box::new(worker))
                }
            });
            return Ok(());
        }
        if renewals > 0
            && (next_todo.is_some() || owner.has_open_notebook() || owner.is_thermostat())
        {
            return Err("renewal requires a general local Body Play".into());
        }
        let previous_generation = owner.host.advertisement().offer_generation;
        *running = Some(match (todo_new_list, selected, next_todo) {
            (Some(list_key), Some(selected), None) => {
                OwnedRunWorker::Todo(Box::new(owner.start_selected_new_todo_list(
                    root,
                    selected.root,
                    &selected.content,
                    list_key,
                    maximum_millis,
                )?))
            }
            (None, None, Some(next)) => OwnedRunWorker::Todo(Box::new(
                owner.start_next_todo_action(root, &next, maximum_millis)?,
            )),
            (None, None, None) => {
                if owner.has_open_notebook() {
                    OwnedRunWorker::Notebook(Box::new(
                        owner.start_notebook_waiting(root, maximum_millis)?,
                    ))
                } else if owner.is_thermostat() {
                    OwnedRunWorker::Thermostat(Box::new(
                        owner.start_thermostat_run(root, maximum_millis)?,
                    ))
                } else {
                    OwnedRunWorker::General(owner.start_service_run(
                        root,
                        maximum_millis,
                        authorize_startup_chime,
                        renewals,
                    )?)
                }
            }
            _ => return Err("selected Todo list and Host residence differ".into()),
        });
        let current = owner.host.advertisement();
        if current.offer_generation != previous_generation {
            crate::durable_host::refresh_offer_generation(
                root,
                &current.host_id,
                &current.boot_id,
                current.offer_generation,
            )?;
        }
        self.body_renewal = (renewals > 0).then_some(BodyRenewal {
            maximum_millis,
            remaining: renewals,
            cohort: None,
        });
        Ok(())
    }

    pub(super) fn request_owned_body_lull(&mut self) -> Result<(Option<String>, bool), String> {
        self.request_owned_body_lull_with_reservation(false)
    }

    pub(super) fn request_owned_body_lull_with_reservation(
        &mut self,
        reserve_next_play: bool,
    ) -> Result<(Option<String>, bool), String> {
        let HostSource::Body {
            owner,
            root,
            running,
        } = &mut self.host
        else {
            return Err("installed Host does not own a live Body session".into());
        };
        if reserve_next_play {
            crate::durable_host::owner::require_execution_capacity_for(
                root,
                1 + usize::from(running.is_some()),
            )?;
        }
        let was_renewing = self.body_renewal.take().is_some();
        if let Some(OwnedRunWorker::General(worker)) = running {
            if was_renewing {
                worker.request_renewing_lull()?;
                return Ok((
                    owner.current_play_id().map(|id| id.as_str().to_owned()),
                    true,
                ));
            }
        }
        if let Some(worker) = running {
            let play = owner.current_play_id().map(|id| id.as_str().to_owned());
            // A prepared member cohort owns tentative fragments before commit.
            // Its control can abort those fragments without an active Play ID.
            if play.is_none() && !matches!(worker, OwnedRunWorker::Cohort(_)) {
                return Err("Body Play has not started yet".into());
            }
            worker.request_lull()?;
            return Ok((play, true));
        }
        owner.lull()?;
        owner.persist(root)?;
        Ok((None, false))
    }
}

#[cfg(any(unix, windows))]
pub(crate) fn start_owned_body(
    state_dir: &Path,
    maximum_millis: u64,
    todo_new_list: Option<String>,
    startup_member: Option<&Path>,
    renewals: u16,
    authorize_startup_chime: bool,
) -> Result<(), String> {
    let startup_member = startup_member
        .map(crate::durable_host::owner::StartupSelection::read)
        .transpose()?
        .map(Box::new);
    let token = token(state_dir)?;
    let request = if renewals == 0 {
        Request::BodyStart {
            protocol: PROTOCOL,
            token,
            maximum_millis,
            todo_new_list,
            startup_member,
            authorize_startup_chime: authorize_startup_chime.then_some(true),
        }
    } else {
        Request::BodyStartRenewing {
            protocol: PROTOCOL,
            token,
            maximum_millis,
            renewals,
            startup_member,
        }
    };
    match call(state_dir, request)? {
        Response::BodyRunRequested {
            protocol: PROTOCOL,
            maximum_millis,
            renewals: acknowledged,
        } if acknowledged == renewals => {
            println!(
                "{}",
                serde_json::json!({
                    "schema":"conduit.body/service-run-requested@1",
                    "maximum_millis":maximum_millis,
                    "renewals":acknowledged,
                    "play_state":"preparing",
                })
            );
            Ok(())
        }
        Response::BodyRunRequested { .. } => Err("Body owner did not acknowledge renewal".into()),
        Response::Refused { code, .. } => Err(format!("Body owner refused start: {code}")),
        _ => Err("Body owner returned the wrong start response".into()),
    }
}

#[cfg(any(unix, windows))]
pub(crate) fn lull_owned_body(state_dir: &Path, reserve_next_play: bool) -> Result<(), String> {
    let token = token(state_dir)?;
    let request = if reserve_next_play {
        Request::BodyMaintenanceLull {
            protocol: PROTOCOL,
            token,
        }
    } else {
        Request::BodyLull {
            protocol: PROTOCOL,
            token,
        }
    };
    match call(state_dir, request)? {
        Response::BodyLullRequested {
            protocol: PROTOCOL,
            active_play_id,
            stop_requested,
        } => {
            let play_state = if stop_requested || active_play_id.is_some() {
                "stop-requested"
            } else {
                "lulled"
            };
            println!(
                "{}",
                serde_json::json!({
                    "schema":"conduit.body/service-lull-requested@1",
                    "active_play_id":active_play_id,
                    "play_state":play_state,
                })
            );
            Ok(())
        }
        Response::Refused { code, .. } => Err(format!("Body owner refused lull: {code}")),
        _ => Err("Body owner returned the wrong lull response".into()),
    }
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn start_owned_body(
    _state_dir: &Path,
    _maximum_millis: u64,
    _todo_new_list: Option<String>,
    _startup_member: Option<&Path>,
    _renewals: u16,
    _authorize_startup_chime: bool,
) -> Result<(), String> {
    Err("service-owned Body Play requires local Unix control".into())
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn lull_owned_body(_state_dir: &Path, _reserve_next_play: bool) -> Result<(), String> {
    Err("service-owned Body Play requires local Unix control".into())
}

#[cfg(all(test, unix))]
#[path = "body_run/renewal_tests.rs"]
mod renewal_tests;
