//! Installed Linux closed numeric Value profile. Source selects meaning only.
//! The Host owns checking, offers, worker budgets and result custody. No user
//! supplied operation or callback runs under the synchronous mailbox lock.
use crate::{
    RegionRunBudget, RegionRunOutcome, RegionRunReport, RegionServiceConfig, RunControl, StdHost,
    StdHostConfig,
};
use conduit_ai::{
    fixed_numeric_catalog::fixed_numeric_type, fixed_numeric_codec::FixedF32VectorCodec,
};
use conduit_core::*;
use conduit_plot::{ExpandedCanonicalPlot, ProfileCatalog, StartupCatalog};
use std::collections::BTreeMap;
mod catalog;
mod owners;
mod presentation;
mod receipt;
mod timing;

const CORD_BYTES: u32 = 16384;
/// Physical selection preference, scoped to this installation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumericValuePolicy {
    MinimumBacking,
    BalanceIndependentTransforms,
    /// Probe real, explicitly requested Host reservations without changing
    /// automatic placement, Source, the Planner or the command line.
    #[cfg(test)]
    QualifyReservation(u8),
}

pub struct InstalledNumericValues {
    host: StdHost,
    capacity: RegionServiceConfig,
    startup: StartupCatalog,
    profile: ProfileCatalog,
}

/// A failed run with an acknowledged presentation prefix retains its
/// failure receipt. Check the outcome before publishing ordinary output.
pub struct NumericValueRun {
    pub report: RegionRunReport,
    /// Host observations projected from the retired workers and committed Values.
    pub observations: Vec<Observation>,
    pub sign_identities: Vec<SignIdentity>,
    /// Exact advertisement during selection, before worker retirement.
    pub advertisement: HostAdvertisement,
    /// Only committed private result Values from a fully drained and retired
    /// Play. Keys refer to the retained Plan, never caller-supplied positions.
    pub results: BTreeMap<PlacementId, [f32; 322]>,
}

/// A failure never returns a successful run. Once presentation has been
/// requested, retain the exact failed Play for inspection. Its acknowledged
/// prefix can be empty when the first receiver is lost.
pub enum NumericRunError {
    Refused(String),
    AfterPresentation(Box<NumericValueRun>),
}
impl From<String> for NumericRunError {
    fn from(reason: String) -> Self {
        Self::Refused(reason)
    }
}
impl std::fmt::Display for NumericRunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(reason) => f.write_str(reason),
            Self::AfterPresentation(run) => write!(
                f,
                "numeric Play did not retire cleanly: {:?}",
                run.report.outcome
            ),
        }
    }
}
impl std::fmt::Debug for NumericRunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, f)
    }
}
impl std::error::Error for NumericRunError {}

impl NumericValueRun {
    fn classify(self) -> Result<Self, NumericRunError> {
        match self.report.outcome {
            RegionRunOutcome::Drained | RegionRunOutcome::Cancelled(_) => Ok(self),
            _ => Err(NumericRunError::AfterPresentation(Box::new(self))),
        }
    }
}

impl InstalledNumericValues {
    /// Add checked meanings only. Offers and workers are owned by the instance.
    pub fn install_catalog(
        startup: &mut StartupCatalog,
        profile: &mut ProfileCatalog,
    ) -> Result<(), String> {
        catalog::install(startup, profile).map(drop)
    }

    fn local_config(boot_id: BootId) -> StdHostConfig {
        StdHostConfig {
            host_id: "std-host-1".into(),
            boot_id,
            offer_generation: OfferGeneration(1),
        }
    }

    pub fn local(capacity: RegionServiceConfig) -> Result<Self, String> {
        let boot = BootId::from(crate::boot_identity::fresh_boot_id());
        Self::new(Self::local_config(boot), capacity)
    }

    fn catalog_advertisement(
        config: StdHostConfig,
    ) -> Result<(HostAdvertisement, StartupCatalog, ProfileCatalog), String> {
        let mut startup = StartupCatalog::new();
        let mut profile = ProfileCatalog::new();
        let capabilities = catalog::install(&mut startup, &mut profile)?;
        let advertisement = HostAdvertisement {
            declared_name: None,
            protocol_version: PROTOCOL_VERSION,
            host_id: config.host_id,
            boot_id: config.boot_id,
            offer_generation: config.offer_generation,
            profile: "conduit.std/closed-numeric-values@1".into(),
            bases: vec![],
            resources: vec![resource_offer(
                "std/kernel-face",
                FACE_RESOURCE_CLASS,
                presentation::SLOTS as u32,
            )],
            planner_capabilities: vec![],
            capabilities,
        };
        Ok((advertisement, startup, profile))
    }

