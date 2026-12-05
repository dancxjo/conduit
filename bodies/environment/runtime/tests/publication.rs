#[path = "../../../../architecture/plot/tests/common/allocation_probe.rs"]
mod allocation_probe;
#[global_allocator]
static ALLOCATOR: allocation_probe::Allocator = allocation_probe::Allocator;
use conduit_core::{
    self as c, StructuredInfoType as Type, StructuredInfoTypeShape as Shape,
    StructuredInfoValue as Value,
};
use conduit_environment_runtime::publication::{
    PublicationBack, PublicationChannel as Channel, PublicationContract, PublicationSequence,
};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    Failure, FailureCode, PortId, ValueRef,
};
fn value(ty: &Type) -> Value {
    coordinates(ty, 20, 50)
}
fn coordinates(ty: &Type, temperature: i64, humidity: i64) -> Value {
    match ty.shape() {
        Shape::Leaf(kind) => {
            let bytes = match kind.as_str() {
                c::TEMPERATURE_INFO_ID => c::Quantity::new(temperature, c::Unit::Celsius)
                    .encode()
                    .to_vec(),
                c::RATIO_INFO_ID => c::Quantity::new(humidity, c::Unit::Percent)
                    .encode()
                    .to_vec(),
                c::EMPTY_INFO_ID => vec![],
                _ => vec![0],
            };
            Value::leaf(ty.clone(), bytes).unwrap()
        }
        Shape::Collection { element, length } => Value::collection(
            ty.clone(),
            (0..length)
                .map(|_| coordinates(element, temperature, humidity))
                .collect(),
        )
        .unwrap(),
        Shape::Record { fields, .. } => Value::record(
            ty.clone(),
            fields
                .iter()
                .map(|field| {
                    c::StructuredFieldValue::new(
                        field.name(),
                        coordinates(field.value_type(), temperature, humidity),
                    )
                    .unwrap()
                })
                .collect(),
        )
        .unwrap(),
        Shape::Variant { cases, .. } => Value::variant(
            ty.clone(),
            cases[0].tag(),
            coordinates(cases[0].payload_type(), temperature, humidity),
        )
        .unwrap(),
        _ => panic!("publication profile"),
    }
}
fn step(back: &mut PublicationBack, bytes: &[u8], declared: u32, fuel: u16) -> (StepOutcome, bool) {
    let reference = ValueRef {
        slot: 0,
        generation: 1,
        byte_len: declared,
    };
    let mut io = StepIo::test_frame([Some(reference)], [false], [None], None, fuel);
    let outcome = back.step(&mut io, &StepInputBytes::test_frame([Some(bytes)], None));
    (outcome, io.test_consumed(PortId(0)))
}
fn commit(back: &mut PublicationBack) {
    <PublicationBack as StepBack<1>>::step_committed(back);
}

#[test]
fn empty_publication_channels_prepare_within_one_kib() {
    for channel in [Channel::ProviderFailure, Channel::GeometryRefusal] {
        let contract = PublicationContract::prepare(channel).unwrap();
        let order = PublicationSequence::prepare(1);
        let (mut back, memory) =
            allocation_probe::observe(|| PublicationBack::prepare(&contract, 1, order).unwrap());
        assert!(memory.peak_bytes < 1024, "{channel:?}: {memory:?}");
        let bytes = value(contract.value_type()).canonical_bytes().unwrap();
        assert_eq!(
            step(&mut back, &bytes, bytes.len() as u32, 8).0,
            StepOutcome::Progress
        );
        assert!(back.snapshot().is_none());
        commit(&mut back);
        assert_eq!(back.snapshot().unwrap().canonical, bytes);
    }
}

