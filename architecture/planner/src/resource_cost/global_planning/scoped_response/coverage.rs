//! Compare the independently retained scope against the result of ordinary
//! hard sealing. Never use a caller's PlanId alone to admit an assignment.
use super::*;
use conduit_core::{LineAvailability, MonotonicInstant, PlannedConnection, TemporalScale};
use ResponseRefusal as R;

pub(super) fn duration(d: MonotonicDuration) -> Duration {
    match d.scale() {
        TemporalScale::Seconds => Duration::from_secs(d.ticks()),
        TemporalScale::Milliseconds => Duration::from_millis(d.ticks()),
        TemporalScale::Microseconds => Duration::from_micros(d.ticks()),
        TemporalScale::Nanoseconds => Duration::from_nanos(d.ticks()),
    }
}

fn add(total: &mut Duration, value: Duration) -> Result<(), R> {
    *total = total.checked_add(value).ok_or(R::Overflow)?;
    Ok(())
}

fn bound(value: ResponseBound, required_work: bool) -> Result<Duration, R> {
    match value {
        ResponseBound::Unknown => Err(R::UnknownBound),
        ResponseBound::EstimateOnly => Err(R::EstimateOnly),
        ResponseBound::WorstCase(d) if required_work && d.ticks() == 0 => Err(R::InvalidBound),
        ResponseBound::WorstCase(d) => Ok(duration(d)),
    }
}

// Each endpoint contributes resolution and uncertainty, just as in
// CostMeasuredDuration. No shared quantization phase is guaranteed.
// Never subtract absolute ticks produced by different clocks.
fn margin(now: &MonotonicInstant) -> Result<Duration, R> {
    let clock = now.clock();
    let ticks = clock
        .uncertainty_ticks()
        .checked_add(clock.resolution_ticks())
        .and_then(|e| e.checked_mul(2))
        .ok_or(R::Overflow)?;
    Ok(duration(MonotonicDuration::new(ticks, clock.scale())))
}

fn covers(
    window: &CostObservationWindow,
    now: &MonotonicInstant,
    required: Duration,
) -> Result<(), R> {
    if window.observed().clock() != now.clock() {
        return Err(R::ClockChanged);
    }
    window.validate_at(now).map_err(|_| R::Stale)?;
    let age = now
        .elapsed_since(window.observed())
        .map_err(|_| R::ClockChanged)?;
    let left = window
        .expires()
        .elapsed_since(now)
        .map_err(|_| R::ClockChanged)?;
    // The bound already includes the endpoint margin for this Host.
    if duration(age) < margin(now)? || duration(left) <= required {
        return Err(R::Stale);
    }
    Ok(())
}

fn check_line(
    c: &PlannedConnection,
    proof: &ResponseCord<'_>,
    lines: &[LineOffer],
) -> Result<(), R> {
    match (&c.selected_line, c.admitted_lines.as_slice(), proof.line) {
        (None, [], None) => Ok(()),
        (Some(selected), [only], Some(expected)) if selected == only => {
            let mut offered = lines.iter().filter(|o| o.line_id == selected.line_id);
            if offered.next() != Some(expected)
                || offered.next().is_some()
                || !expected.validate_sign_identity()
                || expected.availability.availability != LineAvailability::Ready
                || expected.admitted_line() != *selected
            {
                return Err(R::LineChanged);
            }
            // Readiness alone does not bound delivery after loss.
            if selected.contract.reliability != conduit_core::LineReliability::Reliable {
                return Err(R::UnsupportedRealization);
            }
            Ok(())
        }
        // An alternate Line may be selected during Play. One bound for the
        // initial route cannot certify a fallback set.
        (_, [_, _, ..], _) => Err(R::UnsupportedRealization),
        _ => Err(R::LineChanged),
    }
}

