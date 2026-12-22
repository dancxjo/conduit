//! An exact frozen generation supplies the native input, with no ambient lookup.
use super::*;
use conduit_core::BoundedResourceRef;
use conduit_data::{
    DataGenerationNamespace, PreparedTensorGenerationStore, TensorBacking, TensorElement,
};
use std::sync::Arc;

#[test]
#[ignore = "requires an installed ORT CPU library"]
fn exact_generation_reaches_ort_and_same_content_other_version_is_refused() {
    let bits = (-1.25f32).to_bits();
    let bytes = bits.to_le_bytes();
    let mut store = PreparedTensorGenerationStore::new(
        DataGenerationNamespace::new("test/native-input").unwrap(),
        TensorElement::F32,
        2,
        4,
        8,
    )
    .unwrap();
    let selected = store.stage(&bytes).unwrap().publish().to_vec();
    let other = store.stage(&bytes).unwrap().publish().to_vec();
    assert_ne!(selected, other);
    let owner = Arc::new(store);
    for (bind, reference, accepted) in [
        (true, &selected, true),
        (true, &other, false),
        (false, &selected, false),
    ] {
        let (mut host, plan) = common::host_plan(fixture::SOURCE, |signature| {
            let prepared = prepare_native_model(
                fixture::model(signature),
                fixture::worker(),
                fixture::profile(),
                fixture::grant(),
            )
            .unwrap();
            if bind {
                Box::new(
                    prepared
                        .with_input_generation("scalar", owner.clone(), &selected)
                        .unwrap(),
                )
            } else {
                Box::new(prepared)
            }
        });
        let mut scalar = fixture::scalar(bits).get()[0].clone();
        scalar.value.backing =
            TensorBacking::Resource(BoundedResourceRef::decode(reference).unwrap());
        let inputs = [ExternalForeInput {
            front_port_id: "inputs".into(),
            track: ConnectionTrack::Payload,
            bytes: NamedTensorBundle::from_values(vec![scalar])
                .unwrap()
                .encode()
                .unwrap(),
        }];
        let mut sink = allocation::Sink::new();
        let mut probe = allocation::Probe::default();
        let result = host.run_external_plot_to(
            plan.fragments[0].clone(),
            &inputs,
            &mut sink,
            &mut Vec::new(),
            &mut probe,
        );
        allocation::stop();
        if accepted {
            let report = result.unwrap();
            assert!(matches!(
                report.observations.last().map(|e| &e.kind),
                Some(ObservationKind::PlanTerminal {
                    disposition: TerminalDisposition::Completed
                })
            ));
            assert_eq!((probe.phases, probe.calls, probe.bytes), (2, 0, 0));
            assert_eq!(sink.calls, 1);
            assert_eq!(
                &sink.bytes[..sink.length],
                fixture::scalar(bits).encode().unwrap()
            );
        } else {
            let error = result.expect_err("unbound generation must be refused");
            assert!(error.contains("HostCallDenied"), "{error}");
            assert_eq!(sink.calls, 0);
        }
        drop(host);
        assert_eq!(Arc::strong_count(&owner), 1);
    }
}