#[test]
fn publication_storage_preserves_the_full_quantity_coordinate_width() {
    let contract = PublicationContract::prepare(Channel::Reading).unwrap();
    let values: Vec<_> = [(i64::MIN, i64::MIN), (i64::MAX, i64::MAX), (0, 100)]
        .into_iter()
        .map(|(temperature, humidity)| {
            coordinates(contract.value_type(), temperature, humidity)
                .canonical_bytes()
                .unwrap()
        })
        .collect();
    let mut back = PublicationBack::prepare(&contract, 3, PublicationSequence::prepare(3)).unwrap();
    let ((), memory) = allocation_probe::observe(|| {
        for bytes in &values {
            assert_eq!(
                step(&mut back, bytes, bytes.len() as u32, 8).0,
                StepOutcome::Progress
            );
            commit(&mut back);
            assert_eq!(back.snapshot().unwrap().canonical, bytes);
        }
    });
    assert_eq!((memory.allocations, memory.reallocations), (0, 0));
}
#[test]
fn publication_is_invisible_until_commit_and_uses_no_play_allocation() {
    for channel in Channel::ALL {
        let contract = PublicationContract::prepare(channel).unwrap();
        let bytes = value(contract.value_type()).canonical_bytes().unwrap();
        let mut back =
            PublicationBack::prepare(&contract, 2, PublicationSequence::prepare(2)).unwrap();
        assert!(back.snapshot().is_none());
        let ((), allocation) = allocation_probe::observe(|| {
            for sequence in 1..=2 {
                assert_eq!(
                    step(&mut back, &bytes, bytes.len() as u32, 8),
                    (StepOutcome::Progress, true)
                );
                assert_eq!(
                    back.snapshot().map(|s| s.sequence),
                    (sequence > 1).then_some(sequence - 1)
                );
                commit(&mut back);
                let snapshot = back.snapshot().unwrap();
                assert_eq!(snapshot.sequence, sequence);
                assert_eq!(snapshot.channel, channel);
                assert_eq!(snapshot.canonical, bytes);
                commit(&mut back);
                assert_eq!(back.snapshot().unwrap().sequence, sequence);
            }
            assert_eq!(
                step(&mut back, &bytes, bytes.len() as u32, 8),
                (
                    StepOutcome::Fail(Failure {
                        code: FailureCode::InvalidInput,
                        detail: 2
                    }),
                    false
                )
            );
            assert_eq!(back.snapshot().unwrap().sequence, 2);
            let mut closed = StepIo::test_frame([None], [true], [None], None, 8);
            assert_eq!(
                back.step(&mut closed, &StepInputBytes::test_frame([None], None)),
                StepOutcome::Complete
            );
            assert!(closed.test_consumed_closed(PortId(0)));
        });
        assert_eq!((allocation.allocations, allocation.reallocations), (0, 0));
    }
}
#[test]
fn malformed_wrong_typed_and_cancelled_publications_never_replace_current_state() {
    let contract = PublicationContract::prepare(Channel::Reading).unwrap();
    let bytes = value(contract.value_type()).canonical_bytes().unwrap();
    let wrong = value(
        PublicationContract::prepare(Channel::ProviderFailure)
            .unwrap()
            .value_type(),
    )
    .canonical_bytes()
    .unwrap();
    let mut back = PublicationBack::prepare(&contract, 4, PublicationSequence::prepare(4)).unwrap();
    for (input, declared) in [
        (&bytes[..bytes.len() - 1], (bytes.len() - 1) as u32),
        (wrong.as_slice(), wrong.len() as u32),
        (bytes.as_slice(), 1),
    ] {
        assert_eq!(
            step(&mut back, input, declared, 8),
            (
                StepOutcome::Fail(Failure {
                    code: FailureCode::InvalidInput,
                    detail: 4
                }),
                false
            )
        );
        commit(&mut back);
        assert!(back.snapshot().is_none());
    }
    assert_eq!(
        step(&mut back, &bytes, bytes.len() as u32, 0),
        (
            StepOutcome::Fail(Failure {
                code: FailureCode::InvalidLifecycle,
                detail: 2
            }),
            false
        )
    );
    assert_eq!(
        step(&mut back, &bytes, bytes.len() as u32, 8),
        (StepOutcome::Progress, true)
    );
    <PublicationBack as StepBack<1>>::cancel(&mut back);
    commit(&mut back);
    assert!(back.snapshot().is_none());
    assert_eq!(
        step(&mut back, &bytes, bytes.len() as u32, 8),
        (
            StepOutcome::Fail(Failure {
                code: FailureCode::Cancelled,
                detail: 1
            }),
            false
        )
    );
}
#[test]
fn zero_event_admission_refuses_values_but_still_closes_normally() {
    let contract = PublicationContract::prepare(Channel::ProviderFailure).unwrap();
    let bytes = value(contract.value_type()).canonical_bytes().unwrap();
    let mut back = PublicationBack::prepare(&contract, 0, PublicationSequence::prepare(0)).unwrap();
    assert_eq!(
        step(&mut back, &bytes, bytes.len() as u32, 8),
        (
            StepOutcome::Fail(Failure {
                code: FailureCode::InvalidInput,
                detail: 2
            }),
            false
        )
    );
    assert!(back.snapshot().is_none());
    let mut closed = StepIo::test_frame([None], [true], [None], None, 8);
    assert_eq!(
        back.step(&mut closed, &StepInputBytes::test_frame([None], None)),
        StepOutcome::Complete
    );
}

