//! Reconstruct the admitted report from the actual Fore bytes. The original
//! output is a candidate until the producer reproduces every byte.
use super::*;
type Error = ProjectionEvidenceRefusal;
type Writer<'a> = ProjectionEvidenceWriter<'a>;
const POLICY: usize = 1 + QUANTITY_ENCODED_LEN + RATIONAL_QUANTITY_MAX_ENCODED_BYTES;
const LIMITS: ProjectionEvidenceLimits = ProjectionEvidenceLimits {
    source_bytes: QUANTITY_VALUE_MAX_ENCODED_BYTES,
    target_bytes: NUMERICAL_NEAR_MAX_BYTES as usize,
    policy_bytes: POLICY,
    detail_bytes: 1 + EXACT_RATIONAL_MAX_ENCODED_BYTES,
    total_bytes: 32 * 1024,
};

/// Caller-owned replay outside the kernel. Each reconstruction starts a fresh
/// producer work meter and borrows one staging buffer. No scheduler is started.
pub struct NumericalProjectionReplay(NearQuantityBack);
impl NumericalProjectionReplay {
    #[cfg(test)]
    pub(super) fn from_test_back(back: NearQuantityBack) -> Self {
        Self(back)
    }
    pub const MAX_BYTES: usize = MATHEMATICAL_NEAR_EVIDENCE_MAX_BYTES;
    pub fn frame_bound(&self) -> usize {
        self.0.frame_bound()
    }
    pub fn prepare(plan: &Plan) -> Result<Self, String> {
        let [PlannedActivationEntry::Unary(each)] = plan.activations.as_slice() else {
            return Err("expected one numerical Each".into());
        };
        crate::flow_activation::validate_near_each(plan, each)?;
        crate::installed_std::prepare_near_value(&each.selected_plan.fragments[0].placements[0])
            .map(Self)
    }
    /// Only publish the returned span. On failure staging may contain partial bytes.
    pub fn reconstruct<'a>(
        &mut self,
        input: &[u8],
        output: &[u8],
        staging: &'a mut [u8],
        work: &mut NumericalReplayWork,
    ) -> Result<&'a [u8], NearRefusal> {
        if input.len() > self.0.input_bound() as usize
            || output.len() > self.0.output_bound() as usize
        {
            return Err(NearRefusal::Extent);
        }
        work.charge(NumericalReplayWork::REPORT)?;
        let n = self.0.evaluate_with_evidence(input, Some(staging))?;
        if self.0.state.encoding.encoded() != output || n == 0 {
            return Err(NearRefusal::Encoding);
        }
        Ok(&staging[..n])
    }
}

