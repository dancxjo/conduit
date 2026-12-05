//! Seal a committed kernel observation under its exact admitted producer identity.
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
    reference: BoundedResourceRef,
    scratch: [u8; conduit_dht11_observation::MAXIMUM_BYTES as usize],
}

impl<'a> Prepared<'a> {
    pub(super) fn new(plan: &'a Plan, contract: &'a ObservationContract, count: usize) -> Self {
        let host = &plan.fragments[0].host_id;
        let boot = &plan.fragments[0].boot_id;
        let play = bind_active_play(&plan.plan_id, host, boot, 0).active_play_id;
        let context = || RecordingContext {
            host,
            boot,
            plan: &plan.plan_id,
            play: &play,
        };
        let bytes = PreparedRecordingSnapshot::content_bytes(context(), contract, count).unwrap();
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
            PreparedRecordingSnapshot::prepare(context(), contract, count, &reference).unwrap();
        Self {
            host,
            boot,
            plan: &plan.plan_id,
            play,
            contract,
            snapshot,
            reference,
            scratch: [0; conduit_dht11_observation::MAXIMUM_BYTES as usize],
        }
    }

    pub(super) fn append(&mut self, publication: &PublicationSnapshot<'_>, tick: Option<u64>) {
        let Some(tick) = tick else {
            assert_eq!(publication.channel, PublicationChannel::GeometryRefusal);
            return;
        };
        publication
            .append_acquired(tick, &mut self.snapshot, &mut self.scratch)
            .unwrap();
    }

    #[allow(
        dead_code,
        reason = "only the authored appliance proof exports custody"
    )]
    pub(super) fn export(&mut self, output: impl std::io::Write) {
        serde_json::to_writer(
            output,
            &serde_json::json!({
                "host_id": self.host,
                "boot_id": self.boot,
                "plan_id": self.plan,
                "active_play_id": self.play,
                "reference": self.reference.encode().unwrap(),
                "sealed": self.snapshot.seal().unwrap(),
            }),
        )
        .unwrap();
    }

    pub(super) fn verify(
        &mut self,
        count: usize,
        period_ms: u64,
        first_tick: u64,
        scenario: usize,
    ) {
        if scenario == 4 {
            assert!(self.snapshot.seal().is_err());
            return;
        }
        let context = RecordingContext {
            host: self.host,
            boot: self.boot,
            plan: self.plan,
            play: &self.play,
        };
        let mut reader = PreparedRecordingReader::prepare(context, self.contract).unwrap();
        reader.read(self.snapshot.seal().unwrap()).unwrap();
        assert_eq!(reader.len(), count);
        let expected = match scenario {
            0 | 5 => RecordingDisposition::Available,
            1 => RecordingDisposition::Checksum,
            2 => RecordingDisposition::CaptureTimeout,
            3 => RecordingDisposition::ProviderFailed,
            6 => RecordingDisposition::ShortFrame,
            _ => unreachable!("geometry refusal has no acquisition tick"),
        };
        for index in 0..count {
            let sample = reader.sample(index).unwrap();
            let sequence = index as u64 + 1;
            assert_eq!(sample.sequence, sequence);
            assert_eq!(
                sample.sampled_at_boot_ms,
                first_tick + index as u64 * period_ms
            );
            assert_eq!(sample.disposition, expected);
        }
    }
}
