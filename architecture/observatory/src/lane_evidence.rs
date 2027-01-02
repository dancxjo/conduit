//! Read-only operator projection of two retained worker intervals. The caller
//! supplies the authorized origin. Logical partitions alone carry no timing.
use crate::{cost_explanation::BoundedText, CostExplanationRefusal as Refusal};
use alloc::string::String;
use conduit_core::{ActivePlayIdentity, ExecutionRegionId, Plan, ResourceObservation};
use core::fmt::{self, Write};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerInterval {
    pub tid: i32,
    pub start_ns: u64,
    pub end_ns: u64,
    pub cpu_ns: u64,
    pub committed_ns: Option<u64>,
}

impl WorkerInterval {
    /// A descheduled thread can overlap in wall time alone. Credit only CPU
    /// time exceeding the enclosing interval, with a millisecond of margin.
    pub fn overlap_ns(self, other: Self) -> u64 {
        // The margin applies to the pair only after both CPU readings fit
        // inside their own wall intervals. Never credit a clock_skew row.
        if self.tid == other.tid
            || self.cpu_ns > self.end_ns.saturating_sub(self.start_ns)
            || other.cpu_ns > other.end_ns.saturating_sub(other.start_ns)
        {
            return 0;
        }
        let intersection = self
            .end_ns
            .min(other.end_ns)
            .saturating_sub(self.start_ns.max(other.start_ns));
        let enclosing = self
            .end_ns
            .max(other.end_ns)
            .saturating_sub(self.start_ns.min(other.start_ns));
        (u128::from(self.cpu_ns) + u128::from(other.cpu_ns))
            .saturating_sub(u128::from(enclosing) + 1_000_000)
            .min(u128::from(intersection)) as u64
    }
}

pub enum LaneEvidence<'a> {
    Missing,
    Fixture,
    Emulator,
    Unsupported,
    Linux {
        play: &'a ActivePlayIdentity,
        /// Lane-pool observations before admission and while held by this Play.
        reservation: [&'a ResourceObservation; 2],
        samples: [(&'a ExecutionRegionId, WorkerInterval); 2],
    },
}

/// One verified single-Host Plan. The sample scope is computation inside the
/// measured Steps, never whole-Host utilization or a CPU affinity claim.
pub fn render_lane_evidence(plan: &Plan, evidence: LaneEvidence<'_>) -> Result<String, Refusal> {
    let [fragment] = plan.fragments.as_slice() else {
        return Err(Refusal::InconsistentSelection);
    };
    let regions = &fragment.execution_regions;
    if regions.len() > 256 {
        return Err(Refusal::Extent);
    }
    if !conduit_core::verify_plan(plan) {
        return Err(Refusal::InconsistentSelection);
    }
    let mut out = BoundedText(String::new());
    writeln!(
        out,
        "source={} plan={} logical_regions={}",
        plan.source_document_id.as_str().escape_default(),
        plan.plan_id.as_str().escape_default(),
        regions.len()
    )
    .map_err(|_| Refusal::Extent)?;
    let (play, samples, [before, held]) = match evidence {
        LaneEvidence::Linux {
            play,
            samples,
            reservation,
        } => (play, samples, reservation),
        other => {
            let origin = match other {
                LaneEvidence::Missing => "missing",
                LaneEvidence::Fixture => "fixture",
                LaneEvidence::Emulator => "emulator",
                LaneEvidence::Unsupported => "unsupported",
                LaneEvidence::Linux { .. } => unreachable!(),
            };
            writeln!(out, "origin={origin} physical_overlap=unavailable")
                .map_err(|_| Refusal::Extent)?;
            return Ok(out.0);
        }
    };
    let [(ra, a), (rb, b)] = samples;
    if !play.has_canonical_id()
        || play.plan_id != plan.plan_id
        || play.host_id != fragment.host_id
        || play.boot_id != fragment.boot_id
        || (ra == rb) != (a.tid == b.tid)
    {
        return Err(Refusal::InconsistentSelection);
    }
    let units = regions
        .iter()
        .try_fold(0u32, |n, r| n.checked_add(r.lane_resource.units))
        .ok_or(Refusal::Extent)?;
    if regions
        .iter()
        .any(|r| !r.scheduling.is_partitioned() || r.lane_count != 1)
        || before.sign_id == held.sign_id
        || before.unreserved_units.checked_sub(held.unreserved_units) != Some(units)
        || [before, held].iter().any(|o| {
            o.host_id != play.host_id
                || o.boot_id != play.boot_id
                || o.offer_generation != fragment.offer_generation
                || regions.iter().any(|r| {
                    r.lane_resource.pool_id != o.pool_id || r.lane_resource.class_id != o.class_id
                })
        })
    {
        return Err(Refusal::InconsistentSelection);
    }
    for (id, s) in samples {
        if !regions
            .iter()
            .any(|r| &r.region_id == id && r.lane_count == 1)
            || s.tid <= 0
            || s.start_ns >= s.end_ns
            || s.committed_ns.is_some_and(|at| at < s.end_ns)
            || s.cpu_ns > (s.end_ns - s.start_ns).saturating_add(1_000_000)
        {
            return Err(Refusal::InconsistentSelection);
        }
    }
    let render = |out: &mut BoundedText| -> fmt::Result {
        writeln!(
            out,
            "origin=linux-thread-cpu host={} boot={} play={}",
            play.host_id.as_str().escape_default(),
            play.boot_id.as_str().escape_default(),
            play.active_play_id.as_str().escape_default()
        )?;
        writeln!(
            out,
            "reserved_units={} generation={} before_sign={} held_sign={}",
            units,
            held.offer_generation.0,
            before.sign_id.as_str().escape_default(),
            held.sign_id.as_str().escape_default()
        )?;
        for region in regions {
            writeln!(
                out,
                "region={} lane_pool={} planned_units={} memory_bytes={}",
                region.region_id.as_str().escape_default(),
                region.lane_resource.pool_id.as_str().escape_default(),
                region.lane_resource.units,
                region.requirements.runtime_memory_bytes
            )?;
            let mut measured = false;
            for (id, s) in samples {
                if id != &region.region_id {
                    continue;
                }
                measured = true;
                let wall = s.end_ns - s.start_ns;
                write!(
                    out,
                    "tid={} cpu_ns={} wall_ns={} step_cpu_permille=",
                    s.tid, s.cpu_ns, wall,
                )?;
                if s.cpu_ns <= wall {
                    write!(out, "{}", u128::from(s.cpu_ns) * 1000 / u128::from(wall))?;
                } else {
                    write!(out, "clock_skew")?;
                }
                write!(out, " compute_end_to_commit_ns=")?;
                match s.committed_ns {
                    Some(at) => writeln!(out, "{}", at - s.end_ns)?,
                    None => writeln!(out, "missing")?,
                }
            }
            if !measured {
                writeln!(out, "timing=missing")?;
            }
        }
        let overlap = a.overlap_ns(b);
        let status = if ra == rb {
            "serial"
        } else if overlap == 0 {
            "inconclusive"
        } else {
            "observed"
        };
        writeln!(out, "physical_overlap={status} overlap_ns={overlap}")
    };
    render(&mut out).map_err(|_| Refusal::Extent)?;
    Ok(out.0)
}

/// Timings from a single worker's consuming Step and its associated
/// BackCompleted Sign. Sequences are local to that worker.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepSample {
    pub placement: conduit_core::PlacementId,
    pub region: ExecutionRegionId,
    pub queued_ns: u64,
    pub consumed: u32,
    pub completed: u32,
    pub time: WorkerInterval,
}

/// Two samples from one retired Play. These self-reported measurements
/// are historical observations, never authority or a placement guarantee.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinuxSteps {
    pub play: ActivePlayIdentity,
    pub reservation: [ResourceObservation; 2],
    pub samples: [StepSample; 2],
}