pub(super) fn check(
    profile: &ResponseProfile<'_>,
    plan: &Plan,
    inputs: CostPlanningInputs<'_, '_>,
    deadline: Duration,
) -> Result<ResponseBreakdown, R> {
    if profile.plan != plan {
        return Err(R::PlanChanged);
    }
    if !plan.activations.is_empty()
        || !plan.activation_preparations.is_empty()
        || plan.fragments.iter().any(|f| {
            !f.shared_pools.is_empty()
                || !f.execution_fusions.is_empty()
                || !f.execution_regions.is_empty()
                || !f.fore_ports.is_empty()
                || !f.states.is_empty()
        })
    {
        return Err(R::UnsupportedRealization);
    }
    if profile.operations.len() != inputs.operations.len()
        || profile.hosts.len() != plan.fragments.len()
    {
        return Err(R::MissingCoverage);
    }
    let mut totals = ResponseBreakdown::default();
    for (proof, op) in profile.operations.iter().zip(inputs.operations) {
        if proof.demand.class().gear().gear_id != op.demand.class().gear().gear_id
            || proof.demand.validate_match(op.demand).is_err()
        {
            return Err(R::DemandChanged);
        }
        add(&mut totals.queue, bound(proof.queue, false)?)?;
        add(&mut totals.compute, bound(proof.compute, true)?)?;
    }
    let mut validity = Vec::with_capacity(plan.fragments.len());
    let mut cords = BTreeMap::new();
    for f in &plan.fragments {
        let host = profile
            .hosts
            .iter()
            .find(|p| p.host.host_id == f.host_id)
            .ok_or(R::HostChanged)?;
        let ctx = inputs
            .contexts
            .iter()
            .find(|c| c.host.host_id == f.host_id)
            .ok_or(R::HostChanged)?;
        if ctx.host != host.host
            || f.boot_id != ctx.host.boot_id
            || f.offer_generation != ctx.host.offer_generation
            || ctx.now.clock().host_id() != &f.host_id
            || ctx.now.clock().boot_id() != &f.boot_id
        {
            return Err(R::HostChanged);
        }
        add(&mut totals.clock, margin(ctx.now)?)?;
        add(&mut totals.dispatch, bound(host.dispatch, true)?)?;
        validity.push((host.validity, ctx.now));
        for edge in &f.connections {
            if cords
                .insert(&edge.connection_id, edge)
                .is_some_and(|other| other != edge)
            {
                return Err(R::PlanChanged);
            }
        }
    }
    if cords.len() != profile.cords.len() {
        return Err(R::MissingCoverage);
    }
    for proof in profile.cords {
        let c = cords.remove(proof.connection).ok_or(R::MissingCoverage)?;
        check_line(c, proof, inputs.options.line_offers)?;
        // Sealing checks the declared minimum. A submitted value can be
        // larger. Flow items may drain sequentially, so check each item.
        if c.track == conduit_core::ConnectionTrack::Payload {
            let sink = plan
                .fragments
                .iter()
                .flat_map(|f| &f.placements)
                .find(|p| p.placement_id == c.sink_placement_id)
                .ok_or(R::PlanChanged)?;
            let operation = profile
                .operations
                .iter()
                .find(|op| op.demand.class().gear().gear_id == sink.gear_id)
                .ok_or(R::MissingCoverage)?;
            if operation.demand.inputs().iter().any(|item| {
                item.port == &c.sink_port_id && item.value.encoded.len() > c.byte_capacity as usize
            }) {
                return Err(R::UnsupportedRealization);
            }
        }
        add(&mut totals.delivery, bound(proof.delivery, true)?)?;
    }
    for part in [
        totals.clock,
        totals.dispatch,
        totals.queue,
        totals.compute,
        totals.delivery,
    ] {
        add(&mut totals.required, part)?;
    }
    for (window, now) in validity {
        covers(window, now, totals.required)?;
    }
    // Hard sealing and observed_capacity have already validated every
    // reservation, including summed units by pool. Demand current producer
    // windows through this response, without adding unlike resource units.
    for timed in inputs.observations {
        let r = timed.observation();
        if plan.fragments.iter().any(|f| {
            f.host_id == r.host_id
                && f.boot_id == r.boot_id
                && f.offer_generation == r.offer_generation
                && f.placements.iter().any(|g| {
                    g.resources
                        .iter()
                        .any(|b| b.class_id == r.class_id && b.pool_id == r.pool_id)
                })
        }) {
            let ctx = inputs
                .contexts
                .iter()
                .find(|c| c.host.host_id == r.host_id)
                .ok_or(R::HostChanged)?;
            covers(timed.window(), ctx.now, totals.required)?;
        }
    }
    if totals.required > deadline {
        return Err(R::DeadlineExceeded {
            required: totals.required,
            deadline,
        });
    }
    Ok(totals)
}
