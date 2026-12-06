use super::*;
use conduit_core::{
    kind_id, ActivePlayId, BootId, HostId, PlanId, ResourceExtent, ResourceLifetime,
    ResourceRetention, ResourceSemanticIdentity, ResourceSharing, ResourceVersionIdentity,
};

struct Selected {
    host: HostId,
    boot: BootId,
    plan: PlanId,
    play: ActivePlayId,
    contract: ObservationContract,
    reference: BoundedResourceRef,
    content: ResourceContentRequirement,
}
impl Selected {
    fn context(&self) -> RecordingContext<'_> {
        RecordingContext {
            host: &self.host,
            boot: &self.boot,
            plan: &self.plan,
            play: &self.play,
        }
    }
    fn prepare() -> Self {
        let host: HostId = "host/producer".into();
        let boot: BootId = "boot/producer".into();
        let plan: PlanId = "plan/producer".into();
        let play: ActivePlayId = "play/producer".into();
        let contract = ObservationContract::prepare().unwrap();
        let bytes = PreparedRecordingSnapshot::content_bytes(
            RecordingContext {
                host: &host,
                boot: &boot,
                plan: &plan,
                play: &play,
            },
            &contract,
            2,
        )
        .unwrap();
        let identity = ResourceSemanticIdentity::from_digest([1; 32]);
        let version = ResourceVersionIdentity::from_digest([2; 32]);
        let reference = BoundedResourceRef {
            identity,
            content_profile: kind_id("text/json-utf8@1"),
            access_class: JSON_SNAPSHOT_ACCESS_CLASS.into(),
            extent: ResourceExtent {
                bytes: bytes as u64,
                items: Some(1),
            },
            lifetime: ResourceLifetime {
                version,
                expires_at: None,
            },
        };
        let content = ResourceContentRequirement {
            identity,
            version,
            content_profile: reference.content_profile.clone(),
            maximum_bytes: 4096,
            maximum_items: 1,
            retention: ResourceRetention::ExternalDurable,
            sharing: ResourceSharing::SingleWriterPublished,
            access: ResourceAccessMode::WriteCandidatePublish,
            generation_slots: 1,
            reader_leases: 1,
            publication_slots: 1,
            sensitive: true,
        };
        Self {
            host,
            boot,
            plan,
            play,
            contract,
            reference,
            content,
        }
    }
    fn offer(&self) -> Result<CapabilityOffer, String> {
        offer(
            self.content.clone(),
            &self.reference,
            self.context(),
            &self.contract,
            2,
        )
    }
}

#[test]
fn recording_offer_keeps_typed_meaning_and_funds_its_own_backing() {
    fn assert_send<T: Send>() {}
    assert_send::<RecordingSnapshotBack>();
    let selected = Selected::prepare();
    let actual = selected.offer().unwrap();
    let kind = conduit_semantic_catalog::environment_recording_publish_kind().unwrap();
    let generic = json_snapshot_offer(selected.content.clone()).unwrap();
    assert_eq!(actual.kind_id, kind.kind_id);
    assert_eq!(actual.semantic_contract, kind.semantic_contract());
    assert_eq!(actual.inputs, kind.inputs);
    assert_eq!(actual.outputs, kind.outputs);
    assert_ne!(actual.kind_id, generic.kind_id);
    assert_ne!(
        actual.implementation.implementation_id,
        generic.implementation.implementation_id
    );
    assert_eq!(actual.host_calls.len(), 1);
    assert_eq!(
        actual.host_calls[0].target_kind.as_ref(),
        Some(&actual.kind_id)
    );
    assert_eq!(actual.authority_requirements.len(), 1);
    assert_eq!(
        actual.authority_requirements[0].subject_kind,
        actual.kind_id
    );
    let memory = actual
        .resource_requirements
        .iter()
        .find(|r| r.class_id.as_str() == RUNTIME_MEMORY_RESOURCE_CLASS)
        .unwrap();
    let minimum =
        RecordingSnapshotBack::preparation_backing_bound(&selected.contract, &selected.reference)
            .unwrap();
    assert!(memory.units as usize >= JSON_SNAPSHOT_PREPARATION_BYTES as usize + minimum);
    let (back, observer) = RecordingSnapshotBack::prepare(
        selected.context(),
        &selected.contract,
        2,
        &selected.reference,
    )
    .unwrap();
    assert_eq!(
        observer.encoded_reference(),
        selected.reference.encode().unwrap()
    );
    assert!(back.retained_backing_bytes().unwrap() <= minimum);
    assert_eq!(
        actual
            .resource_requirements
            .iter()
            .filter(|r| { r.class_id.as_str() == RUNTIME_MEMORY_RESOURCE_CLASS })
            .count(),
        1
    );
}

