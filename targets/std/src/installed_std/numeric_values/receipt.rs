//! Post-retirement Host projection. In this closed unary profile each sink
//! has one Cord, one consume and exactly one write-once committed result.
//! No worker event or lane number by itself is a product completion.
use super::*;
use conduit_kernel::KernelEventKind as Event;
use conduit_plan_lowering::execution_regions::{ExecutionRegionLimits, PreparedExecutionRegions};
use conduit_plan_lowering::lowering::KernelExecutionIdentityMap;
use std::collections::BTreeSet;

fn completed(
    report: &RegionRunReport,
    part: &PlanFragment,
    prepared: &PreparedExecutionRegions<'_>,
) -> Result<(), String> {
    let retired = &report.retirement;
    if !retired.last_round.as_ref().is_some_and(|r| r.is_drained()) {
        return Err("missing drained region cohort".into());
    }
    let identity = &prepared.lowered().identity;
    let mut crossing = BTreeSet::new();
    let mut completed = BTreeSet::new();
    let mut consumed = BTreeSet::new();
    for (worker, region) in retired.workers.iter().zip(&part.execution_regions) {
        for event in &worker.local_signs {
            match event.kind {
                Event::RemoteValueDelivered | Event::RemoteInputAdmitted => {
                    use conduit_kernel::RemoteCordDirection::{Egress, Ingress};
                    let mut matches = worker
                        .remote_signs
                        .iter()
                        .filter(|(sequence, _)| *sequence == event.sequence);
                    let (_, remote) = matches.next().ok_or("unbound numeric transfer")?;
                    let cord = worker
                        .original_cords
                        .get(usize::from(remote.cord.0))
                        .ok_or("unknown local transfer Cord")?;
                    let cut = prepared
                        .transfers()
                        .iter()
                        .find(|cut| cut.cord() == *cord)
                        .ok_or("unplanned numeric transfer")?;
                    let send = event.kind == Event::RemoteValueDelivered;
                    let (lane, direction, placement) = if send {
                        (
                            cut.source_region(),
                            Egress,
                            &cut.connection().source_placement_id,
                        )
                    } else {
                        (
                            cut.sink_region(),
                            Ingress,
                            &cut.connection().sink_placement_id,
                        )
                    };
                    // A closed Value Cord carries exactly one item. Require
                    // both halves, even when the sink already committed.
                    if matches.next().is_some()
                        || remote.sequence != 0
                        || remote.endpoint.0 != cord.0
                        || remote.direction != direction
                        || lane != worker.lane
                        || event.port != Some(conduit_kernel::PortId(0))
                        || worker
                            .original_nodes
                            .get(usize::from(event.node.0))
                            .copied()
                            != identity.node_for_placement(placement)
                        || !crossing.insert((cord.0, send))
                    {
                        return Err("foreign or repeated numeric transfer".into());
                    }
                    continue;
                }
                Event::BackCompleted | Event::ValueConsumed => {}
                Event::BackFailed
                | Event::SemanticAbnormal
                | Event::StepFuelExceeded
                | Event::InputAbnormal => return Err("abnormal numeric execution".into()),
                _ => continue,
            }
            let id = worker
                .original_nodes
                .get(usize::from(event.node.0))
                .and_then(|n| identity.placement_for_node(*n))
                .ok_or("unmapped numeric commit")?;
            if !region.admitted_placements.contains(id)
                || match event.kind {
                    Event::BackCompleted => !completed.insert(id),
                    _ => event.port != Some(conduit_kernel::PortId(0)) || !consumed.insert(id),
                }
            {
                return Err("foreign or repeated numeric commit".into());
            }
        }
    }
    if crossing.len() != prepared.transfers().len() * 2
        || completed.len() != part.placements.len()
        || consumed.len() != part.connections.len()
        || !part
            .connections
            .iter()
            .all(|c| consumed.contains(&c.sink_placement_id))
    {
        return Err("incomplete numeric commits".into());
    }
    Ok(())
}

