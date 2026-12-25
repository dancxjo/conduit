//! Opt-in local execution evidence. A kernel event sequence is local to its
//! Play. It is never promoted to an Observatory observation sequence.
use crate::{inspection::MAX_ARTIFACT_BYTES, plot_source::CanonicalSource};
use conduit_core::{
    ConnectionId, ConnectionTrack, KindId, PlacementId, Plan, PlanCompletionPolicy, PlanFragment,
    PortDirection, PortId,
};
use conduit_observatory::{validate_play_artifact, PlayArtifact};
use conduit_std_host::{RunControl, StdKernelExecutionReport, StdRouteTarget};
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, fmt::Write as _, path::Path};

mod numerical_alternatives;
mod qualified;

pub(crate) const SCHEMA: &str = "conduit.routed-values/installed-std@1";

pub(crate) fn check_request(
    source: &CanonicalSource,
    directory: Option<&Path>,
) -> Result<(), String> {
    if directory
        .ok_or("routed capture requires --artifacts")?
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        return Err("execution artifact destination already exists".into());
    }
    if source.source.len() > MAX_ARTIFACT_BYTES {
        return Err("routed Source exceeds artifact bound".into());
    }
    Ok(())
}
fn local(plan: &Plan) -> Result<&PlanFragment, String> {
    let [fragment] = plan.fragments.as_slice() else {
        return Err("routed capture requires one installed Std fragment".into());
    };
    if plan.completion_policy != PlanCompletionPolicy::SemanticCompletion
        || fragment
            .connections
            .iter()
            .any(|c| c.selected_line.is_some())
        || fragment
            .fore_ports
            .iter()
            .any(|p| p.selected_line.is_some())
    {
        return Err("routed capture requires local semantic completion".into());
    }
    Ok(fragment)
}
pub(crate) fn control(plan: &Plan, budget: Option<usize>) -> Result<RunControl, String> {
    let control = RunControl::default();
    let Some(maximum) = budget else {
        return Ok(control);
    };
    local(plan)?;
    Ok(control.with_routed_value_budget(plan.plan_id.clone(), maximum))
}

pub(crate) struct Selected<'a> {
    report: &'a StdKernelExecutionReport,
    source: &'a str,
}
pub(crate) fn selected<'a>(
    budget: Option<usize>,
    report: Option<&'a StdKernelExecutionReport>,
    source: &'a str,
) -> Result<Option<Selected<'a>>, String> {
    match (budget, report) {
        (None, None) => Ok(None),
        (Some(_), Some(report)) => Ok(Some(Selected { report, source })),
        _ => Err("routed capture differs from the selected execution".into()),
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Artifact<'a> {
    schema: String,
    inventory: Inventory<'a>,
    digest: [u8; 32],
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory<'a> {
    play: Cow<'a, PlayArtifact>,
    source: Cow<'a, str>,
    retained_kernel_events: u16,
    gap: Option<Gap>,
    routes: Vec<Route<'a>>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Gap {
    first: u32,
    last: u32,
    entries: u32,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Route<'a> {
    kernel_sequence: u32,
    producer: PlacementId,
    port: PortId,
    target: Target,
    track: ConnectionTrack,
    kind: KindId,
    bytes: Cow<'a, [u8]>,
}
#[derive(Serialize, Deserialize, Debug)]
enum Target {
    Cord(ConnectionId),
    OutputFore(PortId),
}

fn bounded(value: &impl Serialize) -> Result<Vec<u8>, String> {
    let mut bytes = vec![0; MAX_ARTIFACT_BYTES];
    let mut dest = &mut bytes[..];
    serde_json::to_writer(&mut dest, value)
        .map_err(|e| format!("routed artifact encoding or extent refusal: {e}"))?;
    let used = MAX_ARTIFACT_BYTES - dest.len();
    bytes.truncate(used);
    Ok(bytes)
}
fn digest(inventory: &Inventory<'_>) -> Result<[u8; 32], String> {
    Ok(conduit_core::semantic_digest(SCHEMA, &bounded(inventory)?))
}
impl Selected<'_> {
    pub(crate) fn write(self, dir: &Path, plays: &[PlayArtifact]) -> Result<(), String> {
        let [play] = plays else {
            return Err("expected one retained routed Play".into());
        };
        if play.identity != self.report.active_play {
            return Err("routed Play differs from retained Play".into());
        }
        let fragment = local(&play.plan)?;
        let capture = self
            .report
            .routed_values
            .as_ref()
            .ok_or("missing routed capture")?;
        let gap = capture.retention_gap().map(|g| Gap {
            first: g.first_sequence,
            last: g.last_sequence,
            entries: g.entries,
        });
        let correlated = self.report.correlated_routes(fragment)?;
        let mut routes = Vec::with_capacity(correlated.len());
        for route in correlated {
            let (producer, port, target, track, kind) = match route.target {
                StdRouteTarget::Cord(c) => (
                    &c.source_placement_id,
                    &c.source_port_id,
                    Target::Cord(c.connection_id.clone()),
                    c.track,
                    &c.value_kind,
                ),
                StdRouteTarget::Output(p) => (
                    &p.placement_id,
                    &p.gear_port_id,
                    Target::OutputFore(p.front_port_id.clone()),
                    p.track,
                    &p.value_kind,
                ),
            };
            routes.push(Route {
                kernel_sequence: route.value.event.sequence,
                producer: producer.clone(),
                port: port.clone(),
                target,
                track,
                kind: kind.clone(),
                bytes: Cow::Borrowed(route.value.bytes),
            });
        }
        let inventory = Inventory {
            play: Cow::Borrowed(play),
            source: Cow::Borrowed(self.source),
            retained_kernel_events: self.report.kernel_events,
            gap,
            routes,
        };
        let artifact = Artifact {
            schema: SCHEMA.into(),
            digest: digest(&inventory)?,
            inventory,
        };
        let bytes = bounded(&artifact)?;
        inspect_inventory(&bytes, false)?;
        std::fs::write(dir.join("routes.json"), bytes).map_err(|e| e.to_string())
    }
}