#[test]
fn all_outcomes_share_commit_order_and_cancelled_reservations_return_capacity() {
    let order = PublicationSequence::prepare(4);
    let contracts = Channel::ALL.map(|channel| PublicationContract::prepare(channel).unwrap());
    let bytes = contracts
        .each_ref()
        .map(|contract| value(contract.value_type()).canonical_bytes().unwrap());
    let mut backs = contracts
        .each_ref()
        .map(|contract| PublicationBack::prepare(contract, 4, order.clone()).unwrap());
    // Stage in one order, commit in another: the committed order is authoritative.
    let ((), allocation) = allocation_probe::observe(|| {
        for i in 0..4 {
            assert_eq!(
                step(&mut backs[i], &bytes[i], bytes[i].len() as u32, 8),
                (StepOutcome::Progress, true)
            );
        }
        assert_eq!(order.committed(), 0);
        for (sequence, i) in [2, 0, 3, 1].into_iter().enumerate() {
            commit(&mut backs[i]);
            assert_eq!(backs[i].snapshot().unwrap().sequence, sequence as u64 + 1);
        }
        assert_eq!(order.committed(), 4);
        assert_eq!(
            step(&mut backs[0], &bytes[0], bytes[0].len() as u32, 8),
            (
                StepOutcome::Fail(Failure {
                    code: FailureCode::InvalidInput,
                    detail: 5
                }),
                false
            )
        );
        commit(&mut backs[0]);
        assert_eq!(order.committed(), 4);
    });
    assert_eq!((allocation.allocations, allocation.reallocations), (0, 0));

    let order = PublicationSequence::prepare(1);
    let mut abandoned = PublicationBack::prepare(&contracts[0], 1, order.clone()).unwrap();
    let mut retained = PublicationBack::prepare(&contracts[1], 1, order.clone()).unwrap();
    assert_eq!(
        step(&mut abandoned, &bytes[0], bytes[0].len() as u32, 8).0,
        StepOutcome::Progress
    );
    assert!(matches!(
        step(&mut retained, &bytes[1], bytes[1].len() as u32, 8).0,
        StepOutcome::Fail(_)
    ));
    <PublicationBack as StepBack<1>>::cancel(&mut abandoned);
    commit(&mut abandoned);
    assert_eq!(order.committed(), 0);
    assert_eq!(
        step(&mut retained, &bytes[1], bytes[1].len() as u32, 8).0,
        StepOutcome::Progress
    );
    // Drop of a staged Back must also release its reservation.
    drop(retained);
    let mut replacement = PublicationBack::prepare(&contracts[2], 1, order.clone()).unwrap();
    assert_eq!(
        step(&mut replacement, &bytes[2], bytes[2].len() as u32, 8).0,
        StepOutcome::Progress
    );
    commit(&mut replacement);
    assert_eq!(replacement.snapshot().unwrap().sequence, 1);
}

#[test]
fn malformed_primitive_leaf_cannot_replace_a_committed_observation() {
    let contract = PublicationContract::prepare(Channel::Reading).unwrap();
    let bytes = value(contract.value_type()).canonical_bytes().unwrap();
    let quantity = c::Quantity::new(20, c::Unit::Celsius).encode();
    let offset = bytes
        .windows(quantity.len())
        .position(|part| part == quantity)
        .unwrap();
    let mut malformed = bytes.clone();
    malformed[offset] = 255; // Unsupported Quantity encoding version, same Type and extent.
    let validator = c::PreparedStructuredValueValidator::new(
        contract.value_type(),
        Channel::Reading.maximum_bytes(),
    )
    .unwrap();
    assert!(validator.validate(&malformed).is_err());
    let order = PublicationSequence::prepare(2);
    let mut back = PublicationBack::prepare(&contract, 2, order.clone()).unwrap();
    assert_eq!(
        step(&mut back, &bytes, bytes.len() as u32, 8).0,
        StepOutcome::Progress
    );
    commit(&mut back);
    let ((), memory) = allocation_probe::observe(|| {
        assert_eq!(
            step(&mut back, &malformed, malformed.len() as u32, 8),
            (
                StepOutcome::Fail(Failure {
                    code: FailureCode::InvalidInput,
                    detail: 4
                }),
                false,
            )
        );
        commit(&mut back);
        assert_eq!(back.snapshot().unwrap().canonical, bytes);
        assert_eq!(order.committed(), 1);
    });
    assert_eq!((memory.allocations, memory.reallocations), (0, 0));
}