pub(super) struct Capture<'a> {
    input: &'a [u8],
    output: &'a [u8],
    staging: &'a mut [u8],
    pub(super) length: usize,
    configuration: [u8; POLICY],
    used: usize,
}
impl<'a> Capture<'a> {
    pub(super) fn new(input: &'a [u8], output: &'a [u8], staging: &'a mut [u8]) -> Self {
        Self {
            input,
            output,
            staging,
            length: 0,
            configuration: [0; POLICY],
            used: 0,
        }
    }
    pub(super) fn configure(
        &mut self,
        requested: Quantity,
        effective: RationalQuantity,
        algorithm: NearQuantityAlgorithm,
    ) -> Result<(), NearRefusal> {
        // Tag 0 is exact, tag 1 is binary32 nearest-ties-even.
        self.configuration[0] = match algorithm {
            NearQuantityAlgorithm::ExactRational => 0,
            NearQuantityAlgorithm::Binary32 => 1,
            NearQuantityAlgorithm::EnclosedBinary32 => return Err(NearRefusal::Lifecycle),
        };
        let end = 1 + QUANTITY_ENCODED_LEN;
        self.configuration[1..end].copy_from_slice(&requested.encode());
        self.used = end
            + effective
                .encode(&mut self.configuration[end..])
                .map_err(|_| NearRefusal::Encoding)?;
        Ok(())
    }
    pub(super) fn encode<D: ProjectionDomain<Detail: Detail>, P: ProjectionPolicy<D>>(
        &mut self,
        domain: &D,
        policy: &P,
        input: ProjectionInput<'_, D>,
    ) -> Result<(), NearRefusal> {
        let config = &self.configuration[..self.used];
        let digest = semantic_digest("numeric/near-configuration@1", config);
        let bound = Bound {
            inner: policy,
            digest,
        };
        let report =
            ProjectionReport::new(domain, &bound, input).map_err(|_| NearRefusal::Encoding)?;
        report
            .require_bound_policy(policy.identity(), digest)
            .map_err(|_| NearRefusal::Tolerance)?;
        let codec = Codec {
            input: self.input,
            output: self.output,
            config,
            digest,
        };
        self.length = encode_projection_evidence(&report, &codec, LIMITS, self.staging).map_err(
            |e| match e {
                Error::BufferTooSmall | Error::Extent => NearRefusal::Extent,
                _ => NearRefusal::Encoding,
            },
        )?;
        Ok(())
    }
}
struct Bound<'a, P> {
    inner: &'a P,
    digest: [u8; 32],
}
impl<D: ProjectionDomain, P: ProjectionPolicy<D>> ProjectionPolicy<D> for Bound<'_, P> {
    fn identity(&self) -> ProjectionText<'_> {
        self.inner.identity()
    }
    fn configuration_digest(&self) -> Option<[u8; 32]> {
        Some(self.digest)
    }
    fn permits(&self, s: &D::Source, t: &D::Target, f: &[ProjectionFact<'_, D>]) -> bool {
        self.inner.permits(s, t, f)
    }
}

