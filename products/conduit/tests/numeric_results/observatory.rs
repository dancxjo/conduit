//! Two responsibilities. The ordinary inspector is read-only. A separate
//! attached foreground acknowledges a real Mask projection of the same Face.
use super::*;
use conduit::numeric_inspection::SpectrumFace;
use conduit_face::{Face, FacePropertyValue, FaceRole, ManifestationLifecycle, MaskShow};
use conduit_std_host::{hosted_terminal_mask_host::receive_terminal_frame_and_ack, StdHost};
use sha2::{Digest, Sha256};
use std::{os::unix::net::UnixStream, time::Duration};

#[test]
fn one_retired_spectrum_is_reusable_and_one_show_is_specific_to_its_revision() {
    let dir = std::env::temp_dir().join(format!("conduit-observe-spectra-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let _guard = Directory(dir.clone());
    let source = include_str!("../../../../semantics/ai/examples/spectra.conduit");
    fs::write(dir.join("spectra.conduit"), source).unwrap();
    let run = |path: &str| {
        command(&dir, &["run", "spectra.conduit", "--report", path], true);
        fs::read(dir.join(path)).unwrap()
    };
    let bytes = run("retired.json");
    let report: ObservatorySnapshot = serde_json::from_slice(&bytes).unwrap();
    let before = report.clone();
    let view = SpectrumFace::prepare(&report).unwrap().unwrap();
    let inspected = command(&dir, &["inspect", "retired.json"], true);
    let again = command(&dir, &["inspect", "retired.json"], true);
    assert_eq!(inspected, again);
    assert_eq!(fs::read(dir.join("retired.json")).unwrap(), bytes);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    assert!(inspected.contains(&view.linear().lines.join("\n")));
    let steps = report.plays[0]
        .linux_steps
        .as_ref()
        .expect("measured Linux Steps");
    assert!(inspected.contains("origin=linux-thread-cpu"));
    assert!(inspected.contains("reserved_units="));
    assert!(inspected.contains("physical_overlap="));
    for sample in &steps.samples {
        let time = sample.time;
        assert!(inspected.contains(&format!(
            "tid={} cpu_ns={} queue_ns={} commit_wait_ns={}",
            time.tid,
            time.cpu_ns,
            time.start_ns - sample.queued_ns,
            time.committed_ns.unwrap() - time.end_ns
        )));
    }
    let mut legacy = report.clone();
    legacy.plays[0].linux_steps = None;
    let encoded = serde_json::to_string(&legacy).unwrap();
    assert!(!encoded.contains("linux_steps"));
    let legacy = serde_json::from_str(&encoded).unwrap();
    let old = SpectrumFace::prepare(&legacy).unwrap().unwrap();
    assert!(old
        .linear()
        .lines
        .join(" ")
        .contains("origin=missing physical_overlap=unavailable"));
    let face = view.face();
    face.validate().unwrap();
    let fragment = view.contribution();
    fragment.validate_bounds().unwrap();
    assert_eq!(fragment.properties, face.properties);
    assert_eq!(fragment.text, face.text);
    assert!(fragment.actions.is_empty() && face.actions.is_empty());
    let plan = &report.plans[0];
    let play = &report.plays[0];
    assert_eq!(
        plan.source_document_id,
        conduit_plot::canonical_source_document_id(source)
    );
    assert_ne!(
        plan.source_document_id,
        conduit_plot::canonical_source_document_id(&format!("{source} "))
    );
    assert_eq!(face.basis.plan_id.as_ref(), Some(&plan.plan_id));
    assert_eq!(
        face.basis.source_document_id.as_ref(),
        Some(&plan.source_document_id)
    );
    assert_eq!(
        face.basis.active_play_id.as_ref(),
        Some(&play.active_play_id)
    );
    assert_eq!(face.basis.sign_ids.len(), report.observations.len());
    for s in &report.observations {
        assert!(face.basis.sign_ids.contains(&s.sign_id));
    }
    let property = |id: &str, key: &str| {
        &face
            .properties
            .iter()
            .find(|p| p.subject == id && p.name == key)
            .unwrap()
            .value
    };
    for r in &plan.fragments[0].execution_regions {
        let storage = r.scheduling.worker_storage().unwrap();
        assert_eq!(
            *property(r.region_id.as_str(), "worker-bytes"),
            FacePropertyValue::Count(storage.binding.units.into())
        );
        assert_eq!(
            *property(r.region_id.as_str(), "lane-units"),
            FacePropertyValue::Count(r.lane_resource.units.into())
        );
    }
    let results: Vec<_> = face
        .subjects
        .iter()
        .filter(|s| s.role == FaceRole::Info)
        .collect();
    assert_eq!(results.len(), 2);
    for (i, result) in results.iter().enumerate() {
        let s = &report.observations[i];
        let ObservationKind::ValuePresented { label, value } = &s.kind else {
            panic!("missing presentation")
        };
        assert_eq!(label, &result.name);
        assert_eq!(
            *property(&result.identity, "encoded-sha256"),
            FacePropertyValue::Text(format!("{:x}", Sha256::digest(&value.encoded)))
        );
        assert_eq!(
            *property(&result.identity, "presentation-cord"),
            FacePropertyValue::Identity(s.connection_id.as_ref().unwrap().as_str().into())
        );
    }
    let linear = view.linear();
    for _ in 0..1000 {
        assert!(std::ptr::eq(view.snapshot(), &report));
        assert!(std::ptr::eq(view.contribution(), fragment));
        assert!(std::ptr::eq(view.face(), face));
        assert!(std::ptr::eq(view.linear(), linear));
    }
    assert_eq!(before, report);
    let (show, frame) = attached_terminal(face);
    assert!(frame.contains(play.boot_id.as_str()));
    assert_eq!(show.face_plan_id.as_ref(), Some(&plan.plan_id));
    assert_eq!(
        show.face_plot.as_ref().unwrap().source_document_id,
        plan.source_document_id
    );
    assert_ne!(show.show.active_play_id, play.active_play_id);
    assert_eq!(before, report);

    let second: ObservatorySnapshot = serde_json::from_slice(&run("second.json")).unwrap();
    let other = SpectrumFace::prepare(&second).unwrap().unwrap();
    assert_eq!(
        face.basis.source_document_id,
        other.face().basis.source_document_id
    );
    assert_ne!(second.plays[0].boot_id, play.boot_id);
    assert_ne!(face.identity, other.face().identity);
    assert!(show.validate(other.face()).is_err());
    changed_evidence(&report, &second);
    inspect_clock_skew(&dir, &report);
    changed_hidden_bin(&view, &show);
    if std::env::args().any(|s| s == "--nocapture") {
        println!(
            "OBSERVATORY_CAPTURE {}",
            serde_json::json!({"report":report,"show":show,"face":face,"frame":frame})
        );
    }
}

// A Sign ID identifies the emission, not a signature over its payload.
// Even consistent edits to both copies outside the preview invalidate a
// previously acknowledged Show. No new Play can be inferred from these edits.
fn changed_hidden_bin(view: &SpectrumFace<'_>, show: &MaskShow) {
    use conduit_ai::{
        fixed_numeric_catalog::fixed_numeric_type, fixed_numeric_codec::FixedF32VectorCodec,
    };
    let rows = conduit::numeric_inspection::completed(view.snapshot()).unwrap();
    let first = &rows[0];
    let mut bins = first.bins;
    bins[320] += 1.;
    let ty = fixed_numeric_type("NumericF32Vector322").unwrap();
    let mut codec = FixedF32VectorCodec::<322>::prepare(&ty).unwrap();
    let encoded = codec.encode(&bins).unwrap();
    let mut changed = view.snapshot().clone();
    for observation in &mut changed.observations {
        if observation.sign_id == first.face.sign_id || observation.sign_id == first.result.sign_id
        {
            match &mut observation.kind {
                ObservationKind::ValuePresented { value, .. }
                | ObservationKind::ValueAccepted { value } => {
                    value.encoded.copy_from_slice(encoded)
                }
                _ => unreachable!(),
            }
        }
    }
    let different = SpectrumFace::prepare(&changed).unwrap().unwrap();
    assert_eq!(view.face().basis, different.face().basis);
    assert_eq!(view.face().text, different.face().text);
    assert_ne!(view.face().identity, different.face().identity);
    assert!(show.validate(different.face()).is_err());
}

fn changed_evidence(report: &ObservatorySnapshot, foreign: &ObservatorySnapshot) {
    let refuse = |mutate: &dyn Fn(&mut ObservatorySnapshot)| {
        let mut changed = report.clone();
        mutate(&mut changed);
        assert!(SpectrumFace::prepare(&changed).is_err());
    };
    refuse(&|s| s.plays[0].linux_steps = foreign.plays[0].linux_steps.clone());
    refuse(&|s| s.plays[0].linux_steps.as_mut().unwrap().samples[0].queued_ns = u64::MAX);
    refuse(&|s| {
        s.plays[0].linux_steps.as_mut().unwrap().samples[0]
            .time
            .committed_ns = Some(0)
    });
    refuse(&|s| s.plays[0].linux_steps.as_mut().unwrap().reservation[1].unreserved_units += 1);
    refuse(&|s| s.plays[0].linux_steps.as_mut().unwrap().samples[0].placement = "foreign".into());
    refuse(&|s| {
        let samples = &mut s.plays[0].linux_steps.as_mut().unwrap().samples;
        samples[1] = samples[0].clone();
    });
    refuse(&|s| {
        let sample = &mut s.plays[0].linux_steps.as_mut().unwrap().samples[0];
        sample.completed = sample.consumed;
    });
    refuse(&|s| {
        s.plays[0].linux_steps.as_mut().unwrap().samples[0]
            .time
            .cpu_ns = u64::MAX
    });
    refuse(&|s| s.plays[0].linux_steps.as_mut().unwrap().reservation[1].utilized_units = 0);
    refuse(&|s| s.hosts[0].advertisement.offer_generation.0 += 1);
    refuse(&|s| {
        s.hosts[0].capabilities.clear();
    });
    refuse(&|s| s.hosts[0].advertisement.resources[0].capacity_units += 1);
    refuse(&|s| {
        s.observations.last_mut().unwrap().placement_id = s.observations[0].placement_id.clone()
    });
    refuse(&|s| s.hosts[0].state = conduit_observatory::OperationalState::Available);
    refuse(&|s| s.hosts[0].advertisement.boot_id = foreign.hosts[0].advertisement.boot_id.clone());
    refuse(&|s| {
        s.hosts[0]
            .advertisement
            .capabilities
            .iter_mut()
            .find(|c| c.kind_id.as_str() == "numeric/real-dft320")
            .unwrap()
            .implementation
            .artifact_id = "foreign".into()
    });
    refuse(&|s| s.plans[0].source_document_id = "foreign".into());
    refuse(&|s| s.observations[1] = foreign.observations[1].clone());
    refuse(&|s| s.observations[0].sign_id = foreign.observations[0].sign_id.clone());
    refuse(&|s| s.observations.swap(0, 1));
    refuse(&|s| {
        s.observations.pop();
    });
}

fn attached_terminal(face: &Face) -> (MaskShow, String) {
    let mut host = StdHost::new();
    let (service, mut foreground) = UnixStream::pair().unwrap();
    host.attach_terminal_mask(service).unwrap();
    let current = host.advertisement().clone();
    let (finished, release) = std::sync::mpsc::sync_channel::<()>(1);
    let client = std::thread::spawn(move || {
        let mut output = Vec::new();
        let receipt = receive_terminal_frame_and_ack(&mut foreground, &mut output).unwrap();
        release.recv_timeout(Duration::from_secs(10)).unwrap();
        (receipt, output)
    });
    let available = host.present_attached_terminal_face(face).unwrap();
    finished.send(()).unwrap();
    let (receipt, output) = client.join().unwrap();
    available.validate(face).unwrap();
    assert_eq!(receipt.bytes_written as usize, output.len());
    assert_eq!(
        receipt.frame_sha256,
        <[u8; 32]>::from(Sha256::digest(&output))
    );
    assert_eq!(
        receipt.show_sha256,
        <[u8; 32]>::from(Sha256::digest(available.show_id.as_str().as_bytes()))
    );
    assert_eq!(available.face_id, face.identity);
    assert_eq!(available.show.lifecycle, ManifestationLifecycle::Available);
    assert_eq!(available.show.host_id, current.host_id);
    assert_eq!(available.show.boot_id, current.boot_id);
    assert_eq!(available.show.target_subject, "terminal/output");
    assert_eq!(
        available.show.presenter_implementation_id.as_str(),
        "face/renderer-terminal@1"
    );
    let frame = String::from_utf8(output).unwrap();
    println!("Acknowledged terminal frame\n{frame}");
    assert!(frame.find("First").unwrap() < frame.find("Second").unwrap());
    assert!(frame.contains("unknown"));
    assert!(frame
        .lines()
        .any(|line| line.contains("Second  bins") && line.ends_with(')')));

    let mut broken = StdHost::new();
    let (service, foreground) = UnixStream::pair().unwrap();
    broken.attach_terminal_mask(service).unwrap();
    drop(foreground);
    assert!(broken.present_attached_terminal_face(face).is_err());
    (available, frame)
}

// Use the real inspector and the same retired Play. Keep every wall
// timestamp intact, including the genuine queue and commit observations.
fn inspect_clock_skew(dir: &Path, report: &ObservatorySnapshot) {
    for excess in [[1_000_000, 1_000_000], [1, 0], [0, 1]] {
        let mut changed = report.clone();
        let steps = changed.plays[0].linux_steps.as_mut().unwrap();
        for (sample, extra) in steps.samples.iter_mut().zip(excess) {
            let time = &mut sample.time;
            time.cpu_ns = time.end_ns - time.start_ns + extra;
        }
        fs::write(dir.join("skew.json"), serde_json::to_vec(&changed).unwrap()).unwrap();
        let text = command(dir, &["inspect", "skew.json"], true);
        assert!(text.contains("clock_skew"));
        assert!(!text.contains("physical_overlap=observed"));
        assert!(text.contains("overlap_ns=0"));
    }
}
