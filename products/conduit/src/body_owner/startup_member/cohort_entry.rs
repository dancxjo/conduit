//! Explicit installed selections for an original Owner's retained workset.
use super::{
    fragment_planning::{propose_cohort_plan, FragmentPlotSelection},
    fragments::{FragmentCohortRunTurn, FragmentMemberCohort},
    *,
};
use conduit_core::{CapabilityId, CheckedPlotId, GearId, HostId, LineId, LineOffer, PortId};
use conduit_planner::{
    ConnectionEndpoints, ConnectionQueueLimits, PlacementChoice, PlacementChoices, PlanningOptions,
};
use conduit_std_host::{RunControl, RunControlRequestId};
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
    #[serde(default)]
    body_time: Option<conduit_core::BodyTimeRequirement>,
    #[serde(default, skip_serializing_if = "VecDeque::is_empty")]
    renewal_rendezvous: VecDeque<Vec<conduit_body::RunningHostRendezvousDescriptor>>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlotSelection {
    checked_plot_id: CheckedPlotId,
    placements: Vec<SelectedPlacement>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    cords: Vec<SelectedCord>,
    lines: Vec<SelectedLine>,
    queue_items: u16,
    queue_bytes: u32,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectedPlacement {
    gear: GearId,
    host: HostId,
    capability: CapabilityId,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectedCord {
    source_gear: GearId,
    source_port: PortId,
    sink_gear: GearId,
    sink_port: PortId,
    queue_items: u16,
    queue_bytes: u32,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectedLine {
    source: GearId,
    sink: GearId,
    offer: LineOffer,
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
            || !(2..=conduit_body::MAX_BODY_PARTS).contains(&self.members.len())
            || !(1..=conduit_body::MAX_BODY_PLOTS).contains(&self.plots.len())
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

struct PlotChoices {
    placements: PlacementChoices,
    line_candidates: BTreeMap<(GearId, GearId), Vec<LineId>>,
    line_offers: Vec<LineOffer>,
    cord_limits: BTreeMap<ConnectionEndpoints, ConnectionQueueLimits>,
}

impl PlotSelection {
    fn prepare(&self) -> Result<PlotChoices, String> {
        let mut placements = BTreeMap::new();
        for item in &self.placements {
            let choice = PlacementChoice {
                host_id: item.host.clone(),
                capability_id: item.capability.clone(),
            };
            if placements.insert(item.gear.clone(), choice).is_some() {
                return Err("startup member Plot repeats a Gear placement".into());
            }
        }
        let mut line_candidates = BTreeMap::<_, Vec<_>>::new();
        let mut line_offers = BTreeMap::new();
        for item in &self.lines {
            let id = item.offer.line_id.clone();
            if item.offer.binding.base.as_str()
                != conduit_std_host::remote_cord_sessions::MEMBER_PROTECTED_TCP_BASE
                || line_offers
                    .get(&id)
                    .is_some_and(|previous| previous != &item.offer)
            {
                return Err("startup member Plot requires exact protected TCP offers".into());
            }
            let candidates = line_candidates
                .entry((item.source.clone(), item.sink.clone()))
                .or_default();
            if candidates.contains(&id) {
                return Err("startup member Plot repeats a Line selection".into());
            }
            candidates.push(id.clone());
            line_offers.insert(id, item.offer.clone());
        }
        if self.queue_items == 0 || self.queue_bytes == 0 {
            return Err("startup member Plot requires finite nonzero queue bounds".into());
        }
        let mut cord_limits = BTreeMap::new();
        for cord in &self.cords {
            let endpoints = (
                cord.source_gear.clone(),
                cord.source_port.clone(),
                cord.sink_gear.clone(),
                cord.sink_port.clone(),
            );
            let limits = ConnectionQueueLimits {
                item_capacity: cord.queue_items,
                byte_capacity: cord.queue_bytes,
            };
            if cord_limits.insert(endpoints, limits).is_some() {
                return Err("startup member Plot repeats a Cord queue selection".into());
            }
        }
        Ok(PlotChoices {
            placements: PlacementChoices {
                by_gear: placements,
            },
            line_candidates,
            line_offers: line_offers.into_values().collect(),
            cord_limits,
        })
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
        let sources = super::super::super::retained_source::workset(root)?
            .ok_or("retained complete workset Source is unavailable")?;
        let partitions = self.prepare_cohort_selection(
            &self.session.evidence().body.workset,
            &sources,
            &selection,
        )?;
        self.propose_fragment_member_plans(partitions, selection.body_time)?;
        self.persist(root)?;
        let members: Vec<_> = selection.members.iter().collect();
        let cohort = self.prepare_fragment_member_cohort(&members, maximum_millis)?;
        Ok(CohortWorker {
            cohort,
            control: RunControl::default(),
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
    ) -> Result<Vec<conduit_body::BodyPlotPlan>, String> {
        selection.validate()?;
        if sources.len() != selection.plots.len() {
            return Err("member cohort selections must cover the exact retained workset".into());
        }
        let members: Vec<_> = selection.members.iter().collect();
        let prepared = selection
            .plots
            .iter()
            .map(PlotSelection::prepare)
            .collect::<Result<Vec<_>, _>>()?;
        let base = [
            BaseImplementationId::from("conduit.base/local@1"),
            BaseImplementationId::from(
                conduit_std_host::remote_cord_sessions::MEMBER_PROTECTED_TCP_BASE,
            ),
        ];
        let authority: Vec<_> = members
            .iter()
            .flat_map(|item| item.authority_grants.iter().cloned())
            .collect();
        let protected: Vec<_> = members
            .iter()
            .flat_map(|item| item.protected_resource_grants.iter().cloned())
            .collect();
        let connection_bases = BTreeMap::new();
        let fore_limits = BTreeMap::new();
        let choices = selection
            .plots
            .iter()
            .zip(&prepared)
            .map(|(selected, plan)| {
                let retained = sources
                    .iter()
                    .find(|source| source.plot.expanded.checked_plot_id == selected.checked_plot_id)
                    .ok_or("selected member Plot is absent from the retained workset")?;
                Ok(FragmentPlotSelection {
                    source: &retained.source,
                    checked: &retained.plot,
                    placements: &plan.placements,
                    bases: &base,
                    fore_limits: &fore_limits,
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
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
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
                && owner.last_execution.as_ref().is_some_and(|receipt| {
                    receipt["disposition"] == "cancelled"
                        && receipt["global_play"] == serde_json::json!(self.cohort.play())
                })
            {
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
                    record["schema"] == "conduit.body/member-cohort-execution@1"
                        && (record["disposition"] == "terminal"
                            || record["disposition"] == "cancelled"
                            || record.get("member_stop_failure").is_some())
                        && record["global_play"] == serde_json::json!(self.cohort.play())
                }) {
                    return Ok(false);
                }
                let receipt = serde_json::json!({
                    "schema":"conduit.body/member-cohort-execution@1",
                    "disposition":"interrupted",
                    "global_play":self.cohort.play(),
                    "diagnostic":error,
                });
                // Keep carrier custody available while the retained write recovers.
                let _ = owner.retain_execution(root, owner.session.clone(), receipt);
                Ok(false)
            }
        }
    }
}

#[cfg(test)]
#[path = "cohort_entry/tests.rs"]
mod tests;