impl LinuxSteps {
    /// The installed Spectra profile is the only producer of this record.
    pub fn supports(plan: &Plan) -> bool {
        let [part] = plan.fragments.as_slice() else {
            return false;
        };
        plan.completion_policy == conduit_core::PlanCompletionPolicy::SemanticCompletion
            && part
                .placements
                .iter()
                .filter(|p| p.kind_id.as_str() == "numeric/real-dft320")
                .count()
                == 2
            && part
                .placements
                .iter()
                .filter(|p| p.is_local_presentation_sink())
                .count()
                == 2
    }

    pub fn render(&self, plan: &Plan, report: &crate::PlayReport) -> Result<String, Refusal> {
        let [part] = plan.fragments.as_slice() else {
            return Err(Refusal::InconsistentSelection);
        };
        let [a, b] = &self.samples;
        let [before, held] = &self.reservation;
        let reserved = before
            .unreserved_units
            .checked_sub(held.unreserved_units)
            .ok_or(Refusal::InconsistentSelection)?;
        if !Self::supports(plan)
            || self.play.active_play_id != report.active_play_id
            || self.play.host_id != report.host_id
            || self.play.boot_id != report.boot_id
            || self.play.plan_id != report.plan_id
            || report.terminal_disposition != Some(conduit_core::TerminalDisposition::Completed)
            || a.placement == b.placement
            || (a.region == b.region
                && (a.time.end_ns > b.time.start_ns || a.consumed >= b.consumed))
            || self.reservation.iter().any(|o| {
                o.health != conduit_core::ResourceHealth::Ready || o.sign_id.as_str().is_empty()
            })
            || held.utilized_units.checked_sub(before.utilized_units) != Some(reserved)
            || self.samples.iter().any(|s| {
                s.queued_ns > s.time.start_ns
                    || s.consumed >= s.completed
                    || s.time.committed_ns.is_none()
                    || !part.placements.iter().any(|p| {
                        p.placement_id == s.placement && p.kind_id.as_str() == "numeric/real-dft320"
                    })
                    || !part.execution_regions.iter().any(|r| {
                        r.region_id == s.region && r.admitted_placements.contains(&s.placement)
                    })
            })
        {
            return Err(Refusal::InconsistentSelection);
        }
        render_lane_evidence(
            plan,
            LaneEvidence::Linux {
                play: &self.play,
                reservation: [before, held],
                samples: [(&a.region, a.time), (&b.region, b.time)],
            },
        )
    }
}