#[cfg(feature = "recording")]
#[test]
fn acquired_publication_records_its_measured_time_and_exact_quantities() {
    use conduit_dht11_observation::{
        recording::{
            PreparedRecordingReader, PreparedRecordingSnapshot, RecordingContext,
            RecordingDisposition,
        },
        ObservationContract,
    };
    let host = "recording-host".into();
    let boot = "recording-boot".into();
    let plan = "recording-plan".into();
    let play = "recording-play".into();
    let context = || RecordingContext {
        host: &host,
        boot: &boot,
        plan: &plan,
        play: &play,
    };
    let contract = ObservationContract::prepare().unwrap();
    let extent = PreparedRecordingSnapshot::content_bytes(context(), &contract, 2).unwrap();
    let reference = c::BoundedResourceRef {
        identity: c::ResourceSemanticIdentity::from_digest([3; 32]),
        content_profile: "text/json-utf8@1".into(),
        access_class: "resource/snapshot@1".into(),
        extent: c::ResourceExtent {
            bytes: extent as u64,
            items: Some(1),
        },
        lifetime: c::ResourceLifetime {
            version: c::ResourceVersionIdentity::from_digest([4; 32]),
            expires_at: None,
        },
    };
    let mut recording =
        PreparedRecordingSnapshot::prepare(context(), &contract, 2, &reference).unwrap();
    let channel = PublicationContract::prepare(Channel::Reading).unwrap();
    let content = value(channel.value_type()).canonical_bytes().unwrap();
    let order = PublicationSequence::prepare(3);
    let mut back = PublicationBack::prepare(&channel, 1, order.clone()).unwrap();
    assert_eq!(
        step(&mut back, &content, content.len() as u32, 8).0,
        StepOutcome::Progress
    );
    commit(&mut back);
    let mut scratch = [0; 4096];
    let unrelated = PublicationContract::prepare(Channel::ProviderFailure).unwrap();
    let unrelated = value(unrelated.value_type()).canonical_bytes().unwrap();
    assert_eq!(
        recording.append_observation_result(1, 137, &unrelated, &mut scratch),
        Err(
            conduit_dht11_observation::recording::ObservationRecordingRefusal::Result(
                c::StructuredInfoRefusal::WrongType,
            )
        )
    );
    let (result, memory) = allocation_probe::observe(|| {
        back.snapshot()
            .unwrap()
            .append_acquired(137, &mut recording, &mut scratch)
    });
    result.unwrap();
    assert_eq!(memory.allocations, 0);
    let empty = |channel| {
        let contract = PublicationContract::prepare(channel).unwrap();
        let content = value(contract.value_type()).canonical_bytes().unwrap();
        let mut back = PublicationBack::prepare(&contract, 1, order.clone()).unwrap();
        assert_eq!(
            step(&mut back, &content, content.len() as u32, 8).0,
            StepOutcome::Progress
        );
        commit(&mut back);
        back
    };
    let geometry = empty(Channel::GeometryRefusal);
    assert_eq!(
        geometry
            .snapshot()
            .unwrap()
            .append_acquired(143, &mut recording, &mut scratch),
        Err(conduit_environment_runtime::publication::PublicationRecordingRefusal::NoAcquisition)
    );
    let failure = empty(Channel::ProviderFailure);
    let (result, memory) = allocation_probe::observe(|| {
        failure
            .snapshot()
            .unwrap()
            .append_acquired(189, &mut recording, &mut scratch)
    });
    result.unwrap();
    assert_eq!((memory.allocations, memory.reallocations), (0, 0));
    let mut reader = PreparedRecordingReader::prepare(context(), &contract).unwrap();
    reader.read(recording.seal().unwrap()).unwrap();
    let recorded = reader.sample(0).unwrap();
    assert_eq!((recorded.sequence, recorded.sampled_at_boot_ms), (1, 137));
    assert_eq!(recorded.disposition, RecordingDisposition::Available);
    let observation =
        c::validate_canonical_structured_value(recorded.observation.unwrap()).unwrap();
    let temperature = observation.record_field("temperature").unwrap().unwrap();
    let humidity = observation.record_field("humidity").unwrap().unwrap();
    assert_eq!(
        c::Quantity::decode(&temperature.value_node()[5..]).unwrap(),
        c::Quantity::new(20, c::Unit::Celsius)
    );
    assert_eq!(
        c::Quantity::decode(&humidity.value_node()[5..]).unwrap(),
        c::Quantity::new(50, c::Unit::Percent)
    );
    let failed = reader.sample(1).unwrap();
    assert_eq!((failed.sequence, failed.sampled_at_boot_ms), (3, 189));
    assert_eq!(failed.gap_before, Some((2, 2)));
    assert_eq!(failed.disposition, RecordingDisposition::ProviderFailed);
    assert!(failed.observation.is_none());
}