pub(super) fn project(
    report: &RegionRunReport,
    results: &BTreeMap<PlacementId, [f32; 322]>,
    sequence: &mut u64,
    presentation: Option<(presentation::Owner, &HostAdvertisement)>,
) -> Result<(Vec<Observation>, Vec<SignIdentity>), String> {
    let retired = &report.retirement;
    let plan = retired.plan.as_ref().ok_or("missing numeric Plan")?;
    let [part] = plan.fragments.as_slice() else {
        return Err("expected one numeric fragment".into());
    };
    let play = retired.active_play.as_ref().ok_or("missing numeric Play")?;
    // A late failure can leave a genuine acknowledged prefix. Only that
    // prefix and a failed terminal may escape, never a result or success.
    let partial = matches!(
        report.outcome,
        RegionRunOutcome::WorkerFailure(_)
            | RegionRunOutcome::RetirementFailure
            | RegionRunOutcome::RoundLimit
    ) && results.is_empty()
        && presentation
            .as_ref()
            .is_some_and(|(owner, _)| owner.received_request());
    if !play.has_canonical_id()
        || play.plan_id != plan.plan_id
        || play.host_id != part.host_id
        || play.boot_id != part.boot_id
        || retired.workers.is_empty()
        || retired.workers.len() != part.execution_regions.len()
        || retired
            .workers
            .iter()
            .zip(&part.execution_regions)
            .enumerate()
            .any(|(lane, (worker, region))| {
                worker.lane != lane
                    || worker.plan_id.as_ref() != Some(&part.plan_id)
                    || worker.region_id.as_ref() != Some(&region.region_id)
                    || worker.memory.is_none()
            })
        || (!partial
            && (retired.host_error.is_some()
                || retired.controller_error.is_some()
                || retired
                    .workers
                    .iter()
                    .any(|w| w.failure.is_some() || w.cancellation != Some(Ok(())))))
    {
        return Err("numeric Play did not retire cleanly".into());
    }
    let prepared = PreparedExecutionRegions::prepare(
        plan,
        &part.fragment_id,
        ExecutionRegionLimits {
            maximum_regions: 4,
            maximum_lanes: 4,
            maximum_nodes: 12,
            maximum_cords: 8,
        },
    )
    .map_err(|e| format!("numeric receipt lowering: {e:?}"))?;
    if retired
        .workers
        .iter()
        .zip(prepared.regions())
        .any(|(w, r)| w.original_nodes != r.nodes() || w.original_cords != r.cords())
    {
        return Err("foreign worker node or Cord map".into());
    }
    let terminal = match &report.outcome {
        RegionRunOutcome::Drained => {
            completed(report, part, &prepared)?;
            if results.len()
                != part
                    .placements
                    .iter()
                    .filter(|p| p.implementation_id.as_str() == catalog::RESULT)
                    .count()
                || !(1..=4).contains(&results.len())
            {
                return Err("incomplete committed result set".into());
            }
            (plan.completion_policy == PlanCompletionPolicy::SemanticCompletion)
                .then_some(TerminalDisposition::Completed)
        }
        RegionRunOutcome::Cancelled(_) if results.is_empty() => {
            Some(TerminalDisposition::Cancelled {
                reason: CancellationReason::OperatorRequested,
            })
        }
        _ if partial => Some(TerminalDisposition::Failed {
            reason: FailureReason::RequiredBranchFailed,
        }),
        other => return Err(format!("numeric Play refused: {other:?}")),
    };
    let faces = part
        .placements
        .iter()
        .filter(|p| p.is_local_presentation_sink())
        .count();
    if (faces > 0) != presentation.is_some() {
        return Err("missing or foreign presentation custody".into());
    }
    let n = results.len() + usize::from(terminal.is_some()) + faces;
    let mut map =
        KernelExecutionIdentityMap::new(&prepared.lowered().identity, play, faces, faces, n)
            .map_err(|e| format!("{e:?}"))?;
    let mut observations = Vec::with_capacity(n);
    let mut signs = Vec::with_capacity(n);
    let mut next = *sequence;
    if let Some((mut owner, ad)) = presentation {
        if ad.host_id != part.host_id
            || ad.boot_id != part.boot_id
            || ad.offer_generation != part.offer_generation
            || (report.outcome == RegionRunOutcome::Drained && !owner.complete())
        {
            return Err("incomplete or foreign Face retirement".into());
        }
        let lowered = &prepared.lowered().identity;
        for r in owner.requests() {
            map.bind_request(lowered, r.node, r.request, r.call)
                .map_err(|e| format!("unbound presentation: {e:?}"))?;
        }
        let mut host = owner.host.take().ok_or("missing Face owner")?;
        if report.outcome != RegionRunOutcome::Drained {
            host.keep_acknowledged_prefix(owner.acknowledged())?;
        }
        let first = next;
        let (captured, _) = host.project(ad, part, play, lowered, &mut map, &mut next)?;
        for (seq, obs) in (first..next).zip(captured) {
            let sign = bind_sign(
                &play.host_id,
                &play.boot_id,
                Some(&play.active_play_id),
                seq,
            );
            if sign.sign_id != obs.sign_id {
                return Err("Face Sign identity mismatch".into());
            }
            signs.push(sign);
            observations.push(obs);
        }
    }
    let mut record = |placement_id, connection_id, kind| -> Result<(), String> {
        let sign = bind_sign(
            &play.host_id,
            &play.boot_id,
            Some(&play.active_play_id),
            next,
        );
        map.bind_sign(&sign, None, None, None)
            .map_err(|e| format!("{e:?}"))?;
        next = next
            .checked_add(1)
            .ok_or("numeric Sign sequence exhausted")?;
        observations.push(Observation {
            sign_id: sign.sign_id.clone(),
            active_play_id: Some(play.active_play_id.clone()),
            face_id: None,
            host_id: play.host_id.clone(),
            boot_id: play.boot_id.clone(),
            plan_id: Some(plan.plan_id.clone()),
            placement_id,
            connection_id,
            kind,
        });
        signs.push(sign);
        Ok(())
    };
    if !results.is_empty() {
        let ty = fixed_numeric_type(catalog::OUTPUT_TYPE)?;
        let mut codec = FixedF32VectorCodec::<322>::prepare(&ty).map_err(|e| format!("{e:?}"))?;
        for (id, bins) in results {
            let cord = result_cord(part, id)?;
            let value = ValuePayload {
                value_kind: cord.value_kind.clone(),
                encoded: codec.encode(bins).map_err(|e| format!("{e:?}"))?.to_vec(),
            };
            record(
                Some(id.clone()),
                Some(cord.connection_id.clone()),
                ObservationKind::ValueAccepted { value },
            )?;
        }
    }
    if let Some(disposition) = terminal {
        record(None, None, ObservationKind::PlanTerminal { disposition })?;
    }
    *sequence = next;
    Ok((observations, signs))
}

