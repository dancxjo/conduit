//! Offline verification of accepted numerical Fore pairs. This is consistency
//! evidence for the retained prefix, never proof of execution or completion.
use conduit_body::{BodyPlan, BodyPlayIdentity};
use conduit_core::*;
use conduit_std_host::numerical_fore::{NumericalProjectionReplay, NumericalReplayWork};
use conduit_std_host::{body_execution::BodyRunReport, numerical_fore::NumericalVerifier};
use serde::{Deserialize, Serialize};
use std::fmt::Write;

pub(crate) const SCHEMA: &str = "conduit.numerical-fore/accepted-inputs@1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    invocation: u16,
    child: ActivePlayId,
    input: Vec<u8>,
    output: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    schema: String,
    body: BodyPlan,
    play: BodyPlayIdentity,
    accepted: u16,
    pairs: Vec<Pair>,
    digest: [u8; 32],
}

// Bind the ordered prefix to this Play, including when it is empty. Hash
// each field separately so the commitment never duplicates the payload arena.
fn digest(play: &BodyPlayIdentity, pairs: &[Pair]) -> [u8; 32] {
    let mut fields = Vec::with_capacity(32 + pairs.len() * 96);
    fields.extend(semantic_digest(
        SCHEMA,
        play.active_play_id.as_str().as_bytes(),
    ));
    for pair in pairs {
        fields.extend(semantic_digest(SCHEMA, pair.child.as_str().as_bytes()));
        fields.extend(semantic_digest(SCHEMA, &pair.input));
        fields.extend(semantic_digest(SCHEMA, &pair.output));
    }
    semantic_digest(SCHEMA, &fields)
}

pub(super) struct Artifacts<'a> {
    pub inputs: Vec<u8>,
    pub frames: Vec<&'a [u8]>,
}

pub(super) fn encode<'a>(
    body: &BodyPlan,
    report: &BodyRunReport,
    pairs: Vec<(Vec<u8>, Vec<u8>)>,
    live: &'a conduit_std_host::numerical_fore::ProjectionFrames,
) -> Result<Artifacts<'a>, String> {
    let children = report
        .each_child_signs
        .as_ref()
        .map_err(|e| format!("{e:?}"))?;
    let each = activation(body)?;
    let accepted = u16::try_from(pairs.len()).map_err(|_| "input count overflow")?;
    let mut records = Vec::with_capacity(pairs.len());
    for (index, (input, output)) in pairs.into_iter().enumerate() {
        let child = children
            .get(index)
            .ok_or("accepted input missing child evidence")?;
        if child.parent_active_play_id != report.play.active_play_id
            || child.activation_id != each.activation_id
            || child.selected_plan_id != each.selected_plan_id
            || child.child_host_id != each.selected_plan.fragments[0].host_id
            || usize::from(child.invocation) != index
        {
            return Err("accepted input differs from child Sign context".into());
        }
        records.push(Pair {
            invocation: child.invocation,
            child: child.child_active_play_id.clone(),
            input,
            output,
        });
    }
    let inventory = Inventory {
        schema: SCHEMA.into(),
        body: body.clone(),
        play: report.play.clone(),
        accepted,
        digest: digest(&report.play, &records),
        pairs: records,
    };
    let bytes = serde_json::to_vec(&inventory).map_err(|e| e.to_string())?;
    if bytes.len() > crate::inspection::MAX_ARTIFACT_BYTES {
        return Err("accepted input inventory exceeds inspection bound".into());
    }
    let (checked, _, mut work) = validate(&bytes, accepted, None, None)?;
    let mut replay = NumericalProjectionReplay::prepare(&checked.body.plots[0].plan)?;
    let mut staging = vec![0; NumericalProjectionReplay::MAX_BYTES];
    let mut frames = Vec::with_capacity(checked.pairs.len());
    for pair in &checked.pairs {
        let frame = replay
            .reconstruct(&pair.input, &pair.output, &mut staging, &mut work)
            .map_err(|e| e.name())?;
        let committed = live
            .committed(pair.invocation)
            .ok_or("missing committed projection")?;
        if committed != frame {
            return Err("committed projection differs from replay".into());
        }
        frames.push(committed);
    }
    Ok(Artifacts {
        inputs: bytes,
        frames,
    })
}