impl Route<'_> {
    fn verify(&self, fragment: &PlanFragment) -> Result<(), String> {
        let capacity = match &self.target {
            Target::Cord(id) => fragment
                .connections
                .iter()
                .find(|c| {
                    c.connection_id == *id
                        && c.source_placement_id == self.producer
                        && c.source_port_id == self.port
                        && c.track == self.track
                        && c.value_kind == self.kind
                })
                .map(|c| c.byte_capacity),
            Target::OutputFore(id) => fragment
                .fore_ports
                .iter()
                .find(|p| {
                    p.direction == PortDirection::Output
                        && p.front_port_id == *id
                        && p.placement_id == self.producer
                        && p.gear_port_id == self.port
                        && p.track == self.track
                        && p.value_kind == self.kind
                })
                .map(|p| p.byte_capacity),
        }
        .ok_or("route differs from the sealed producer, Cord or Fore track")?;
        if self.bytes.len() > capacity as usize
            || (matches!(
                self.track,
                ConnectionTrack::NormalClose | ConnectionTrack::Quiescence
            ) && !self.bytes.is_empty())
        {
            return Err("route exceeds its sealed track extent".into());
        }
        Ok(())
    }
}

pub(crate) fn inspect(bytes: &[u8]) -> Result<String, String> {
    inspect_inventory(bytes, true)
}

fn inspect_inventory(bytes: &[u8], replay: bool) -> Result<String, String> {
    let artifact: Artifact<'_> =
        serde_json::from_slice(bytes).map_err(|e| format!("decode routed inventory: {e}"))?;
    let inv = artifact.inventory;
    if artifact.schema != SCHEMA || digest(&inv)? != artifact.digest {
        return Err("routed inventory digest or schema differs".into());
    }
    validate_play_artifact(&inv.play)?;
    let plan = &inv.play.plan;
    let fragment = local(plan)?;
    if conduit_plot::canonical_source_document_id(&inv.source) != plan.source_document_id {
        return Err("routed Source differs from sealed Plan".into());
    }
    if inv.routes.len() > usize::from(inv.retained_kernel_events)
        || inv
            .routes
            .windows(2)
            .any(|p| p[0].kernel_sequence >= p[1].kernel_sequence)
    {
        return Err("invalid routed kernel Sign count or order".into());
    }
    let mut text = format!(
        "Retained routed values {}\nsource {}\nplan {}\nplay {}\n",
        inv.routes.len(),
        plan.source_document_id.as_str(),
        plan.plan_id.as_str(),
        inv.play.identity.active_play_id.as_str()
    );
    if let Some(g) = &inv.gap {
        if g.entries == 0
            || g.first > g.last
            || g.entries - 1 > g.last - g.first
            || inv.routes.iter().any(|r| r.kernel_sequence <= g.last)
        {
            return Err("invalid transient Sign retention gap".into());
        }
        writeln!(
            text,
            "transient Sign gap {} through {} ({} entries)",
            g.first, g.last, g.entries
        )
        .unwrap();
    }
    for route in &inv.routes {
        route.verify(fragment)?;
        writeln!(
            text,
            "kernel Sign {} producer {:?} port {:?} {:?} {} kind {:?} bytes {}",
            route.kernel_sequence,
            route.producer.as_str(),
            route.port.as_str(),
            route.target,
            route.track.as_str(),
            route.kind.as_str(),
            route.bytes.len()
        )
        .unwrap();
    }
    if replay {
        // Both independent replay classes consume one actual checked Source
        // expansion; no extra compiler/declaration replay for the second class.
        let authoring = crate::plot_source::parse(&inv.source)?.expand_entry_for_authoring()?;
        qualified::render(&inv, fragment, &authoring, &mut text)?;
        numerical_alternatives::render(&inv, fragment, &authoring, &mut text)?;
    }
    Ok(text)
}
