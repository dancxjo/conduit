//! A pinned Expand graph produces more F32 bytes than one inline tensor.
use super::*;
use conduit_data::{tensor_content_digest, TensorBacking};

#[test]
#[ignore = "requires an installed ORT CPU library"]
fn large_expand_crosses_the_native_worker_and_commits_distinct_generations() {
    let source = include_str!("../fixtures/model-expand-f32.conduit");
    use conduit_std_host::hosted_model_work::ModelOutputReadRefusal;
    let mut reader = None;
    let mut unrelated = None;
    let (mut host, plan) = common::host_plan(source, |signature| {
        let model = || {
            fixture::imported(
                signature.clone(),
                include_bytes!("../fixtures/model-expand-f32.onnx"),
                "model/scalar-expand@1",
                "scalar-expand",
                "tensor/f32@1",
                &[("scalar", "x", "y")],
            )
        };
        use conduit_std_host::{
            hosted_native_model::NativeModelPrepareRefusal,
            native_model_backing::NativeBackingRefusal,
        };
        let profile = fixture::profile();
        let retained = 118_784 * u64::from(profile.maximum_calls);
        assert!(matches!(
            prepare_native_model(model(), fixture::worker(), fixture::profile(), fixture::grant()),
            Err(NativeModelPrepareRefusal::Native(NativeBackingRefusal::InsufficientBacking { private_required, .. })) if private_required >= retained
        ));
        let prepare = || {
            let mut exact = fixture::profile();
            exact.maximum_calls = 2;
            prepare_native_model(model(), fixture::worker(), exact, fixture::grant()).unwrap()
        };
        let prior = prepare();
        unrelated = prior.output_reader("scalar");
        drop(prior);
        let prepared = prepare();
        assert!(prepared.output_reader("other").is_none());
        reader = prepared.output_reader("scalar");
        Box::new(prepared)
    });
    let reader = reader.unwrap();
    let unrelated = unrelated.unwrap();
    assert_eq!(
        reader.read(&conduit_std_host::StdHost::new(), &[]),
        Err(ModelOutputReadRefusal::Unavailable)
    );
    let mut first: Option<(Vec<u8>, Vec<u8>)> = None;
    let mut prior = None;
    for value in [0.25f32, -1.5] {
        let inputs = [ExternalForeInput {
            front_port_id: "inputs".into(),
            track: ConnectionTrack::Payload,
            bytes: fixture::scalar(value.to_bits()).encode().unwrap(),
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
        let report = result.unwrap();
        assert_eq!((probe.phases, probe.calls, probe.bytes), (2, 0, 0));
        assert_eq!(sink.calls, 1);
        assert!(matches!(
            report.observations.last().map(|e| &e.kind),
            Some(ObservationKind::PlanTerminal {
                disposition: TerminalDisposition::Completed
            })
        ));
        let output = NamedTensorBundle::decode(&sink.bytes[..sink.length]).unwrap();
        let tensor = &output.get()[0].value;
        let TensorBacking::Resource(reference) = &tensor.backing else {
            panic!("expected generation")
        };
        assert_eq!(tensor.dimensions.as_slice(), &[29_696]);
        assert_eq!(reference.extent.items, Some(29_696));
        assert_eq!(reference.extent.bytes, 118_784);
        let expected = value.to_le_bytes().repeat(29_696);
        assert_eq!(tensor.content_digest, tensor_content_digest(&expected));
        let encoded = reference.encode().unwrap();
        let mut unpublished = reference.clone();
        unpublished.lifetime.version = conduit_core::ResourceVersionIdentity::from_digest([99; 32]);
        assert!(matches!(
            reader.read(&host, &unpublished.encode().unwrap()),
            Err(ModelOutputReadRefusal::Generation(
                conduit_data::DataGenerationRefusal::GenerationNotRetained
            ))
        ));
        let (read, calls, bytes) = allocation::measure(|| reader.read(&host, &encoded));
        assert_eq!((calls, bytes), (0, 0));
        assert_eq!(read.unwrap(), expected);
        assert_eq!(
            unrelated.read(&host, &encoded),
            Err(ModelOutputReadRefusal::WrongResidence)
        );
        assert!(matches!(
            reader.read(&host, &encoded[1..]),
            Err(ModelOutputReadRefusal::Generation(_))
        ));
        if let Some((older, original)) = &first {
            assert_eq!(reader.read(&host, older).unwrap(), original);
        } else {
            first = Some((encoded, expected));
        }
        assert_ne!(prior, Some(reference.lifetime.version));
        prior = Some(reference.lifetime.version);
        println!(
            "native expand bytes={} descriptor={} parent_allocations={}",
            reference.extent.bytes, sink.length, probe.calls
        );
    }
    let inputs = [ExternalForeInput {
        front_port_id: "inputs".into(),
        track: ConnectionTrack::Payload,
        bytes: fixture::scalar(1.0f32.to_bits()).encode().unwrap(),
    }];
    let mut sink = allocation::Sink::new();
    let result = host.run_external_plot_to(
        plan.fragments[0].clone(),
        &inputs,
        &mut sink,
        &mut Vec::new(),
        &mut allocation::Probe::default(),
    );
    allocation::stop();
    assert_eq!(sink.calls, 0);
    let error = result.expect_err("third call exceeds the admitted budget");
    assert!(
        error.contains("code: HostCallDenied, detail: 82"),
        "{error}"
    );
}
