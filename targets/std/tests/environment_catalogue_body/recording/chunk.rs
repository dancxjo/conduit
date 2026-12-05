//! Finite synthetic acquisition facts; file readback must validate them against
//! this independently retained context, never a context selected from JSON.
use conduit_core::*;
use conduit_dht11_observation::{
    recording::*, ObservationContract, PreparedObservationQuantityForms,
};
pub(super) struct Chunk {
    pub bytes: Vec<u8>,
    pub reference: BoundedResourceRef,
    host: HostId,
    boot: BootId,
    plan: PlanId,
    play: ActivePlayId,
    observation: Vec<u8>,
}
impl Chunk {
    fn context(&self) -> RecordingContext<'_> {
        RecordingContext {
            host: &self.host,
            boot: &self.boot,
            plan: &self.plan,
            play: &self.play,
        }
    }
    pub fn new(generation: u8) -> Self {
        let contract = ObservationContract::prepare().unwrap();
        let mut forms = PreparedObservationQuantityForms::prepare(&contract).unwrap();
        let observation = forms.unpack(&[198, 0, 78, 2]).unwrap().to_vec();
        let mut chunk = Self {
            bytes: Vec::new(),
            reference: super::super::fixture::chunk(17),
            host: "host/synthetic-acquisition".into(),
            boot: format!("boot/synthetic-acquisition/{generation}").into(),
            plan: "plan/synthetic-acquisition".into(),
            play: "play/synthetic-acquisition".into(),
            observation,
        };
        let mut writer = PreparedRecordingChunk::prepare(chunk.context(), &contract).unwrap();
        for (sequence, time, disposition) in [
            (7, 1000, RecordingDisposition::Available),
            (9, 5000, RecordingDisposition::CaptureTimeout),
            (10, 5100, RecordingDisposition::Available),
        ] {
            writer
                .append(
                    sequence,
                    time,
                    disposition,
                    (disposition == RecordingDisposition::Available)
                        .then_some(chunk.observation.as_slice()),
                )
                .unwrap();
        }
        chunk.bytes = writer.seal().unwrap().as_bytes().to_vec();
        chunk.reference.extent.bytes = chunk.bytes.len() as u64;
        chunk.reference.lifetime.version = ResourceVersionIdentity::from_digest([generation; 32]);
        chunk
    }
    pub fn validate_content(&self, readback: &[u8]) -> PreparedRecordingReader {
        assert_eq!(readback, self.bytes);
        let contract = ObservationContract::prepare().unwrap();
        let mut reader = PreparedRecordingReader::prepare(self.context(), &contract).unwrap();
        reader
            .read(core::str::from_utf8(readback).unwrap())
            .unwrap();
        assert_eq!(reader.len(), 3);
        for (i, (sequence, time, disposition, gap)) in [
            (7, 1000, RecordingDisposition::Available, None),
            (9, 5000, RecordingDisposition::CaptureTimeout, Some((8, 8))),
            (10, 5100, RecordingDisposition::Available, None),
        ]
        .into_iter()
        .enumerate()
        {
            let sample = reader.sample(i).unwrap();
            assert_eq!(
                (
                    sample.sequence,
                    sample.sampled_at_boot_ms,
                    sample.disposition,
                    sample.gap_before
                ),
                (sequence, time, disposition, gap)
            );
            assert_eq!(
                sample.observation,
                (disposition == RecordingDisposition::Available)
                    .then_some(self.observation.as_slice())
            );
        }
        reader
    }
    pub fn pending(
        &self,
        reader: &mut PreparedRecordingReader,
        actual_chunk: BoundedResourceRef,
        catalogue: BoundedResourceRef,
    ) -> super::super::matching::facts::Pending {
        let first = reader.sample(0).unwrap().sequence;
        let last_index = reader.len() - 1;
        let last = reader.sample(last_index).unwrap().sequence;
        super::super::matching::facts::Pending {
            producer: [
                self.host.as_str(),
                self.boot.as_str(),
                self.plan.as_str(),
                self.play.as_str(),
            ]
            .map(String::from),
            first,
            last,
            samples: reader.len() as u64,
            chunk: actual_chunk,
            catalogue,
        }
    }
}
