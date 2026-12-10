//! Explicit installed selections for an original Owner's retained workset.
use super::{
    fragment_planning::FragmentPlotSelection,
    fragments::{FragmentCohortRunTurn, FragmentMemberCohort, ResidentInterruption},
    *,
};
use conduit_core::{CapabilityId, CheckedPlotId, GearId, HostId, LineId, LineOffer, PortId};
use conduit_planner::{
    ConnectionEndpoints, ConnectionQueueLimits, PlacementChoice, PlacementChoices, PlanningOptions,
};
use conduit_std_host::{RunControl, RunControlRequestId};
use std::collections::{BTreeSet, VecDeque};

const MAXIMUM_SELECTION_BYTES: u64 =
    conduit_std_host::body_execution::STARTUP_MEMBER_HOST_OBSERVATION_BYTES as u64;

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum StartupSelection {
    Single(Box<StartupMemberSelection>),
    Cohort(CohortSelection),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CohortSelection {
    schema: String,
    members: Vec<StartupMemberSelection>,
    // One set of one-use descriptors per successor, in the same member order.
    #[serde(default, skip_serializing_if = "VecDeque::is_empty")]
    renewal_rendezvous: VecDeque<Vec<conduit_body::RunningHostRendezvousDescriptor>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    renew_after_completion: bool,
    // An older cohort document may assert its expected placement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    include_owner: Option<bool>,
    #[serde(default)]
    authorize_owner_ryan: bool,
    #[serde(default)]
    authorize_owner_ambient: bool,
    #[serde(default)]
    owner_audio_grants: Vec<conduit_core::AuthorityGrant>,
    plots: Vec<PlotSelection>,
    #[serde(default)]
    pub(super) body_time: Option<conduit_core::BodyTimeRequirement>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlotSelection {
    checked_plot_id: CheckedPlotId,
    placements: Vec<SelectedPlacement>,
    lines: Vec<SelectedLine>,
    queue_items: u16,
    queue_bytes: u32,
    #[serde(default)]
    connection_queues: Vec<SelectedConnectionQueue>,
    #[serde(default)]
    realizations: Vec<conduit_core::RealizationAdvertisement>,
    #[serde(default)]
    resource_observations: Vec<conduit_core::ResourceObservation>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectedConnectionQueue {
    source: GearId,
    source_port: PortId,
    sink: GearId,
    sink_port: PortId,
    items: u16,
    bytes: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectedPlacement {
    gear: GearId,
    host: HostId,
    capability: CapabilityId,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectedLine {
    source: GearId,
    sink: GearId,
    offer: LineOffer,
}

impl StartupSelection {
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
    file.take(MAXIMUM_SELECTION_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "startup member selection could not be read")?;
    if bytes.is_empty() || bytes.len() as u64 > MAXIMUM_SELECTION_BYTES {
        return Err("startup member selection exceeds its finite input bound".into());
    }
    Ok(bytes)
}

impl CohortSelection {
    fn includes_owner(&self, owner: &HostId) -> Result<bool, String> {
        let selected = self.plots.iter().any(|plot| {
            plot.placements
                .iter()
                .any(|placement| &placement.host == owner)
        });
        if self.include_owner.is_some_and(|legacy| legacy != selected) {
            return Err(
                "legacy include_owner assertion differs from the selected placements".into(),
            );
        }
        if self.members.len() + usize::from(selected) < 2
            || (selected && self.body_time.is_some())
            || (!selected
                && (!self.owner_audio_grants.is_empty()
                    || self.authorize_owner_ryan
                    || self.authorize_owner_ambient))
        {
            return Err("invalid bounded startup member cohort".into());
        }
        Ok(selected)
    }

    fn validate(&self) -> Result<(), String> {
        if self.schema != "conduit.body/startup-member-cohort@1"
            || !(1..=conduit_body::MAX_BODY_PARTS).contains(&self.members.len())
            || self.owner_audio_grants.len() > 2
            || !(1..=conduit_body::MAX_BODY_PLOTS).contains(&self.plots.len())
        {
            return Err("invalid bounded startup member cohort".into());
        }
        let unique = self
            .plots
            .iter()
            .map(|plot| &plot.checked_plot_id)
            .collect::<BTreeSet<_>>();
        if self.owner_audio_grants.iter().any(|grant| {
            grant.contract_id.as_str() == conduit_std_offers::AMBIENT_HOME_SOURCE_AUTHORITY
        }) {
            return Err("select the Owner Ambient Home source explicitly".into());
        }
        let audio_kinds = self
            .owner_audio_grants
            .iter()
            .map(|grant| &grant.capability_id)
            .collect::<BTreeSet<_>>();
        if audio_kinds.len() != self.owner_audio_grants.len() {
            return Err("startup member cohort repeats an Owner audio capability".into());
        }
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
    connection_limits: BTreeMap<ConnectionEndpoints, ConnectionQueueLimits>,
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
        let mut connection_limits = BTreeMap::new();
        for queue in &self.connection_queues {
            let ends = (
                queue.source.clone(),
                queue.source_port.clone(),
                queue.sink.clone(),
                queue.sink_port.clone(),
            );
            let limits = ConnectionQueueLimits {
                item_capacity: queue.items,
                byte_capacity: queue.bytes,
            };
            if queue.items == 0
                || queue.bytes == 0
                || connection_limits.insert(ends, limits).is_some()
            {
                return Err(
                    "startup member Plot requires nonzero bounds once per selected Cord".into(),
                );
            }
        }
        Ok(PlotChoices {
            placements: PlacementChoices {
                by_gear: placements,
            },
            line_candidates,
            line_offers: line_offers.into_values().collect(),
            connection_limits,
        })
    }
}

pub(crate) struct CohortWorker {
    cohort: FragmentMemberCohort,
    control: RunControl,
    stopped: bool,
    resident_interruption: Option<ResidentInterruption>,
}

impl Owner {
    pub(crate) fn start_cohort_service_run(
        &mut self,
        root: &Path,
        maximum_millis: u64,
        selection: &CohortSelection,
    ) -> Result<CohortWorker, String> {
        if !cfg!(unix) {
            return Err("installed member cohort requires a native Unix Host".into());
        }
        selection.validate()?;
        if !(1..=super::super::continuing::MAXIMUM_SERVICE_RUN_MILLIS).contains(&maximum_millis) {
            return Err("member cohort requires a finite service deadline".into());
        }
        // A successor's rendezvous may have expired during the preceding Play.
        // Validate it before retaining a proposal. Carrier connect rechecks it
        // against the clock and current member immediately before use.
        let now = crate::durable_host::current_time_millis()?;
        for member in &selection.members {
            member.validate(&member.member.host_advertisement, now)?;
        }
        self.ensure_execution_retained(root)?;
        // Each Play can retain a terminal outcome before release and a
        // second outcome after recording the participants' release.
        super::super::state::require_execution_capacity_for(
            root,
            2 * (1 + selection.renewal_rendezvous.len()),
        )?;
        self.member_carrier_peer()?;
        let sources = super::super::super::retained_source::workset(root)?
            .ok_or("retained complete workset Source is unavailable")?;
        let partitions = self.prepare_cohort_workset(
            &self.session.evidence().body.workset,
            &sources,
            selection,
        )?;
        if selection.renew_after_completion
            && !partitions.iter().any(|plot| {
                plot.plan.completion_policy
                    == conduit_core::PlanCompletionPolicy::SemanticCompletion
            })
        {
            return Err("completion renewal requires a checked semantic completion Plot".into());
        }
        let owner = self.host.advertisement();
        match selection.body_time.clone() {
            Some(requirement) => self.session.propose_with_body_time(
                partitions,
                requirement,
                &owner.host_id,
                &owner.boot_id,
            ),
            None => self
                .session
                .propose(partitions, &owner.host_id, &owner.boot_id),
        }
        .map_err(debug)?;
        self.persist(root)?;
        let members: Vec<_> = selection.members.iter().collect();
        let cohort = self.prepare_fragment_member_cohort(&members, maximum_millis, &sources)?;
        Ok(CohortWorker {
            cohort,
            control: RunControl::default(),
            stopped: false,
            resident_interruption: None,
        })
    }
    pub(in crate::durable_host::owner) fn prepare_cohort_workset(
        &self,
        workset: &conduit_body::BodyWorkset,
        sources: &[super::super::super::retained_source::RetainedPlotSource],
        selection: &CohortSelection,
    ) -> Result<Vec<conduit_body::BodyPlotPlan>, String> {
        selection.validate()?;
        selection.includes_owner(&self.host.advertisement().host_id)?;
        if sources.len() != selection.plots.len() {
            return Err("member cohort selections must cover the exact retained workset".into());
        }
        let members: Vec<_> = selection.members.iter().collect();
        let prepared = selection
            .plots
            .iter()
            .map(|selected| {
                let retained = sources
                    .iter()
                    .find(|source| source.plot.expanded.checked_plot_id == selected.checked_plot_id)
                    .ok_or("selected member Plot is absent from the retained workset")?;
                let mut choice = selected.prepare()?;
                let mut cord_limits = super::super::planning::resident_cord_limits(&retained.plot)?;
                // Explicit selection continues to govern requested Cord bounds.
                cord_limits.append(&mut choice.connection_limits);
                choice.connection_limits = cord_limits;
                let fore_limits = super::super::planning::patchbay_fore_limits(&retained.plot);
                Ok::<_, String>((retained, choice, fore_limits))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let base = [
            BaseImplementationId::from("conduit.base/local@1"),
            BaseImplementationId::from(
                conduit_std_host::remote_cord_sessions::MEMBER_PROTECTED_TCP_BASE,
            ),
        ];
        let mut authority: Vec<_> = members
            .iter()
            .flat_map(|item| item.authority_grants.iter())
            .chain(selection.owner_audio_grants.iter())
            .cloned()
            .collect();
        if selection.authorize_owner_ambient {
            authority.push(self.current_owner_ambient_grant()?.clone());
        }
        if selection.authorize_owner_ryan {
            #[cfg(all(
                target_os = "linux",
                target_arch = "x86_64",
                target_env = "gnu",
                feature = "native-model-backing",
            ))]
            authority.push(self.host.selected_ryan_body_grant()?);
            #[cfg(not(all(
                target_os = "linux",
                target_arch = "x86_64",
                target_env = "gnu",
                feature = "native-model-backing",
            )))]
            return Err("owner Ryan authorization requires native model backing".into());
        }
        let protected: Vec<_> = members
            .iter()
            .flat_map(|item| item.protected_resource_grants.iter().cloned())
            .collect();
        let connection_bases = BTreeMap::new();
        let choices = selection
            .plots
            .iter()
            .zip(&prepared)
            .map(
                |(selected, (retained, plan, fore_limits))| FragmentPlotSelection {
                    source: &retained.source,
                    checked: &retained.plot,
                    placements: &plan.placements,
                    bases: &base,
                    fore_limits,
                    connection_limits: &plan.connection_limits,
                    realizations: &selected.realizations,
                    resource_observations: &selected.resource_observations,
                    options: PlanningOptions {
                        connection_bases: &connection_bases,
                        line_candidates: &plan.line_candidates,
                        connection_item_capacity: selected.queue_items,
                        connection_byte_capacity: selected.queue_bytes,
                        authority_grants: &authority,
                        protected_resource_grants: &protected,
                        line_offers: &plan.line_offers,
                    },
                },
            )
            .collect::<Vec<_>>();
        self.prepare_fragment_workset(
            workset,
            &members,
            &choices,
            crate::durable_host::current_time_millis()?,
        )
    }
}

