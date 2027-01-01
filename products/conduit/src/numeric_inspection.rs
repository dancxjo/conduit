//! Read-only evidence for the installed closed DFT profile. All identities
//! borrow the validated snapshot. A planned lane supplies no CPU timing.
mod observatory;
mod retired;
pub use observatory::SpectrumFace;

use conduit_core::{
    ExecutionRegion, Observation, ObservationKind, Plan, PlannedConnection, PlannedGear,
    TerminalDisposition,
};
use conduit_observatory::{validate_snapshot, ObservatorySnapshot, PlayReport};
use conduit_std_host::InstalledNumericValues;

/// A completed, retained, typed fanout in actual presentation order.
/// The source, checked and expanded IDs live on the Plan. Host and Boot
/// are those of the historical Play. No live offer or execution authority.
pub struct PresentedSpectrum<'a> {
    pub plan: &'a Plan,
    pub play: &'a PlayReport,
    pub producer: &'a PlannedGear,
    pub producer_region: &'a ExecutionRegion,
    pub face_input: &'a PlannedConnection,
    pub result_input: &'a PlannedConnection,
    pub face: &'a Observation,
    pub result: &'a Observation,
    pub terminal: &'a Observation,
    pub label: &'a str,
    pub bins: [f32; 322],
}

/// Project complete presentations only. Cancellation may have an acknowledged
/// prefix without a retained result. Missing evidence for a completed fanout
/// is a refusal. Timing is optional and validated separately from Value custody.
pub fn completed(snapshot: &ObservatorySnapshot) -> Result<Vec<PresentedSpectrum<'_>>, String> {
    validate_snapshot(snapshot)?;
    let mut rows = Vec::new();
    for play in &snapshot.plays {
        if play.terminal_disposition != Some(TerminalDisposition::Completed) {
            continue;
        }
        let plan = snapshot
            .plans
            .iter()
            .find(|p| p.plan_id == play.plan_id)
            .ok_or("missing Play Plan")?;
        let [part] = plan.fragments.as_slice() else {
            continue;
        };
        if part.execution_regions.is_empty()
            || !part
                .placements
                .iter()
                .any(|p| p.kind_id.as_str() == "structured-info/result")
            || !part
                .placements
                .iter()
                .any(PlannedGear::is_local_presentation_sink)
        {
            continue;
        }
        if part.host_id != play.host_id
            || part.boot_id != play.boot_id
            || part.placements.len() > 12
            || part.connections.len() > 8
            || part.execution_regions.len() > 2
        {
            return Err("foreign or oversized local spectrum".into());
        }
        let mut signs = snapshot
            .observations
            .iter()
            .filter(|s| s.active_play_id.as_ref() == Some(&play.active_play_id));
        let terminal = signs
            .next_back()
            .filter(|s| {
                s.plan_id.as_ref() == Some(&plan.plan_id)
                    && s.host_id == play.host_id
                    && s.boot_id == play.boot_id
                    && matches!(
                        s.kind,
                        ObservationKind::PlanTerminal {
                            disposition: TerminalDisposition::Completed
                        }
                    )
            })
            .ok_or("missing completed spectrum terminal")?;
        let sinks = part
            .placements
            .iter()
            .filter(|p| p.is_local_presentation_sink());
        for (seq, sink) in sinks.enumerate() {
            let face = signs
                .next()
                .filter(|s| s.placement_id.as_ref() == Some(&sink.placement_id))
                .ok_or("missing ordered numeric presentation")?;
            if seq >= 2 || !matches!(crate::numeric_face::render(plan,face)?,Some((i,_)) if i==seq)
            {
                return Err("invalid presentation sequence".into());
            }
            let ObservationKind::ValuePresented { label, value } = &face.kind else {
                return Err("missing presentation".into());
            };
            let face_input = part
                .connections
                .iter()
                .find(|c| Some(&c.connection_id) == face.connection_id.as_ref())
                .ok_or("missing presentation Cord")?;
            let producer = part
                .placements
                .iter()
                .find(|p| p.placement_id == face_input.source_placement_id)
                .ok_or("missing producer")?;
            let offer = conduit_ai::fixed_numeric_dsp_catalog::pure_dft320_offer()?;
            if producer.kind_id != offer.kind_id
                || producer.kind_contract_revision != offer.kind_contract_revision
                || producer.implementation_id != offer.implementation.implementation_id
                || producer.capability_id != offer.capability_id
                || producer.artifact_id != offer.implementation.artifact_id
                || producer.execution_profile_id != offer.implementation.execution_profile_id
                || producer.outputs != offer.outputs
                || producer.semantic_contract != offer.semantic_contract
            {
                return Err("foreign spectrum producer".into());
            }
            let producer_region = part
                .execution_regions
                .iter()
                .find(|r| r.admitted_placements.contains(&producer.placement_id))
                .ok_or("missing spectral region")?;
            let result_input = part
                .connections
                .iter()
                .find(|c| {
                    c.source_placement_id == producer.placement_id
                        && c.source_port_id == face_input.source_port_id
                        && c.sink_placement_id != sink.placement_id
                })
                .ok_or("missing result Cord")?;
            let mut matches = signs.clone().filter(|s| {
                s.connection_id.as_ref() == Some(&result_input.connection_id)
                    && s.placement_id.as_ref() == Some(&result_input.sink_placement_id)
            });
            let result = matches.next().ok_or("missing matching result")?;
            if matches.next().is_some()
                || !matches!(&result.kind,ObservationKind::ValueAccepted{value:retained} if retained==value)
            {
                return Err("presentation disagrees with committed numeric result".into());
            }
            let bins = InstalledNumericValues::decode_result(plan, result)?
                .ok_or("missing typed numeric result")?;
            rows.push(PresentedSpectrum {
                plan,
                play,
                producer,
                producer_region,
                face_input,
                result_input,
                face,
                result,
                terminal,
                label,
                bins,
            });
        }
    }
    Ok(rows)
}