#[test]
fn foreign_or_unfundable_recording_generations_refuse_before_offer() {
    let mut selected = Selected::prepare();
    selected.reference.identity = ResourceSemanticIdentity::from_digest([3; 32]);
    assert!(selected.offer().is_err());
    selected = Selected::prepare();
    selected.reference.access_class = "resource/other@1".into();
    assert!(selected.offer().is_err());
    selected = Selected::prepare();
    selected.reference.extent.bytes += 1;
    assert!(selected.offer().is_err());
    selected = Selected::prepare();
    selected.reference.lifetime.expires_at = Some(conduit_core::TemporalInstant {
        ticks: 1,
        scale: conduit_core::TemporalScale::Milliseconds,
        clock_basis: "test/clock".into(),
        resolution_ticks: 1,
        uncertainty_ticks: 0,
    });
    assert!(selected.offer().is_err());
    selected = Selected::prepare();
    selected.content.access = ResourceAccessMode::ReadPublished;
    selected.content.publication_slots = 0;
    assert!(selected.offer().is_err());
    selected = Selected::prepare();
    assert!(offer(
        selected.content.clone(),
        &selected.reference,
        selected.context(),
        &selected.contract,
        0
    )
    .is_err());
    assert!(offer(
        selected.content.clone(),
        &selected.reference,
        selected.context(),
        &selected.contract,
        65
    )
    .is_err());
}

#[test]
fn retained_producer_selection_refuses_invalid_identity_and_sample_bounds() {
    let make = |host: &str, samples| {
        RecordingSelection::new(
            host.into(),
            "boot/producer".into(),
            "plan/producer".into(),
            "play/producer".into(),
            ObservationContract::prepare().unwrap(),
            samples,
        )
    };
    assert!(make("", 1).is_err());
    assert!(make(&"h".repeat(129), 1).is_err());
    assert!(make("host/producer", 0).is_err());
    assert!(make("host/producer", 65).is_err());
    let retained = make("host/producer", 64).unwrap();
    assert_eq!(retained.context().host.as_str(), "host/producer");
    assert_eq!(retained.samples(), 64);
    assert!(
        retained.retained_backing_bytes().unwrap() > core::mem::size_of::<RecordingSelection>()
    );
}

#[test]
fn generation_preflight_checks_original_plan_and_selected_cardinality() {
    use conduit_dht11_observation::recording::RecordingDisposition;
    let selected = Selected::prepare();
    let record = |plan| {
        let mut snapshot = PreparedRecordingSnapshot::prepare(
            RecordingContext {
                plan,
                ..selected.context()
            },
            &selected.contract,
            2,
            &selected.reference,
        )
        .unwrap();
        for sequence in 1..=2 {
            snapshot
                .append(
                    sequence,
                    sequence,
                    RecordingDisposition::CaptureTimeout,
                    None,
                )
                .unwrap();
        }
        snapshot.seal().unwrap().to_owned()
    };
    let select = |samples| {
        RecordingSelection::new(
            selected.host.clone(),
            selected.boot.clone(),
            selected.plan.clone(),
            selected.play.clone(),
            ObservationContract::prepare().unwrap(),
            samples,
        )
        .unwrap()
    };
    let admitted = select(2);
    assert!(admitted
        .validate_generation(record(&selected.plan).as_bytes())
        .is_ok());
    let foreign_plan = "plan/foreignx".into();
    assert!(admitted
        .validate_generation(record(&foreign_plan).as_bytes())
        .is_err());
    assert!(select(1)
        .validate_generation(record(&selected.plan).as_bytes())
        .is_err());
}