#[path = "cohort_renewal.rs"]
mod cohort_renewal;

impl CohortWorker {
    pub(crate) fn request_lull(&self) -> Result<(), String> {
        let request = RunControlRequestId::new("owner/member-cohort-stop")?;
        self.control
            .request_stop(request)
            .map_err(|_| "member cohort stop was already requested")?;
        Ok(())
    }

    pub(crate) fn progress(&mut self, owner: &mut Owner, root: &Path) -> Result<bool, String> {
        if self.stopped {
            if let Some(cleanup) = &mut self.resident_interruption {
                let outcome = self.cohort.advance_resident_interruption(owner, cleanup);
                if let Some(outcome) = outcome {
                    self.resident_interruption = None;
                    if let Some(mut record) = owner.last_execution.clone().filter(|record| {
                        record["global_play"] == serde_json::json!(self.cohort.play())
                    }) {
                        record["resident"] = serde_json::json!(self.cohort.resident_receipt());
                        if let Err(error) = outcome {
                            record["resident_cleanup_failure"] = serde_json::json!(error);
                        }
                        let _ = owner.retain_execution(root, owner.session.clone(), record);
                    }
                }
            }
            return Ok(owner.ensure_execution_retained(root).is_ok()
                && self.resident_interruption.is_none()
                && owner.session.realization().is_none()
                && owner.last_execution.as_ref().is_some_and(|receipt| {
                    receipt["schema"] == "conduit.body/member-cohort-execution@1"
                        && matches!(
                            receipt["disposition"].as_str(),
                            Some("aborted-before-commit" | "cancelled")
                        )
                        && receipt["global_play"] == serde_json::json!(self.cohort.play())
                }));
        }
        match owner.advance_fragment_cohort_run(root, &mut self.cohort, &self.control) {
            Ok(FragmentCohortRunTurn::Released) => Ok(true),
            Ok(_) => Ok(false),
            Err(error) => {
                self.stopped = true;
                self.resident_interruption = self.cohort.begin_resident_interruption();
                if owner.last_execution.as_ref().is_some_and(|record| {
                    record["schema"] == "conduit.body/member-cohort-execution@1"
                        && matches!(
                            record["disposition"].as_str(),
                            Some("terminal" | "aborted-before-commit" | "cancelled")
                        )
                        && record["global_play"] == serde_json::json!(self.cohort.play())
                }) {
                    return Ok(false);
                }
                let receipt = serde_json::json!({
                    "schema":"conduit.body/member-cohort-execution@1",
                    "disposition":"interrupted",
                    "global_play":self.cohort.play(),
                    "diagnostic":error,
                    "last_observed_progress":self.cohort.last_observed_progress(),
                    "members":self.cohort.release_receipts(),
                    "resident":self.cohort.resident_receipt(),
                });
                // Keep carrier custody available while the retained write recovers.
                let _ = owner.retain_execution(root, owner.session.clone(), receipt);
                Ok(false)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_remote_member_derives_owner_participation_from_placements() {
        let (root, mut owner) = super::super::super::service_workset_tests::fixture();
        let member = super::super::tests::selected(&mut owner, &root);
        let document = serde_json::json!({
            "schema": "conduit.body/startup-member-cohort@1",
            "members": [member],
            "plots": [{"checked_plot_id":"plot/checked", "placements":[], "lines":[],
                "queue_items":1, "queue_bytes":8}],
        });
        let mut cohort: CohortSelection = serde_json::from_value(document).unwrap();
        let host = &owner.host.advertisement().host_id;
        assert!(cohort.includes_owner(host).is_err());
        cohort.plots[0].placements.push(SelectedPlacement {
            gear: "ambient/source".into(),
            host: host.clone(),
            capability: "ambient-fixture".into(),
        });
        assert!(cohort.includes_owner(host).unwrap());
        cohort.include_owner = Some(false);
        assert!(cohort.includes_owner(host).is_err());
        cohort.include_owner = Some(true);
        assert!(cohort.includes_owner(host).unwrap());
        cohort.members.clear();
        assert!(cohort.validate().is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn owner_audio_scope_is_explicit_and_rejects_repeated_capabilities() {
        let (root, mut owner) = super::super::super::service_workset_tests::fixture();
        let member = super::super::tests::selected(&mut owner, &root);
        let document = serde_json::json!({
            "schema": "conduit.body/startup-member-cohort@1",
            "members": [member, member],
            "include_owner": true,
            "plots": [{"checked_plot_id":"plot/checked", "placements":[], "lines":[],
                "queue_items":1, "queue_bytes":8}],
        });
        let mut cohort: CohortSelection = serde_json::from_value(document).unwrap();
        let current = owner.host.advertisement();
        let microphone = conduit_std_offers::standing_microphone_pcm_offer();
        let grant = conduit_core::authority_grant(
            "grant/fixture",
            &microphone.authority_requirements[0],
            current.host_id.clone(),
            current.boot_id.clone(),
            microphone.capability_id,
        );
        cohort.owner_audio_grants.push(grant.clone());
        assert!(cohort.includes_owner(&current.host_id).is_err());
        cohort.plots[0].placements.push(SelectedPlacement {
            gear: "mic".into(),
            host: current.host_id.clone(),
            capability: grant.capability_id.clone(),
        });
        assert!(cohort.includes_owner(&current.host_id).unwrap());
        cohort.validate().unwrap();
        cohort.owner_audio_grants.push(grant);
        assert!(cohort.validate().is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cohort_selection_preserves_exact_per_cord_queue_bounds() {
        let queue = serde_json::json!({
            "source":"capture", "source_port":"pcm", "sink":"endpoint", "sink_port":"frames",
            "items": 1, "bytes": 4096
        });
        let mut plot: PlotSelection = serde_json::from_value(serde_json::json!({
            "checked_plot_id":"plot/checked", "placements":[], "lines":[],
            "queue_items":1, "queue_bytes":16, "connection_queues":[queue],
        }))
        .unwrap();
        let choices = plot.prepare().unwrap();
        assert_eq!(
            choices.connection_limits.get(&(
                "capture".into(),
                "pcm".into(),
                "endpoint".into(),
                "frames".into()
            )),
            Some(&ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: 4096
            }),
        );
        plot.connection_queues
            .push(serde_json::from_value(queue).unwrap());
        assert!(plot.prepare().is_err());
    }

    #[test]
    fn cohort_selection_preserves_exact_gear_host_and_back_choices() {
        let mut plot: PlotSelection = serde_json::from_value(serde_json::json!({
            "checked_plot_id": "plot/checked",
            "placements": [{"gear": "clock/source", "host": "host/a", "capability": "back/tick"}],
            "lines": [],
            "queue_items": 1,
            "queue_bytes": 8
        }))
        .unwrap();
        let choices = plot.prepare().unwrap();
        let selected = choices
            .placements
            .by_gear
            .get(&GearId::from("clock/source"))
            .unwrap();
        assert_eq!(selected.host_id, HostId::from("host/a"));
        assert_eq!(selected.capability_id, CapabilityId::from("back/tick"));
        plot.placements.push(SelectedPlacement {
            gear: "clock/source".into(),
            host: "host/b".into(),
            capability: "back/foreign".into(),
        });
        assert!(plot.prepare().is_err());
    }
}