fn result_cord<'a>(
    part: &'a PlanFragment,
    id: &PlacementId,
) -> Result<&'a PlannedConnection, String> {
    let p = part
        .placements
        .iter()
        .find(|p| &p.placement_id == id)
        .ok_or("unknown result placement")?;
    if p.kind_id.as_str() != catalog::RESULT_KIND
        || p.kind_contract_revision.as_str() != catalog::RESULT_REVISION
        || [
            p.execution_profile_id.as_str(),
            p.artifact_id.as_str(),
            p.capability_id.as_str(),
            p.implementation_id.as_str(),
        ] != [catalog::RESULT; 4]
    {
        return Err("foreign numeric result profile".into());
    }
    let mut incoming = part
        .connections
        .iter()
        .filter(|c| &c.sink_placement_id == id);
    let cord = incoming.next().ok_or("missing numeric result Cord")?;
    if incoming.next().is_some()
        || cord.sink_port_id.as_str() != "value"
        || &cord.value_kind
            != fixed_numeric_type(catalog::OUTPUT_TYPE)?
                .profile()
                .map_err(|e| format!("{e:?}"))?
                .value_kind()
    {
        return Err("wrong numeric result Cord".into());
    }
    Ok(cord)
}

impl InstalledNumericValues {
    /// Decode only the exact closed result revision. Callers inspecting saved
    /// reports must first validate the enclosing Plan and Play identities.
    pub fn decode_result(plan: &Plan, sign: &Observation) -> Result<Option<[f32; 322]>, String> {
        let ObservationKind::ValueAccepted { value } = &sign.kind else {
            return Ok(None);
        };
        let Some(id) = &sign.placement_id else {
            return Ok(None);
        };
        let Some(part) = plan.fragments.iter().find(|f| {
            f.placements
                .iter()
                .any(|p| &p.placement_id == id && p.implementation_id.as_str() == catalog::RESULT)
        }) else {
            return Ok(None);
        };
        let cord = result_cord(part, id)?;
        if sign.plan_id.as_ref() != Some(&plan.plan_id)
            || sign.active_play_id.is_none()
            || sign.host_id != part.host_id
            || sign.boot_id != part.boot_id
            || sign.face_id.is_some()
            || sign.connection_id.as_ref() != Some(&cord.connection_id)
            || value.value_kind != cord.value_kind
            || value.encoded.len() > CORD_BYTES as usize
        {
            return Err("mismatched numeric result receipt".into());
        }
        let mut codec =
            FixedF32VectorCodec::<322>::prepare(&fixed_numeric_type(catalog::OUTPUT_TYPE)?)
                .map_err(|e| format!("{e:?}"))?;
        let mut bins = [0.; 322];
        codec
            .decode(&value.encoded, &mut bins)
            .map_err(|e| format!("invalid numeric result: {e:?}"))?;
        if codec.encode(&bins).map_err(|e| format!("{e:?}"))? != value.encoded {
            return Err("noncanonical numeric result".into());
        }
        Ok(Some(bins))
    }
}