    /// Compare the one-shot command's historical advertisement to the same
    /// closed catalog used for execution, without issuing a Boot, initializing
    /// a Host or offering any resources. The worker service increments the
    /// generation at readiness and again at retirement.
    pub fn validate_local_retirement(
        retired: &HostAdvertisement,
        selected: OfferGeneration,
    ) -> Result<(), String> {
        let config = Self::local_config(retired.boot_id.clone());
        if selected.0 != config.offer_generation.0 + 1 {
            return Err("unexpected first worker generation".into());
        }
        let (mut expected, _, _) = Self::catalog_advertisement(config)?;
        expected.offer_generation = OfferGeneration(selected.0 + 1);
        if retired != &expected {
            return Err("retired numeric Host does not match the installed profile".into());
        }
        Ok(())
    }

    /// The capacity is a Host ceiling. Workers still have to initialize and
    /// reserve their exact lane, mailbox and backing before each Play.
    pub fn new(config: StdHostConfig, capacity: RegionServiceConfig) -> Result<Self, String> {
        if !(1..=4).contains(&capacity.lanes) {
            return Err("unsupported worker ceiling".into());
        }
        let (advertisement, startup, profile) = Self::catalog_advertisement(config)?;
        let host = StdHost::from_advertisement(advertisement)?;
        Ok(Self {
            host,
            capacity,
            startup,
            profile,
        })
    }
    pub fn run(
        &mut self,
        source: &str,
        entry: &str,
        policy: NumericValuePolicy,
        control: &RunControl,
    ) -> Result<NumericValueRun, NumericRunError> {
        let syntax =
            conduit_plot::parse_syntax_document_with_glyph_notations(source, &self.startup);
        if let Some(e) = syntax.diagnostics.first() {
            return Err(e.message.clone().into());
        }
        let checked = conduit_plot::check_syntax_document_with_literal_constructors(
            &syntax,
            &self.startup,
            &self.profile,
        )
        .map_err(|e| e.message)?;
        let plot = conduit_plot::expand_canonical_plot(&checked, entry, &self.profile)
            .map_err(|e| e.message)?;
        self.run_expanded(&plot, policy, control)
    }
    /// Execute the product checker's immutable expansion. The canonical planner
    /// verifies the expansion and exact placements again before any activation.
    pub fn run_expanded(
        &mut self,
        plot: &ExpandedCanonicalPlot,
        policy: NumericValuePolicy,
        control: &RunControl,
    ) -> Result<NumericValueRun, NumericRunError> {
        self.drive(plot, policy, control, false)?.classify()
    }

    /// Keep a standing Play active through quiescence until explicit Stop.
    pub fn run_attached(
        &mut self,
        plot: &ExpandedCanonicalPlot,
        policy: NumericValuePolicy,
        control: &RunControl,
    ) -> Result<NumericValueRun, NumericRunError> {
        self.drive(
            plot,
            policy,
            control,
            plot.completion == conduit_plot::PlotCompletionPolicy::Live,
        )?
        .classify()
    }

    /// Current inventory after retirement. The selected generation is historical.
    pub fn advertisement(&self) -> &HostAdvertisement {
        self.host.advertisement()
    }