fn activation(body: &BodyPlan) -> Result<&PlannedActivation, String> {
    let [plot] = body.plots.as_slice() else {
        return Err("expected one numerical Plot".into());
    };
    let [PlannedActivationEntry::Unary(each)] = plot.plan.activations.as_slice() else {
        return Err("expected one numerical Each".into());
    };
    Ok(each)
}

pub(crate) fn inspect(bytes: &[u8]) -> Result<String, String> {
    validate(bytes, 0, None, None).map(|(_, text, _)| text)
}

pub(crate) fn replay(
    bytes: &[u8],
    index: u16,
    frame: &[u8],
    maximum: Option<u64>,
    consumer_limit: Option<Quantity>,
) -> Result<String, String> {
    let (inventory, _, mut work) = validate(
        bytes,
        1,
        maximum,
        consumer_limit.map(|limit| (index, limit)),
    )?;
    let pair = inventory
        .pairs
        .get(usize::from(index))
        .ok_or("numerical invocation absent")?;
    let mut replay = NumericalProjectionReplay::prepare(&inventory.body.plots[0].plan)?;
    let mut staging = vec![0; NumericalProjectionReplay::MAX_BYTES];
    let expected = replay
        .reconstruct(&pair.input, &pair.output, &mut staging, &mut work)
        .map_err(|e| e.name())?;
    if expected != frame {
        return Err("projection differs from the complete reconstructed report".into());
    }
    Ok(format!(
        "Verified Near reconstruction for invocation {index} child {}\nreserved limb work {}",
        pair.child.as_str(),
        NumericalReplayWork::required(inventory.accepted, 1)
    ))
}

fn validate(
    bytes: &[u8],
    reports: u16,
    maximum: Option<u64>,
    selected_limit: Option<(u16, Quantity)>,
) -> Result<(Inventory, String, NumericalReplayWork), String> {
    let inventory: Inventory = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let body = &inventory.body;
    body.verify_seal()
        .map_err(|e| format!("invalid numerical Body Plan {e:?}"))?;
    let each = activation(body)?;
    if inventory.schema != SCHEMA
        || !inventory.play.validate_for(body)
        || inventory.accepted > each.limits.maximum_items
        || usize::from(inventory.accepted) != inventory.pairs.len()
    {
        return Err("invalid numerical Play or accepted input count".into());
    }
    let required = NumericalReplayWork::required(inventory.accepted, reports);
    if maximum.is_some_and(|limit| limit < required) {
        return Err(format!(
            "numerical replay requires {required} limb work units"
        ));
    }
    let mut work = NumericalReplayWork::new(required);
    let plan = &body.plots[0].plan;
    let verifier = NumericalVerifier::prepare(plan)?;
    let fragment = &each.selected_plan.fragments[0];
    let mut result = format!(
        "Numerical Fore accepted pairs {}\nsource {}\nplan {}\nbody play {}\n",
        inventory.accepted,
        plan.source_document_id.as_str(),
        plan.plan_id.as_str(),
        inventory.play.active_play_id.as_str()
    );
    for (index, pair) in inventory.pairs.iter().enumerate() {
        if usize::from(pair.invocation) != index
            || pair.child
                != conduit_std_host::flow_activation::child_play_id(
                    &inventory.play.active_play_id,
                    &each.activation_id,
                    &each.selected_plan_id,
                    fragment,
                    pair.invocation,
                )
        {
            return Err("numerical invocation differs from parent-bound child Play".into());
        }
        for (direction, len) in [
            (PortDirection::Input, pair.input.len()),
            (PortDirection::Output, pair.output.len()),
        ] {
            if !fragment
                .fore_ports
                .iter()
                .any(|p| p.direction == direction && len <= p.byte_capacity as usize)
            {
                return Err("numerical value exceeds sealed Fore extent".into());
            }
        }
        let limit = selected_limit
            .filter(|(n, _)| *n == pair.invocation)
            .map(|(_, limit)| limit);
        let verified = verifier
            .verify_pair(&pair.input, &pair.output, limit, &mut work)
            .map_err(|why| why.to_string())?;
        writeln!(
            result,
            "invocation {index} child {} input {} bytes output {} bytes {:?}",
            pair.child.as_str(),
            pair.input.len(),
            pair.output.len(),
            verified.representation()
        )
        .unwrap();
    }
    if inventory.digest != digest(&inventory.play, &inventory.pairs) {
        return Err("numerical input inventory digest mismatch".into());
    }
    Ok((inventory, result, work))
}