#[test]
fn numeric_terminal_requires_complete_retired_evidence() {
    let samples = vec!["1.0"; 320].join(", ");
    let source=format!("plot finite {{\n input: structured-info/literal(value = [{samples}])\n transform: numeric/real-dft320\n output: structured-info/result\n input.value >> transform.value\n transform.result >> output.value\n}}.\n");
    let mut owner = InstalledNumericValues::local(RegionServiceConfig::new(1)).unwrap();
    let NumericValueRun {
        mut report,
        results,
        observations,
        ..
    } = owner
        .run(
            &source,
            "finite",
            NumericValuePolicy::MinimumBacking,
            &RunControl::default(),
        )
        .unwrap();
    assert!(matches!(
        observations.last().unwrap().kind,
        ObservationKind::PlanTerminal {
            disposition: TerminalDisposition::Completed
        }
    ));
    let refused = |report: &RegionRunReport| {
        let mut seq = 41;
        assert!(project(report, &results, &mut seq, None).is_err());
        assert_eq!(seq, 41);
    };
    let commit = report.retirement.workers[0]
        .local_signs
        .iter()
        .position(|s| s.kind == Event::BackCompleted)
        .unwrap();
    let event = report.retirement.workers[0].local_signs.remove(commit);
    refused(&report);
    report.retirement.workers[0]
        .local_signs
        .insert(commit, event);
    report.retirement.workers[0].local_signs.push(event);
    refused(&report);
    report.retirement.workers[0].local_signs.pop();
    let mut exhausted = u64::MAX - 1;
    assert!(project(&report, &results, &mut exhausted, None).is_err());
    assert_eq!(exhausted, u64::MAX - 1);
    report.retirement.workers[0].cancellation = None;
    refused(&report);
    report.retirement.workers[0].cancellation = Some(Ok(()));
    report.retirement.host_error = Some("retirement failed".into());
    refused(&report);
}

#[test]
fn completed_presentation_requires_both_exact_halves_of_each_cut() {
    if !std::thread::available_parallelism().is_ok_and(|n| n.get() >= 2) {
        return; // no cross-worker reservation available
    }
    let mut owner = InstalledNumericValues::local(RegionServiceConfig::new(3)).unwrap();
    let mut report = owner
        .run(
            include_str!("../../../../../semantics/ai/examples/spectra.conduit"),
            "spectra",
            NumericValuePolicy::BalanceIndependentTransforms,
            &RunControl::default(),
        )
        .unwrap()
        .report;
    let plan = report.retirement.plan.clone().unwrap();
    let part = &plan.fragments[0];
    let prepared = PreparedExecutionRegions::prepare(
        &plan,
        &part.fragment_id,
        ExecutionRegionLimits {
            maximum_regions: 3,
            maximum_lanes: 3,
            maximum_nodes: 12,
            maximum_cords: 8,
        },
    )
    .unwrap();
    assert!(!prepared.transfers().is_empty());
    completed(&report, part, &prepared).unwrap();
    for kind in [Event::RemoteInputAdmitted, Event::RemoteValueDelivered] {
        let (lane, index) = report
            .retirement
            .workers
            .iter()
            .enumerate()
            .find_map(|(i, w)| {
                w.local_signs
                    .iter()
                    .position(|s| s.kind == kind)
                    .map(|j| (i, j))
            })
            .unwrap();
        let event = report.retirement.workers[lane].local_signs.remove(index);
        assert!(completed(&report, part, &prepared).is_err());
        report.retirement.workers[lane]
            .local_signs
            .insert(index, event);
        report.retirement.workers[lane].local_signs.push(event);
        assert!(completed(&report, part, &prepared).is_err());
        report.retirement.workers[lane].local_signs.pop();
        let remote = report.retirement.workers[lane]
            .remote_signs
            .iter()
            .position(|(seq, _)| *seq == event.sequence)
            .unwrap();
        report.retirement.workers[lane].remote_signs[remote]
            .1
            .sequence += 1;
        assert!(completed(&report, part, &prepared).is_err());
        report.retirement.workers[lane].remote_signs[remote]
            .1
            .sequence -= 1;
        completed(&report, part, &prepared).unwrap();
    }
}