    fn drive(
        &mut self,
        plot: &ExpandedCanonicalPlot,
        policy: NumericValuePolicy,
        control: &RunControl,
        hold_live: bool,
    ) -> Result<NumericValueRun, String> {
        let (count, faces) = validate(plot)?;
        let mut owner = (faces != 0).then(presentation::Owner::default);
        self.host
            .next_kernel_sign_sequence
            .checked_add((count + faces) as u64 + 1)
            .ok_or("numeric Sign sequence exhausted")?;
        // Conservative cost policy for equal-work independent transforms.
        // At most two compute lanes. With a separate receiver available
        // keep the serialized Face clients off both compute lanes. This
        // trades additional transfers for isolation, not a latency promise.
        let mut service = self.capacity;
        let available = std::thread::available_parallelism()
            .map_or(1, |v| v.get().min(usize::from(self.capacity.lanes)));
        service.lanes = match (policy, count.is_multiple_of(2), available, faces) {
            #[cfg(test)]
            (NumericValuePolicy::QualifyReservation(n), _, _, _) => {
                if !matches!(n, 1 | 2 | 4) || usize::from(n) > available {
                    return Err("requested worker reservation unavailable".into());
                }
                n
            }
            (NumericValuePolicy::BalanceIndependentTransforms, true, 3.., 1..) => 3,
            (NumericValuePolicy::BalanceIndependentTransforms, true, 2.., _) => 2,
            _ => 1,
        };
        let mut slots = owners::Slots::new();
        let mut advertisement = None;
        let budget = RegionRunBudget {
            service,
            scratch_bytes_per_lane: 4096,
            cord_bytes: CORD_BYTES,
            maximum_rounds: 128,
        };
        let report = self.host.run_local_value_regions(
            (plot.gears.len(), plot.connections.len()),
            budget,
            control,
            (
                hold_live,
                owner
                    .as_mut()
                    .map(|o| o as &mut dyn crate::kernel_preparation::RegionPresentation),
            ),
            |hosts| {
                advertisement = Some(hosts[0].clone());
                let choices = conduit_planner::default_expanded_placements(plot, hosts)
                    .map_err(|e| e.to_string())?;
                conduit_planner::plan_expanded_canonical_with_options(
                    plot,
                    hosts,
                    &choices,
                    &["conduit.base/local@1".into()],
                    conduit_planner::PlanningOptions {
                        connection_bases: &BTreeMap::new(),
                        line_candidates: &BTreeMap::new(),
                        connection_item_capacity: 1,
                        connection_byte_capacity: CORD_BYTES,
                        authority_grants: &[],
                        protected_resource_grants: &[],
                        line_offers: &[],
                    },
                )
                .map_err(|e| e.to_string())
            },
            |plan| owners::install(plan, &mut slots),
        )?;
        let mut results = BTreeMap::new();
        if report.outcome == RegionRunOutcome::Drained {
            for (id, slot) in slots {
                results.insert(id, *slot.get().ok_or("missing committed result")?);
            }
        }
        let advertisement = advertisement.ok_or("missing selected advertisement")?;
        let (observations, sign_identities) = receipt::project(
            &report,
            &results,
            &mut self.host.next_kernel_sign_sequence,
            owner.map(|o| (o, &advertisement)),
        )?;
        Ok(NumericValueRun {
            observations,
            sign_identities,
            report,
            results,
            advertisement,
        })
    }
}

// This revision only owns closed independent fixed-size unary chains. Check
// topology before using transform count as an estimate of parallel opportunity.
fn validate(plot: &ExpandedCanonicalPlot) -> Result<(usize, usize), String> {
    if plot.gears.len() > 12
        || !plot.realization_backs.is_empty()
        || !plot.activations.is_empty()
        || !plot.shared_pools.is_empty()
    {
        return Err("unsupported closed numeric graph".into());
    }
    let mut count = 0;
    let mut faces = 0;
    let mut presented = std::collections::BTreeSet::new();
    for gear in &plot.gears {
        let expected = match gear.kind_id.as_str() {
            conduit_semantic_catalog::STRUCTURED_LITERAL_KIND => (0, 1),
            "numeric/real-dft320" => {
                count += 1;
                (1, 1)
            }
            catalog::RESULT_KIND => (1, 0),
            conduit_semantic_catalog::STRUCTURED_FACE_KIND => {
                let cord = plot
                    .connections
                    .iter()
                    .find(|c| c.sink_gear_id == gear.gear_id)
                    .ok_or("unbound presentation")?;
                if !presented.insert(&cord.source_gear_id)
                    || !plot.gears.iter().any(|g| {
                        g.gear_id == cord.source_gear_id
                            && g.kind_id.as_str() == "numeric/real-dft320"
                    })
                {
                    return Err("only one presentation per transform is admitted".into());
                }
                faces += 1;
                (1, 0)
            }
            _ => return Err("unowned numeric operation".into()),
        };
        let degree = (
            plot.connections
                .iter()
                .filter(|c| c.sink_gear_id == gear.gear_id)
                .count(),
            plot.connections
                .iter()
                .filter(|c| c.source_gear_id == gear.gear_id)
                .count(),
        );
        let expected = if gear.kind_id.as_str() == "numeric/real-dft320" {
            let mut sinks = plot
                .connections
                .iter()
                .filter(|c| c.source_gear_id == gear.gear_id);
            if sinks
                .clone()
                .filter(|c| {
                    plot.gears.iter().any(|g| {
                        g.gear_id == c.sink_gear_id && g.kind_id.as_str() == catalog::RESULT_KIND
                    })
                })
                .count()
                != 1
            {
                return Err("requires one committed Value per transform".into());
            }
            let with_face = sinks.any(|c| {
                plot.gears.iter().any(|g| {
                    g.gear_id == c.sink_gear_id
                        && g.kind_id.as_str() == conduit_semantic_catalog::STRUCTURED_FACE_KIND
                })
            });
            (1, 1 + usize::from(with_face))
        } else {
            expected
        };
        if expected != degree {
            return Err("requires independent closed Value paths".into());
        }
    }
    if !(1..=4).contains(&count)
        || plot.gears.len() != 3 * count + faces
        || plot.connections.len() > 8
    {
        return Err("requires one to four closed transforms".into());
    }
    Ok((count, faces))
}

#[cfg(test)]
mod mixed;
