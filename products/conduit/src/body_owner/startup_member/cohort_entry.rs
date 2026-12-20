//! Explicit installed selections for an original Owner's retained workset.
use super::{
    fragment_planning::{propose_cohort_plan, FragmentPlotSelection, PreparedCohortWorkset},
    fragments::{FragmentCohortRunTurn, FragmentMemberCohort},
    *,
};
use conduit_planner::PlanningOptions;
#[path = "cohort_entry/plot_selection.rs"]
mod plot_selection;
use conduit_std_host::{RunControl, RunControlRequestId};
use plot_selection::PlotSelection;
use std::collections::{BTreeSet, VecDeque};

// A selected member can advertise a full std catalog. Keep the complete
// advertisement for current-member checks within the local control envelope.
pub(crate) const MAXIMUM_STARTUP_SELECTION_BYTES: u64 = 1536 * 1024;

#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum StartupSelection {
    Single(Box<StartupMemberSelection>),
    Cohort(CohortSelection),
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CohortSelection {
    schema: String,
    members: Vec<StartupMemberSelection>,
    plots: Vec<PlotSelection>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    masks: Vec<MaskSelection>,
    #[serde(default)]
    body_time: Option<conduit_core::BodyTimeRequirement>,
    #[serde(default, skip_serializing_if = "VecDeque::is_empty")]
    renewal_rendezvous: VecDeque<Vec<conduit_body::RunningHostRendezvousDescriptor>>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MaskSelection {
    source: String,
    plot: PlotSelection,
}

impl StartupSelection {
    pub(crate) fn validate_renewals(&self, renewals: u16, lease_millis: u64) -> Result<(), String> {
        match self {
            Self::Single(_) if renewals == 0 => Ok(()),
            Self::Single(_) => Err("prepared renewal requires a selected member cohort".into()),
            Self::Cohort(cohort) => cohort.validate_renewals(
                renewals,
                lease_millis,
                crate::durable_host::current_time_millis()?,
            ),
        }
    }

    pub(crate) fn select_renewal_routes(&mut self) -> Result<(), String> {
        let Self::Cohort(cohort) = self else {
            return Err("prepared renewal requires a selected member cohort".into());
        };
        let row = cohort
            .renewal_rendezvous
            .pop_front()
            .ok_or("missing prepared renewal routes")?;
        if row.len() != cohort.members.len() {
            return Err("prepared renewal routes differ from the selected member count".into());
        }
        for (member, descriptor) in cohort.members.iter_mut().zip(row) {
            member.rendezvous = descriptor;
        }
        Ok(())
    }

    pub(crate) fn read(path: &Path) -> Result<Self, String> {
        let mut bytes = read_selection(path)?;
        let decoded =
            serde_json::from_slice(&bytes).map_err(|_| "startup member selection is malformed");
        let length = bytes.len();
        bytes.fill(0);
        let selection = decoded?;
        if matches!(selection, Self::Single(_)) && length > 64 * 1024 {
            return Err("single startup member selection exceeds its finite input bound".into());
        }
        Ok(selection)
    }
}

fn read_selection(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    let file =
        std::fs::File::open(path).map_err(|_| "startup member selection could not be opened")?;
    file.take(MAXIMUM_STARTUP_SELECTION_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "startup member selection could not be read")?;
    if bytes.is_empty() || bytes.len() as u64 > MAXIMUM_STARTUP_SELECTION_BYTES {
        return Err("startup member selection exceeds its finite input bound".into());
    }
    Ok(bytes)
}

impl CohortSelection {
    fn validate_renewals(&self, renewals: u16, lease_millis: u64, now: u64) -> Result<(), String> {
        if self.renewal_rendezvous.len() != usize::from(renewals) {
            return Err("select one fresh rendezvous set per requested cohort renewal".into());
        }
        if renewals == 0 {
            return Ok(());
        }
        self.validate()?;
        let mut seen: Vec<&conduit_body::RunningHostRendezvousDescriptor> = Vec::new();
        let mut required_until = now;
        let first = self
            .members
            .iter()
            .map(|member| &member.rendezvous)
            .collect::<Vec<_>>();
        for descriptors in std::iter::once(first).chain(
            self.renewal_rendezvous
                .iter()
                .map(|row| row.iter().collect()),
        ) {
            required_until = required_until
                .checked_add(lease_millis)
                .ok_or("prepared renewal deadline overflows")?;
            if descriptors.len() != self.members.len() {
                return Err("prepared renewal routes must cover every selected member".into());
            }
            for (member, descriptor) in self.members.iter().zip(descriptors) {
                descriptor
                    .validate(now)
                    .map_err(|_| "prepared renewal route is invalid or expired")?;
                if !descriptor.candidates.iter().any(|candidate| {
                    candidate.candidate_id == member.candidate_id
                        && candidate.line_family
                            == conduit_body::RendezvousLineFamily::AuthenticatedTlsStream
                        && candidate.maximum_attempts == 1
                        && candidate.expires_at_millis >= required_until
                }) {
                    return Err(
                        "prepared renewal route does not cover its selected member lease".into(),
                    );
                }
                if seen.iter().any(|prior| descriptor.same_session(prior)) {
                    return Err("prepared renewal repeats a one-use session".into());
                }
                seen.push(descriptor);
            }
        }
        Ok(())
    }

    fn validate(&self) -> Result<(), String> {
        if self.schema != "conduit.body/startup-member-cohort@1"
            || !(1..=conduit_body::MAX_BODY_PARTS).contains(&self.members.len())
            || !(1..=conduit_body::MAX_BODY_PLOTS).contains(&self.plots.len())
            || self.masks.len() > conduit_body::MAX_BODY_MASK_CHAINS
        {
            return Err("invalid bounded startup member cohort".into());
        }
        let unique = self
            .plots
            .iter()
            .map(|plot| &plot.checked_plot_id)
            .collect::<BTreeSet<_>>();
        if unique.len() != self.plots.len() {
            return Err("startup member cohort repeats a checked Plot".into());
        }
        Ok(())
    }
}

pub(crate) struct CohortWorker {
    cohort: FragmentMemberCohort,
    control: RunControl,
    stopped: bool,
}

impl Owner {
    pub(crate) fn start_cohort_service_run(
        &mut self,
        root: &Path,
        maximum_millis: u64,
        selection: CohortSelection,
    ) -> Result<CohortWorker, String> {
        if !cfg!(unix) {
            return Err("installed member cohort requires a native Unix Host".into());
        }
        let phase = std::time::Instant::now();
        selection.validate()?;
        if !(1..=super::super::continuing::MAXIMUM_SERVICE_RUN_MILLIS).contains(&maximum_millis) {
            return Err("member cohort requires a finite service deadline".into());
        }
        self.ensure_execution_retained(root)?;
        self.member_carrier_peer()?;
        super::super::state::require_execution_capacity_for(
            root,
            2 * (1 + selection.renewal_rendezvous.len()),
        )?;
        eprintln!(
            "rehearsal renewal phase=start-validate-and-capacity elapsed_us={}",
            phase.elapsed().as_micros()
        );
        let phase = std::time::Instant::now();
        let sources = super::super::super::retained_source::workset(root)?
            .ok_or("retained complete workset Source is unavailable")?;
        eprintln!(
            "rehearsal renewal phase=start-read-workset elapsed_us={}",
            phase.elapsed().as_micros()
        );
        let phase = std::time::Instant::now();
        let partitions = self.prepare_cohort_selection(
            &self.session.evidence().body.workset,
            &sources,
            &selection,
        )?;
        eprintln!(
            "rehearsal renewal phase=start-prepare-selection elapsed_us={}",
            phase.elapsed().as_micros()
        );
        let phase = std::time::Instant::now();
        let mut partitions = partitions;
        let admitted_masks = std::mem::take(&mut partitions.admitted_masks);
        self.propose_fragment_member_plans(partitions, selection.body_time)?;
        eprintln!(
            "rehearsal renewal phase=start-propose-plan elapsed_us={}",
            phase.elapsed().as_micros()
        );
        let phase = std::time::Instant::now();
        self.persist(root)?;
        eprintln!(
            "rehearsal renewal phase=start-persist-proposal elapsed_us={}",
            phase.elapsed().as_micros()
        );
        let phase = std::time::Instant::now();
        let members: Vec<_> = selection.members.iter().collect();
        let control = RunControl::default();
        let cohort = self.prepare_fragment_member_cohort(
            &members,
            maximum_millis,
            &control,
            admitted_masks,
            &sources,
        )?;
        eprintln!(
            "rehearsal renewal phase=start-prepare-members elapsed_us={}",
            phase.elapsed().as_micros()
        );
        Ok(CohortWorker {
            cohort,
            control,
            stopped: false,
        })
    }
}

impl Owner {
    #[cfg(target_os = "linux")]
    pub(in crate::durable_host::owner) fn preflight_cohort_workset(
        &self,
        workset: &conduit_body::BodyWorkset,
        sources: &[super::super::super::retained_source::RetainedPlotSource],
        selection: &CohortSelection,
        staged: &conduit_body::BodyLifecycleSession,
    ) -> Result<(), String> {
        let partitions = self.prepare_cohort_selection(workset, sources, selection)?;
        propose_cohort_plan(
            &mut staged.clone(),
            self.host.advertisement(),
            partitions,
            selection.body_time.clone(),
        )
    }

    fn prepare_cohort_selection(
        &self,
        workset: &conduit_body::BodyWorkset,
        sources: &[super::super::super::retained_source::RetainedPlotSource],
        selection: &CohortSelection,
    ) -> Result<PreparedCohortWorkset, String> {
        selection.validate()?;
        if sources.len() != selection.plots.len() {
            return Err("member cohort selections must cover the exact retained workset".into());
        }
        let members: Vec<_> = selection.members.iter().collect();
        let masks = selection
            .masks
            .iter()
            .map(|selected| {
                let source = crate::plot_source::parse(&selected.source)?;
                let checked = source.expand_entry_for_authoring()?;
                if checked.expanded.checked_plot_id != selected.plot.checked_plot_id {
                    return Err(
                        "selected Mask Source differs from its checked Plot identity".into(),
                    );
                }
                Ok::<_, String>((source, checked))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let prepared = selection
            .plots
            .iter()
            .chain(selection.masks.iter().map(|mask| &mask.plot))
            .map(PlotSelection::prepare)
            .collect::<Result<Vec<_>, _>>()?;
        let base = [
            BaseImplementationId::from("conduit.base/local@1"),
            BaseImplementationId::from(
                conduit_std_host::remote_cord_sessions::MEMBER_PROTECTED_TCP_BASE,
            ),
        ];
        let coordinator = self.host.advertisement();
        let coordinator_selected = prepared.iter().any(|plot| {
            plot.placements
                .by_gear
                .values()
                .any(|placement| placement.host_id == coordinator.host_id)
        });
        let authority: Vec<_> = members
            .iter()
            .flat_map(|item| item.authority_grants.iter())
            .chain(
                self.host
                    .native_source_planning_grants()
                    .filter(|_| coordinator_selected),
            )
            .cloned()
            .collect();
        let protected: Vec<_> = members
            .iter()
            .flat_map(|item| item.protected_resource_grants.iter().cloned())
            .collect();
        let connection_bases = BTreeMap::new();
        let mut choices = Vec::with_capacity(prepared.len());
        let mut prepared = prepared.iter();
        let mut append = |selected: &PlotSelection, source, checked, mask| {
            let plan = prepared
                .next()
                .ok_or("member Plot choices are incomplete")?;
            choices.push(FragmentPlotSelection {
                mask,
                source,
                checked,
                placements: &plan.placements,
                bases: &base,
                fore_limits: &plan.fore_limits,
                cord_limits: &plan.cord_limits,
                options: PlanningOptions {
                    connection_bases: &connection_bases,
                    line_candidates: &plan.line_candidates,
                    connection_item_capacity: selected.queue_items,
                    connection_byte_capacity: selected.queue_bytes,
                    authority_grants: &authority,
                    protected_resource_grants: &protected,
                    line_offers: &plan.line_offers,
                },
            });
            Ok::<_, String>(())
        };
        for selected in &selection.plots {
            let retained = sources
                .iter()
                .find(|source| source.plot.expanded.checked_plot_id == selected.checked_plot_id)
                .ok_or("selected member Plot is absent from the retained workset")?;
            append(selected, &retained.source, &retained.plot, false)?;
        }
        for (selected, (source, checked)) in selection.masks.iter().zip(&masks) {
            append(&selected.plot, source, checked, true)?;
        }
        self.prepare_fragment_member_workset(
            workset,
            &members,
            &choices,
            crate::durable_host::current_time_millis()?,
        )
    }
}

impl CohortWorker {
    pub(crate) fn retained_clean_deadline(&self, owner: &Owner) -> bool {
        !self.control.stop_requested()
            && !owner.execution_persistence_pending
            && owner.session.realization().is_none()
            && owner.last_execution.as_ref().is_some_and(|receipt| {
                receipt["schema"] == "conduit.body/member-cohort-execution@1"
                    && receipt["disposition"] == "cancelled"
                    && receipt["stop_reason"] == "service-deadline"
                    && receipt["global_play"] == serde_json::json!(self.cohort.play())
                    && self.cohort.matches_member_releases(&receipt["members"])
                    && (receipt["owner_fragment"].is_null()
                        || receipt["owner_fragment"]["release"] == "released")
                    && (receipt["resident"].is_null()
                        || receipt["resident"]["release"] == "released")
            })
    }

    pub(crate) fn request_lull(&self) -> Result<(), String> {
        let request = RunControlRequestId::new("owner/member-cohort-stop")?;
        self.control
            .request_stop(request)
            .map_err(|_| "member cohort stop was already requested")?;
        Ok(())
    }

    pub(crate) fn progress(&mut self, owner: &mut Owner, root: &Path) -> Result<bool, String> {
        if self.stopped {
            if owner.ensure_execution_retained(root).is_err() {
                return Ok(false);
            }
            if owner.session.realization().is_none()
                && owner
                    .last_execution
                    .as_ref()
                    .is_some_and(|receipt| self.cohort.matches_retained_stop(receipt))
            {
                self.cohort.mark_interactions_terminal();
                owner.retire_cohort_interaction_faces(self.cohort.play())?;
                return Ok(true);
            }
            if self.control.stop_requested() {
                let result = owner.cancel_after_drive_refusal(root, &mut self.cohort);
                if owner.execution_persistence_pending {
                    return Ok(false);
                }
                return result;
            }
            return Ok(false);
        }
        match owner.advance_fragment_cohort_run(root, &mut self.cohort, &self.control) {
            Ok(FragmentCohortRunTurn::Released) => Ok(true),
            Ok(_) => Ok(false),
            Err(error) => {
                self.stopped = true;
                if owner.last_execution.as_ref().is_some_and(|record| {
                    self.cohort.matches_retained_stop(record)
                        || (record["schema"] == "conduit.body/member-cohort-execution@1"
                            && record.get("member_stop_failure").is_some()
                            && record["global_play"] == serde_json::json!(self.cohort.play()))
                }) {
                    return Ok(false);
                }
                let playback = self.cohort.observe_mask_playback();
                let receipt = serde_json::json!({
                    "schema":"conduit.body/member-cohort-execution@1",
                    "disposition":"interrupted",
                    "mask": self.cohort.mask_receipt(),
                    "mask_observation_failure": playback.err(),
                    "global_play":self.cohort.play(),
                    "diagnostic":error,
                    "last_pressured_member": self.cohort.last_pressured_member(),
                });
                // Keep carrier custody available while the retained write recovers.
                let _ = owner.retain_execution(root, owner.session.clone(), receipt);
                Ok(false)
            }
        }
    }
}