pub(super) trait Detail {
    fn write(&self, w: &mut Writer<'_>) -> Result<(), Error>;
}
impl Detail for () {
    fn write(&self, _: &mut Writer<'_>) -> Result<(), Error> {
        Err(Error::DomainEncoding)
    }
}
impl Detail for Binary32ErrorClaim {
    fn write(&self, w: &mut Writer<'_>) -> Result<(), Error> {
        let (tag, value) = match self {
            Self::ExactDistance(v) => (0, v),
            Self::CertifiedBound(v) => (1, v),
        };
        let mut bytes = [0; EXACT_RATIONAL_MAX_ENCODED_BYTES];
        let n = value
            .encode(&mut bytes)
            .map_err(|_| Error::DomainEncoding)?;
        w.tag(tag)?;
        w.raw(&bytes[..n])
    }
}
struct Codec<'a> {
    input: &'a [u8],
    output: &'a [u8],
    config: &'a [u8],
    digest: [u8; 32],
}
impl<D: ProjectionDomain<Detail: Detail>> ProjectionEvidenceCodec<D> for Codec<'_> {
    fn identity(&self) -> ProjectionText<'_> {
        text("numeric/near-fore-reconstruction@1")
    }
    fn configuration_digest(&self) -> [u8; 32] {
        self.digest
    }
    fn source(&self, _: &D::Source, w: &mut Writer<'_>) -> Result<(), Error> {
        w.raw(self.input)
    }
    fn target(&self, _: &D::Target, w: &mut Writer<'_>) -> Result<(), Error> {
        w.raw(self.output)
    }
    fn detail(&self, d: &D::Detail, w: &mut Writer<'_>) -> Result<(), Error> {
        d.write(w)
    }
    fn policy(&self, w: &mut Writer<'_>) -> Result<(), Error> {
        w.raw(self.config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_and_rounded_frames_use_only_prepared_storage_and_reject_short_or_changed_bytes() {
        let input = Quantity::parse_plot_literal("0.3m").unwrap().encode();
        let requested = Quantity::parse_plot_literal("0.01m").unwrap();
        for algorithm in [
            NearQuantityAlgorithm::ExactRational,
            NearQuantityAlgorithm::Binary32,
        ] {
            let mut producer = NearQuantityBack::new(requested, algorithm).unwrap();
            producer.evaluate(&input).unwrap();
            let mut output = producer.state.encoding.encoded().to_vec();
            let mut replay =
                NumericalProjectionReplay(NearQuantityBack::new(requested, algorithm).unwrap());
            let mut staging = vec![0; NumericalProjectionReplay::MAX_BYTES];
            let mut work = NumericalReplayWork::new(NumericalReplayWork::required(0, 4));
            let mut short = NumericalReplayWork::new(NumericalReplayWork::REPORT - 1);
            let guard = crate::allocation_probe::begin();
            assert_eq!(
                replay.reconstruct(&input, &output, &mut staging, &mut short),
                Err(NearRefusal::Work)
            );
            assert_eq!(short.remaining(), NumericalReplayWork::REPORT - 1);
            assert!(staging.iter().all(|&b| b == 0));
            let frame = replay
                .reconstruct(&input, &output, &mut staging, &mut work)
                .unwrap();
            let view = inspect_projection_evidence(frame).unwrap();
            assert_eq!(view.source_bytes, input);
            assert_eq!(view.target_bytes, Some(output.as_slice()));
            assert_eq!(view.facts().len(), 3);
            assert_eq!(
                *view.configuration_digest,
                semantic_digest("numeric/near-configuration@1", view.policy_bytes)
            );
            let n = frame.len();
            assert_eq!(
                replay.reconstruct(&input, &output, &mut staging[..n - 1], &mut work),
                Err(NearRefusal::Extent)
            );
            assert_eq!(
                replay
                    .reconstruct(&input, &output, &mut staging[..n], &mut work)
                    .unwrap()
                    .len(),
                n
            );
            output[0] ^= 1;
            assert_eq!(
                replay.reconstruct(&input, &output, &mut staging, &mut work),
                Err(NearRefusal::Encoding)
            );
            assert_eq!(work.remaining(), 0);
            output[0] ^= 1;
            assert_eq!(
                replay.reconstruct(&input, &output, &mut staging, &mut work),
                Err(NearRefusal::Work)
            );
            assert_eq!(guard.finish(), 0);
        }
    }
}

#[cfg(test)]
#[test]
fn exact_answer_cannot_substitute_a_different_producer_policy() {
    use crate::numerical_fore::{NumericalPairRefusal, NumericalVerifier};
    use NearQuantityAlgorithm::{Binary32, ExactRational};
    let input = Quantity::parse_plot_literal("1.5m").unwrap().encode();
    let requested = Quantity::parse_plot_literal("0.01m").unwrap();
    let other = Quantity::parse_plot_literal("0.02m").unwrap();
    let zero = Quantity::parse_plot_literal("0m").unwrap();
    for (selected, substitute) in [(Binary32, ExactRational), (ExactRational, Binary32)] {
        let mut verifier = NumericalVerifier::from_policy(requested, selected).unwrap();
        let mut work = NumericalReplayWork::new(NumericalReplayWork::required(3, 0));
        for (limit, algorithm) in [
            (other, selected),
            (requested, substitute),
            (requested, selected),
        ] {
            let mut producer = NearQuantityBack::new(limit, algorithm).unwrap();
            producer.evaluate(&input).unwrap();
            let guard = crate::allocation_probe::begin();
            let mut short = NumericalReplayWork::new(NumericalReplayWork::PAIR - 1);
            assert_eq!(
                verifier.verify_pair(
                    &input,
                    producer.state.encoding.encoded(),
                    Some(zero),
                    &mut short
                ),
                Err(NumericalPairRefusal::Work)
            );
            assert_eq!(short.remaining(), NumericalReplayWork::PAIR - 1);
            let result = verifier.verify_pair(
                &input,
                producer.state.encoding.encoded(),
                Some(zero),
                &mut work,
            );
            assert_eq!(guard.finish(), 0);
            if limit == requested && algorithm == selected {
                assert_eq!(
                    result.unwrap().maximum_error(),
                    conduit_core::ExactRational::ZERO
                );
            } else {
                assert_eq!(result.unwrap_err(), NumericalPairRefusal::ProducerPolicy);
            }
        }
        assert_eq!(work.remaining(), 0);
    }
}
