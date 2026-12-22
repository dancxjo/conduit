//! Fixed-field handoff between an admitted sampler and the pool coordinator.
//! Requires an independently authenticated producer and its admitted Sign.
//! Correlation cannot grant capacity or synchronize two Host clocks.
use super::{LocalModelExecutionSample, ModelResidencyState};
use conduit_core::{
    CapabilityOffer, HostAdvertisement, MonotonicInstant, ResourceOffer, SignId, TemporalScale,
};
use conduit_planner::resource_cost::*;
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelExecutionReport {
    context: [u8; 32],
    observed: u64,
    acquired: u64,
    expires: u64,
    residency: ModelResidencyState,
}

/// Owned window over the receiving owner's independently admitted inventory.
pub struct BoundModelExecution<'a> {
    source: CostEvidenceSource<'a>,
    residency: ModelResidencyState,
}

impl BoundModelExecution<'_> {
    pub fn execution_observation(
        &self,
    ) -> Result<CostExecutionObservation<'_>, CostEvidenceRefusal> {
        CostExecutionObservation::admit(&self.source, self.residency.condition())
    }
}

// Hash the existing advertisement directly into the digest. No second copy
// of the inventory or provider strings travels with each sample.
fn context(
    source: &CostEvidenceSource<'_>,
    acquired: u64,
    residency: ModelResidencyState,
) -> Result<[u8; 32], String> {
    let mut hash = Sha256::new();
    hash.update(b"conduit/std/model-execution-context@1\0");
    serde_json::to_writer(
        &mut hash,
        &(
            source.host(),
            &source.offer().capability_id,
            source.resource().map(|r| &r.pool_id),
            source.sign(),
            source.calibration().identity(),
            source.calibration().revision(),
            source.window().observed(),
            source.window().expires(),
            acquired,
            residency,
        ),
    )
    .map_err(|e| format!("encode execution context: {e}"))?;
    Ok(hash.finalize().into())
}

impl LocalModelExecutionSample<'_> {
    pub fn report(&self) -> Result<ModelExecutionReport, String> {
        let source = self.source();
        let observed = source.window().observed().ticks();
        let acquired = observed
            .checked_add(self.sampling_duration().ticks())
            .ok_or("sampling interval overflow")?;
        Ok(ModelExecutionReport {
            context: context(source, acquired, self.state().residency)?,
            observed,
            acquired,
            expires: source.window().expires().ticks(),
            residency: self.state().residency,
        })
    }
}

impl ModelExecutionReport {
    /// The caller supplies the selected producer context and an independent
    /// current reading on its clock. Local coordinator ticks are inadmissible.
    pub fn bind<'a>(
        &self,
        host: &'a HostAdvertisement,
        offer: &'a CapabilityOffer,
        resource: &'a ResourceOffer,
        sign: &'a SignId,
        calibration: CostCalibrationRevision<'a>,
        now: &MonotonicInstant,
    ) -> Result<BoundModelExecution<'a>, String> {
        if now.clock().scale() != TemporalScale::Microseconds
            || self.acquired < self.observed
            || self.acquired > now.ticks()
            || self.acquired - self.observed > super::cost_observation::MAXIMUM_SAMPLING_US
            || self.expires.saturating_sub(self.observed)
                > super::cost_observation::MAXIMUM_VALIDITY_US
        {
            return Err("invalid model acquisition interval".into());
        }
        let instant = |ticks| {
            MonotonicInstant::new(ticks, now.clock().clone())
                .map_err(|e| format!("model clock: {e:?}"))
        };
        let window = CostObservationWindow::admit(instant(self.observed)?, instant(self.expires)?)
            .map_err(|e| format!("model window: {e:?}"))?;
        let source =
            CostEvidenceSource::bind(host, offer, Some(resource), sign, calibration, window)
                .map_err(|e| format!("model source: {e:?}"))?;
        if context(&source, self.acquired, self.residency)? != self.context {
            return Err("model observation context changed".into());
        }
        source
            .validate_at(host, calibration, now)
            .map_err(|e| format!("model freshness: {e:?}"))?;
        Ok(BoundModelExecution {
            source,
            residency: self.residency,
        })
    }
}
