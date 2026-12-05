//! Seal a committed kernel observation under its exact admitted producer identity.
use super::allocation_probe;
use conduit_core::*;
use conduit_dht11_observation::{
    recording::{
        PreparedRecordingReader, PreparedRecordingSnapshot, RecordingContext, RecordingDisposition,
    },
    ObservationContract,
};
use conduit_environment_runtime::publication::{PublicationChannel, PublicationSnapshot};

pub(super) struct Prepared<'a> {
    host: &'a HostId,
    boot: &'a BootId,
    plan: &'a PlanId,
    play: ActivePlayId,
    contract: &'a ObservationContract,
    snapshot: PreparedRecordingSnapshot,
}

impl<'a> Prepared<'a> {
    pub(super) fn new(plan: &'a Plan, contract: &'a ObservationContract) -> Self {
        let host = &plan.fragments[0].host_id;
        let boot = &plan.fragments[0].boot_id;
        let play = bind_active_play(&plan.plan_id, host, boot, 0).active_play_id;
        let context = || RecordingContext {
            host,
            boot,
            plan: &plan.plan_id,
            play: &play,
        };
        let bytes = PreparedRecordingSnapshot::content_bytes(context(), contract, 1).unwrap();
        let reference = BoundedResourceRef {
            identity: ResourceSemanticIdentity::from_digest([3; 32]),
            content_profile: "text/json-utf8@1".into(),
            access_class: "resource/snapshot@1".into(),
            extent: ResourceExtent {
                bytes: bytes as u64,
                items: Some(1),
            },
            lifetime: ResourceLifetime {
                version: ResourceVersionIdentity::from_digest([4; 32]),
                expires_at: None,
            },
        };
        let snapshot =
            PreparedRecordingSnapshot::prepare(context(), contract, 1, &reference).unwrap();
        Self {
            host,
            boot,
            plan: &plan.plan_id,
            play,
            contract,
            snapshot,
        }
    }

    pub(super) fn verify(
        &mut self,
        channel: usize,
        canonical: &[u8],
        tick: Option<u64>,
        scenario: usize,
    ) {
        let Some(tick) = tick else {
            assert_eq!(
                PublicationChannel::ALL[channel],
                PublicationChannel::GeometryRefusal
            );
            assert!(self.snapshot.seal().is_err());
            return;
        };
        let publication = PublicationSnapshot {
            channel: PublicationChannel::ALL[channel],
            sequence: 1,
            canonical,
        };
        let mut scratch = [0; conduit_dht11_observation::MAXIMUM_BYTES as usize];
        let (appended, memory) = allocation_probe::observe(|| {
            publication.append_acquired(tick, &mut self.snapshot, &mut scratch)
        });
        appended.unwrap();
        assert_eq!((memory.allocations, memory.reallocations), (0, 0));
        let context = RecordingContext {
            host: self.host,
            boot: self.boot,
            plan: self.plan,
            play: &self.play,
        };
        let mut reader = PreparedRecordingReader::prepare(context, self.contract).unwrap();
        reader.read(self.snapshot.seal().unwrap()).unwrap();
        let sample = reader.sample(0).unwrap();
        assert_eq!((sample.sequence, sample.sampled_at_boot_ms), (1, tick));
        let expected = match scenario {
            0 | 5 => RecordingDisposition::Available,
            1 => RecordingDisposition::Checksum,
            2 => RecordingDisposition::CaptureTimeout,
            3 => RecordingDisposition::ProviderFailed,
            6 => RecordingDisposition::ShortFrame,
            _ => unreachable!("geometry refusal has no acquisition tick"),
        };
        assert_eq!(sample.disposition, expected);
    }
}
