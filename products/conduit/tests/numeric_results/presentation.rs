use super::*;

#[test]
fn two_ordered_faces_share_one_play_and_input_cannot_hold_a_refusal() {
    use std::io::Write;
    use std::time::Duration;
    let dir = std::env::temp_dir().join(format!("conduit-serialized-faces-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let _guard = Directory(dir.clone());
    let src = include_str!("../../../../semantics/ai/examples/spectra.conduit");
    let path = dir.join("spectra.conduit");
    fs::write(&path, src).unwrap();
    let text = command(
        &dir,
        &[
            "run",
            "spectra.conduit",
            "--report",
            "report.json",
            "--artifacts",
            "receipts",
        ],
        true,
    );
    let values = read_values(&text);
    assert_eq!(values.len(), 2);
    let mut report: ObservatorySnapshot =
        serde_json::from_slice(&fs::read(dir.join("report.json")).unwrap()).unwrap();
    conduit_observatory::validate_snapshot(&report).unwrap();
    let [play] = report.plays.as_slice() else {
        panic!("split Play")
    };
    assert_eq!(report.plans.len(), 1);
    assert_eq!(
        play.terminal_disposition,
        Some(TerminalDisposition::Completed)
    );
    assert_eq!(report.observations.len(), 5);
    assert!(report
        .observations
        .iter()
        .all(|s| s.active_play_id.as_ref() == Some(&play.active_play_id)));
    let views = |text: &str| {
        text.lines()
            .filter(|s| s.starts_with("First: ") || s.starts_with("Second: "))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let shown = views(&text);
    assert_eq!(shown.len(), 2);
    for (line, sign) in shown.iter().zip(&report.observations) {
        let ObservationKind::ValuePresented { label, .. } = &sign.kind else {
            panic!("unsigned output")
        };
        let (name, bins) = line.split_once(": ").unwrap();
        assert_eq!(label, name);
        let decoded: Vec<f32> = serde_json::from_str(bins).unwrap();
        assert_eq!(
            decoded.into_iter().map(f32::to_bits).collect::<Vec<_>>(),
            values[&format!("spectra/{}", name.to_lowercase())]
        );
        let kept = command(
            &dir,
            &[
                "inspect",
                &format!("receipts/sign-{}.json", sign.sign_id.as_str()),
            ],
            true,
        );
        assert!(kept.contains("kind ValuePresented"));
        assert_eq!(views(&kept), std::slice::from_ref(line));
    }
    let projected = command(&dir, &["inspect", "report.json"], true);
    assert_eq!(views(&projected), shown);
    assert!(projected.contains("physical overlap were not recorded"));
    let preview = projected.lines().rev().take(2).collect::<Vec<_>>();
    assert!(preview[1].starts_with("First  bins 0, 1, 2  (1, 0)"));
    assert!(preview[0].starts_with("Second  bins 0, 1, 2  (0.5, 0)"));
    let rows = conduit::numeric_inspection::completed(&report).unwrap();
    assert_eq!(rows.len(), 2);
    for (index, row) in rows.iter().enumerate() {
        assert_eq!(row.label, ["First", "Second"][index]);
        assert_eq!(row.face.sign_id, report.observations[index].sign_id);
        assert_eq!(row.terminal.sign_id, report.observations[4].sign_id);
        assert_eq!(
            row.face_input.source_placement_id,
            row.result_input.source_placement_id
        );
        assert_eq!(
            row.producer.placement_id,
            row.face_input.source_placement_id
        );
        assert!(row
            .producer_region
            .admitted_placements
            .contains(&row.producer.placement_id));
        assert!(projected.contains(row.producer_region.region_id.as_str()));
        assert!(projected.contains(row.terminal.sign_id.as_str()));
        assert!(projected.contains(&format!("{}  bins 0, 1, 2", row.label)));
        for (k, [re, im]) in row.bins.as_chunks::<2>().0.iter().enumerate() {
            assert_eq!(
                *re,
                if index == 0 {
                    1.
                } else if k % 2 == 0 {
                    0.5
                } else {
                    -0.5
                }
            );
            assert!(im.abs() < 1e-11);
        }
    }
    let mut gap = report.clone();
    gap.observations.pop();
    gap.retention.retained_items -= 1;
    assert!(conduit::numeric_inspection::completed(&gap).is_err());
    let mut foreign = report.clone();
    foreign.observations[0].boot_id = "foreign".into();
    assert!(conduit::numeric_inspection::completed(&foreign).is_err());
    let mut writer = Vec::new();
    let hosted = conduit::execute_hosted_plot(src, &mut writer).unwrap();
    assert_eq!(hosted.expanded_plot_id, report.plans[0].expanded_plot_id);
    assert_eq!(views(&String::from_utf8(writer).unwrap()), shown);
    struct Gone(usize);
    impl Write for Gone {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            self.0 += 1;
            Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "presentation closed",
            ))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut gone = Gone(0);
    assert!(conduit::execute_hosted_plot(src, &mut gone)
        .err()
        .unwrap()
        .contains("presentation closed"));
    assert_eq!(gone.0, 1);
    let live = conduit::CheckedHostedPlot::check(&src.replace("}.", "}")).unwrap();
    let stop = RunControl::default();
    let mut seen = Vec::new();
    let retired = std::thread::scope(|scope| {
        let waiter = scope.spawn(|| live.execute(&mut seen, Some(&stop)));
        let ready = stop.wait_until_quiescent(Duration::from_secs(10));
        stop.request_stop(
            conduit_std_host::RunControlRequestId::new("after-presentation").unwrap(),
        )
        .unwrap();
        let outcome = waiter.join().unwrap().unwrap();
        assert!(ready);
        outcome
    });
    assert_eq!(views(&String::from_utf8(seen).unwrap()), shown);
    assert_eq!(retired.observations.len(), 3);
    for (s, original) in retired
        .observations
        .iter()
        .zip(&report.observations)
        .take(2)
    {
        assert_eq!(s.kind, original.kind);
        assert_ne!(s.active_play_id, original.active_play_id);
    }
    assert!(matches!(
        retired.observations[2].kind,
        ObservationKind::PlanTerminal {
            disposition: TerminalDisposition::Cancelled { .. }
        }
    ));
    report.observations.swap(0, 1);
    fs::write(
        dir.join("reordered.json"),
        serde_json::to_vec(&report).unwrap(),
    )
    .unwrap();
    command(&dir, &["inspect", "reordered.json"], false);
    report.observations.swap(0, 1);
    let original = report.observations[0].clone();
    let missing = report.observations.remove(1);
    fs::write(
        dir.join("missing.json"),
        serde_json::to_vec(&report).unwrap(),
    )
    .unwrap();
    command(&dir, &["inspect", "missing.json"], false);
    report.observations.insert(1, missing);
    let ObservationKind::ValuePresented { value: other, .. } = report.observations[1].kind.clone()
    else {
        unreachable!()
    };
    let ObservationKind::ValuePresented { value, .. } = &mut report.observations[0].kind else {
        unreachable!()
    };
    assert_ne!(*value, other);
    *value = other;
    fs::write(
        dir.join("substituted.json"),
        serde_json::to_vec(&report).unwrap(),
    )
    .unwrap();
    assert!(command(&dir, &["inspect", "substituted.json"], false).contains("disagrees"));
    report.observations[0] = original;
    report.observations[0].face_id = report.observations[1].face_id.clone();
    fs::write(
        dir.join("foreign.json"),
        serde_json::to_vec(&report).unwrap(),
    )
    .unwrap();
    command(&dir, &["inspect", "foreign.json"], false);

    // Two finite checked inputs overflow the actual Back's DC bin. Keep
    // a partial line pending as it fails, retires and joins the cohort.
    let bad = src
        .replacen("1.0, 0.0", "2.0e38, 2.0e38", 1)
        .replace("}.", "}");
    fs::write(&path, bad).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_conduit"))
        .args(["run", "spectra.conduit", "--report", "failure.json"])
        .current_dir(&dir)
        .env_remove("CONDUIT_STATE_DIR")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut held = child.stdin.take().unwrap();
    held.write_all(b"partial").unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("retirement blocked on open input")
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let failure = child.wait_with_output().unwrap();
    drop(held);
    assert!(!failure.status.success());
    let why = String::from_utf8_lossy(&failure.stderr);
    assert!(why.contains("numeric Play did not retire cleanly"), "{why}");
    assert!(String::from_utf8_lossy(&failure.stdout).contains("Press Enter"));
    assert!(views(&String::from_utf8(failure.stdout).unwrap()).is_empty());
    assert!(!dir.join("failure.json").exists());
}
