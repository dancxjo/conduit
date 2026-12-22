//! Prepare the authored conversation without opening capture, playback, or network Lines.
use crate::cli::GlobalOpts;
use clap::Args;
use conduit_core::{
    AuthorityGrant, BaseImplementationId, CapabilityId, GearId, HostAdvertisement, HostId, LineId,
    LineOffer, ProtectedResourceGrant, RealizationAdvertisement, ResourceObservation,
};
use conduit_planner::{PlacementChoice, PlacementChoices, PlanningOptions};
use conduit_std_host::pete_conversation::PeteConversation;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const SELECTION_SCHEMA: &str = "conduit.pete/conversation-selection@1";
const MAXIMUM_SELECTION_BYTES: usize = 32 * 1024 * 1024;

#[derive(Args, Debug)]
pub(super) struct ConversationPlanArgs {
    /// JSON containing the exact Host offers, placements, Lines, and grants.
    #[arg(long)]
    selection: PathBuf,
    /// Require the newly sealed Plan to match this previously saved Plan exactly.
    #[arg(long)]
    expected_plan: Option<PathBuf>,
    /// New destination for the sealed Plan JSON.
    #[arg(long)]
    output: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    schema: String,
    hosts: Vec<HostAdvertisement>,
    placements: Vec<SelectedPlacement>,
    bases: Vec<BaseImplementationId>,
    authority_grants: Vec<AuthorityGrant>,
    #[serde(default)]
    protected_resource_grants: Vec<ProtectedResourceGrant>,
    #[serde(default)]
    line_offers: Vec<LineOffer>,
    #[serde(default)]
    routes: Vec<SelectedRoute>,
    #[serde(default)]
    realizations: Vec<RealizationAdvertisement>,
    #[serde(default)]
    resource_observations: Vec<ResourceObservation>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectedPlacement {
    gear_id: GearId,
    host_id: HostId,
    capability_id: CapabilityId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectedRoute {
    source: GearId,
    sink: GearId,
    line_id: LineId,
}

pub(super) fn run(
    args: ConversationPlanArgs,
    opts: &GlobalOpts,
) -> Result<(), Box<dyn std::error::Error>> {
    let selection: Selection = read_bounded_json(&args.selection, MAXIMUM_SELECTION_BYTES)?;
    if selection.schema != SELECTION_SCHEMA {
        return Err("unsupported Pete conversation selection schema".into());
    }
    let mut by_gear = BTreeMap::new();
    for placement in selection.placements {
        if by_gear
            .insert(
                placement.gear_id,
                PlacementChoice {
                    host_id: placement.host_id,
                    capability_id: placement.capability_id,
                },
            )
            .is_some()
        {
            return Err("Pete conversation selection repeats a Gear placement".into());
        }
    }
    let mut line_candidates = BTreeMap::new();
    for route in selection.routes {
        if line_candidates
            .insert((route.source, route.sink), vec![route.line_id])
            .is_some()
        {
            return Err("Pete conversation selection repeats a route".into());
        }
    }
    let conversation = PeteConversation::check()?;
    let plan = conversation.plan(
        &selection.hosts,
        &PlacementChoices { by_gear },
        &selection.bases,
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &line_candidates,
            connection_item_capacity: 1,
            connection_byte_capacity: 2_048,
            authority_grants: &selection.authority_grants,
            protected_resource_grants: &selection.protected_resource_grants,
            line_offers: &selection.line_offers,
        },
    )?;
    let plan = conduit_planner::seal_exact_plan_with_selected_realizations(
        plan,
        &selection.hosts,
        &selection.realizations,
        &selection.resource_observations,
    )?;
    if !conduit_core::verify_plan(&plan) {
        return Err("Pete conversation Plan identity verification failed".into());
    }
    if let Some(path) = &args.expected_plan {
        let saved: conduit_core::Plan = read_bounded_json(path, MAXIMUM_SELECTION_BYTES)?;
        conversation.verify_saved_plan(&saved, &plan)?;
    }
    if !opts.dry_run {
        let bytes = serde_json::to_vec_pretty(&plan)?;
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&args.output)?
            .write_all(&bytes)?;
    }
    if opts.json {
        println!(
            "{}",
            serde_json::json!({
                "plan_id": plan.plan_id,
                "fragments": plan.fragments.len(),
                "dry_run": opts.dry_run,
                "effects_performed": false,
            })
        );
    } else if !opts.quiet {
        println!("Checked Pete conversation Plan {}", plan.plan_id.as_str());
    }
    Ok(())
}

pub(super) fn read_bounded_json<T: serde::de::DeserializeOwned>(
    path: &Path,
    limit: usize,
) -> Result<T, Box<dyn std::error::Error>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(format!("{} exceeds the {limit}-byte input limit", path.display()).into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}
