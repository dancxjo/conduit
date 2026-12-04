//! Exact recording specialization of the existing selected JSON file effect.
use super::*;
use conduit_dht11_observation::{recording::RecordingContext, ObservationContract};

impl<'a> PreparedJsonSnapshot<'a> {
    /// The caller retains independently selected producer provenance and the
    /// original directory authority. This prepares no recording Back or ACK.
    #[allow(dead_code)] // Called by the recording-specific Body realization.
    pub(crate) fn prepare_recording(
        selection: &'a SelectedJsonSnapshotResidence,
        placement: &PlannedGear,
        expected_base: &str,
        producer: RecordingContext<'_>,
        contract: &ObservationContract,
        samples: usize,
    ) -> Result<Self, JsonSnapshotFileRefusal> {
        let content = placement
            .resources
            .iter()
            .find(|binding| binding.class_id.as_str() == JSON_SNAPSHOT_ACCESS_CLASS)
            .and_then(|binding| binding.content.as_ref())
            .ok_or(JsonSnapshotFileRefusal::InvalidBinding)?;
        let offer = crate::json_snapshot_selection::recording::offer(
            content.contract.clone(),
            &selection.reference,
            producer,
            contract,
            samples,
        )
        .map_err(|_| JsonSnapshotFileRefusal::InvalidBinding)?;
        Self::prepare_with_offer(selection, placement, expected_base, Some(&offer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_core::*;
    use conduit_dht11_observation::recording::{PreparedRecordingSnapshot, RecordingDisposition};
    use std::fs::File;

    #[test]
    fn file_effect_requires_exact_recording_offer_and_original_authority() {
        let root = tempfile::tempdir().unwrap();
        let producer_host = HostId::from("host/producer");
        let producer_boot = BootId::from("boot/producer");
        let plan = PlanId::from("plan/producer");
        let play = ActivePlayId::from("play/producer");
        let context = || RecordingContext {
            host: &producer_host,
            boot: &producer_boot,
            plan: &plan,
            play: &play,
        };
        let contract = ObservationContract::prepare().unwrap();
        let extent = PreparedRecordingSnapshot::content_bytes(context(), &contract, 1).unwrap();
        let reference = BoundedResourceRef {
            identity: ResourceSemanticIdentity::from_digest([1; 32]),
            content_profile: kind_id("text/json-utf8@1"),
            access_class: JSON_SNAPSHOT_ACCESS_CLASS.into(),
            extent: ResourceExtent {
                bytes: extent as u64,
                items: Some(1),
            },
            lifetime: ResourceLifetime {
                version: ResourceVersionIdentity::from_digest([2; 32]),
                expires_at: None,
            },
        };
        let content = ResourceContentRequirement {
            identity: reference.identity,
            version: reference.lifetime.version,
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
        let offer = crate::json_snapshot_selection::recording::offer(
            content.clone(),
            &reference,
            context(),
            &contract,
            1,
        )
        .unwrap();
        let host = HostId::from("host/owner");
        let boot = BootId::from("boot/owner");
        let authority = AuthorityBinding {
            grant_id: "grant/selected".into(),
            contract_id: JSON_SNAPSHOT_AUTHORITY.into(),
            host_call_contract_id: offer.host_calls[0].contract_id.clone(),
            subject_kind: offer.kind_id.clone(),
            host_id: host.clone(),
            boot_id: boot.clone(),
            capability_id: offer.capability_id.clone(),
        };
        let original = AuthorityGrant {
            grant_id: authority.grant_id.clone(),
            contract_id: authority.contract_id.clone(),
            host_call_contract_id: authority.host_call_contract_id.clone(),
            subject_kind: authority.subject_kind.clone(),
            host_id: host.clone(),
            boot_id: boot.clone(),
            capability_id: authority.capability_id.clone(),
        };
        let local = ResourceReferenceBinding {
            identity: reference.identity,
            version: reference.lifetime.version,
            content_profile: reference.content_profile.clone(),
            access_class: reference.access_class.clone(),
            handle: "fixture/selected-directory".into(),
            authority_contract: original.contract_id.clone(),
            authority_grant: original.grant_id.clone(),
            maximum_bytes: 4096,
            maximum_items: Some(1),
            availability: ResourceReferenceAvailability::Available,
        };
        let selection = SelectedJsonSnapshotResidence::prepare(
            File::open(root.path()).unwrap(),
            reference.clone(),
            original,
            local,
        )
        .unwrap();
        let memory = offer
            .resource_requirements
            .iter()
            .find(|r| r.class_id.as_str() == RUNTIME_MEMORY_RESOURCE_CLASS)
            .unwrap()
            .units;
        let encoded = reference.encode().unwrap();
        let hex: String = encoded.iter().map(|b| format!("{b:02x}")).collect();
        let placement = planned_gear_from_parts! {
            semantic_contract: offer.semantic_contract.clone(),
            placement_id: "publication".into(), gear_id: "publication".into(),
            kind_id: offer.kind_id.clone(), kind_contract_revision: offer.kind_contract_revision.clone(),
            execution_profile_id: offer.implementation.execution_profile_id.clone(),
            configuration: vec![ConfigurationEntry { key: "reference".into(), value: ConfigurationValue::Text(hex) }],
            host_id: host.clone(), boot_id: boot.clone(), offer_generation: OfferGeneration(1),
            capability_id: offer.capability_id.clone(), implementation_id: offer.implementation.implementation_id.clone(),
            artifact_id: offer.implementation.artifact_id.clone(), base: None, realization_characteristics: vec![], limits: offer.limits.clone(),
            inputs: offer.inputs.clone(), outputs: offer.outputs.clone(), terminal_transductions: vec![],
            host_calls: offer.host_calls.clone(),
            resources: vec![ResourceBinding { pool_id: "fixture/selected".into(), class_id: JSON_SNAPSHOT_ACCESS_CLASS.into(), units: 1,
                protected: None, compute: None, content: Some(ResourceContentOffer { contract: content, owner_host: host, owner_boot: boot,
                    base_id: JSON_SNAPSHOT_BASE.into(), residence_profile: kind_id(JSON_SNAPSHOT_RESIDENCE) }) },
                ResourceBinding { pool_id: "fixture/memory".into(), class_id: RUNTIME_MEMORY_RESOURCE_CLASS.into(), units: memory,
                    protected: None, compute: None, content: None }], authority: vec![authority], pool_references: vec![],
        };
        let prepare = |p: &PlannedGear| {
            PreparedJsonSnapshot::prepare_recording(
                &selection,
                p,
                JSON_SNAPSHOT_BASE,
                context(),
                &contract,
                1,
            )
        };
        assert!(PreparedJsonSnapshot::prepare(&selection, &placement).is_err());
        let mut changed = placement.clone();
        changed.resources[1].units -= 1;
        assert!(prepare(&changed).is_err());
        let mut changed = placement.clone();
        changed.authority[0].grant_id = "grant/foreign".into();
        assert!(prepare(&changed).is_err());
        assert!(PreparedJsonSnapshot::prepare_recording(
            &selection,
            &placement,
            JSON_SNAPSHOT_BASE,
            context(),
            &contract,
            2
        )
        .is_err());
        let mut snapshot =
            PreparedRecordingSnapshot::prepare(context(), &contract, 1, &reference).unwrap();
        snapshot
            .append(1, 12, RecordingDisposition::CaptureTimeout, None)
            .unwrap();
        let payload = snapshot.seal().unwrap().as_bytes();
        let mut foreign = payload.to_vec();
        let host_field = b"\"host\":\"";
        let offset = foreign
            .windows(host_field.len())
            .position(|part| part == host_field)
            .unwrap()
            + host_field.len();
        foreign[offset] = if foreign[offset] == b'6' { b'7' } else { b'6' };
        let (foreign_back, foreign_observer) =
            conduit_dht11_observation::recording_publication::RecordingSnapshotBack::prepare(
                context(),
                &contract,
                1,
                &reference,
            )
            .unwrap();
        super::kernel_test::publish(
            foreign_back,
            &foreign_observer,
            &foreign,
            &encoded,
            true,
            |_, _| panic!("foreign producer content reached the file Host Call"),
        );
        assert!(std::fs::read_dir(root.path()).unwrap().next().is_none());
        let retained_producer = crate::json_snapshot_selection::recording::RecordingSelection::new(
            producer_host.clone(),
            producer_boot.clone(),
            plan.clone(),
            play.clone(),
            ObservationContract::prepare().unwrap(),
            1,
        )
        .unwrap();
        assert!(
            retained_producer.retained_backing_bytes().unwrap()
                > core::mem::size_of_val(&retained_producer)
        );
        let mut identity = conduit_plan_lowering::lowering::KernelIdentityMap {
            plan_id: "plan/owner".into(),
            fragment_id: "fragment/owner".into(),
            placements: vec![(conduit_kernel::NodeId(1), placement.placement_id.clone())],
            ports: vec![],
            connections: vec![],
            remote_endpoints: vec![],
            fore_endpoints: vec![],
            host_calls: vec![],
            resources: vec![],
            resource_connections: vec![],
        };
        identity.placements.clear();
        assert!(crate::installed_std::prepare_recording_test(
            &identity,
            &placement,
            &selection,
            JSON_SNAPSHOT_BASE,
            &retained_producer,
        )
        .is_err());
        identity
            .placements
            .push((conduit_kernel::NodeId(1), placement.placement_id.clone()));
        let (mut effect, back, observer, retained) = crate::installed_std::prepare_recording_test(
            &identity,
            &placement,
            &selection,
            JSON_SNAPSHOT_BASE,
            &retained_producer,
        )
        .unwrap();
        assert!(retained > 0 && retained <= memory as usize);
        super::kernel_test::publish(
            back,
            &observer,
            payload,
            &encoded,
            false,
            |request, bytes| {
                let mut foreign_node = request;
                foreign_node.node = conduit_kernel::NodeId(9);
                assert!(effect.execute(foreign_node, bytes).is_err());
                let mut foreign_call = request;
                foreign_call.call = conduit_kernel::HostCallId(1);
                assert!(effect.execute(foreign_call, bytes).is_err());
                assert!(std::fs::read_dir(root.path()).unwrap().next().is_none());
                effect.execute(request, bytes).map(|output| output.to_vec())
            },
        );
        assert!(std::fs::read_dir(root.path()).unwrap().next().is_some());
    }
}

#[cfg(test)]
mod kernel_test;
