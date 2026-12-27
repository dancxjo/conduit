//! Drive the real installed command and independently read its ordinary artifacts.
#![cfg(target_os = "linux")]
use conduit_core::{ObservationKind, TerminalDisposition};
use conduit_observatory::{ObservatorySnapshot, SignArtifact};
use conduit_std_host::{
    InstalledNumericValues, NumericValuePolicy, RegionServiceConfig, RunControl,
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Instant,
};

fn source() -> String {
    let mut source = String::from("plot spectra {\n");
    for (id, amplitude) in [("left", "1.0"), ("right", "0.25")] {
        let input = std::iter::once(amplitude)
            .chain(std::iter::repeat_n("0.0", 319))
            .collect::<Vec<_>>()
            .join(", ");
        source.push_str(&format!(" {id}-input: structured-info/literal(value = [{input}])\n {id}-transform: numeric/real-dft320\n {id}: structured-info/result\n {id}-input.value >> {id}-transform.value\n {id}-transform.result >> {id}.value\n"));
    }
    source.push_str("}.\n");
    source
}

struct Directory(PathBuf);
impl Drop for Directory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap()
    }
}
fn command(dir: &Path, args: &[&str], success: bool) -> String {
    let start = Instant::now();
    let output = Command::new(env!("CARGO_BIN_EXE_conduit"))
        .args(args)
        .env_remove("CONDUIT_STATE_DIR")
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    println!(
        "CLI {args:?} elapsed_ns={} status={}",
        start.elapsed().as_nanos(),
        output.status
    );
    assert_eq!(output.status.success(), success, "{output:?}");
    if !success {
        assert!(!String::from_utf8_lossy(&output.stdout).contains("result spectra/"));
        return String::from_utf8(output.stderr).unwrap();
    }
    String::from_utf8(output.stdout).unwrap()
}

fn read_values(text: &str) -> BTreeMap<String, [u32; 322]> {
    let mut values = BTreeMap::new();
    for line in text.lines().filter_map(|l| l.strip_prefix("result ")) {
        let (name, bins) = line.split_once(' ').unwrap();
        let v: Vec<f32> = serde_json::from_str(bins).unwrap();
        let array: [f32; 322] = v.try_into().unwrap();
        assert!(values
            .insert(name.into(), array.map(f32::to_bits))
            .is_none());
    }
    values
}

#[test]
fn ordinary_run_inspect_results_and_stop() {
    let dir = std::env::temp_dir().join(format!("conduit-numeric-results-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let _guard = Directory(dir.clone());
    let src = source();
    let path = dir.join("spectra.conduit");
    fs::write(&path, &src).unwrap();
    let run = command(
        &dir,
        &[
            "run",
            "spectra.conduit",
            "--await-terminal",
            "--report",
            "report.json",
            "--artifacts",
            "artifacts",
        ],
        true,
    );
    let saved: ObservatorySnapshot =
        serde_json::from_slice(&fs::read(dir.join("report.json")).unwrap()).unwrap();
    conduit_observatory::validate_snapshot(&saved).unwrap();
    let [plan] = saved.plans.as_slice() else {
        panic!("expected exactly one Plan")
    };
    let [play] = saved.plays.as_slice() else {
        panic!("expected exactly one Play")
    };
    assert_eq!(
        play.terminal_disposition,
        Some(TerminalDisposition::Completed)
    );
    assert_eq!(saved.observations.len(), 3);
    assert!(matches!(
        saved.observations[2].kind,
        ObservationKind::PlanTerminal {
            disposition: TerminalDisposition::Completed
        }
    ));
    let part = &plan.fragments[0];
    assert_eq!(
        part.execution_regions.len(),
        if std::thread::available_parallelism().is_ok_and(|n| n.get() >= 2) {
            2
        } else {
            1
        }
    );
    assert!(saved.hosts[0].advertisement.bases.is_empty());
    assert_ne!(
        saved.hosts[0].advertisement.offer_generation,
        part.offer_generation
    );
    println!(
        "source={} checked={} expanded={} lanes={} plan={} play={}",
        plan.source_document_id.as_str(),
        plan.checked_plot_id.as_str(),
        plan.expanded_plot_id.as_str(),
        part.execution_regions.len(),
        plan.plan_id.as_str(),
        play.active_play_id.as_str()
    );
    let reference = InstalledNumericValues::local(RegionServiceConfig::new(1))
        .unwrap()
        .run(
            &src,
            "spectra",
            NumericValuePolicy::MinimumBacking,
            &RunControl::default(),
        )
        .unwrap();
    let serial = reference.report.retirement.plan.unwrap();
    assert_eq!(serial.source_document_id, plan.source_document_id);
    assert_eq!(serial.checked_plot_id, plan.checked_plot_id);
    assert_eq!(serial.expanded_plot_id, plan.expanded_plot_id);
    let mut expected = BTreeMap::new();
    for (id, value) in reference.results {
        let gear = serial.fragments[0]
            .placements
            .iter()
            .find(|p| p.placement_id == id)
            .unwrap()
            .gear_id
            .as_str();
        let amplitude = match gear {
            "spectra/left" => 1.0,
            "spectra/right" => 0.25,
            _ => panic!("foreign result"),
        };
        assert!(value
            .as_chunks::<2>()
            .0
            .iter()
            .all(|&v| v == [amplitude, 0.]));
        expected.insert(gear.to_owned(), value.map(f32::to_bits));
    }
    assert_eq!(expected.len(), 2);
    assert_eq!(read_values(&run), expected);
    assert_eq!(
        read_values(&command(&dir, &["inspect", "report.json"], true)),
        expected
    );
    let mut artifacts = 0;
    let mut inspected = BTreeMap::new();
    let mut sign = None;
    for entry in fs::read_dir(dir.join("artifacts")).unwrap() {
        let path = entry.unwrap().path();
        let text = command(&dir, &["inspect", path.to_str().unwrap()], true);
        let result = read_values(&text);
        if !result.is_empty() {
            sign = Some(serde_json::from_slice::<SignArtifact>(&fs::read(&path).unwrap()).unwrap());
            inspected.extend(result);
        }
        artifacts += 1;
    }
    assert_eq!(artifacts, 5);
    assert_eq!(inspected, expected);
    let mut foreign = sign.unwrap();
    let mut corrupt = foreign.clone();
    let ObservationKind::ValueAccepted { value } = &mut corrupt.sign.kind else {
        panic!("missing Value")
    };
    value.encoded.pop();
    fs::write(
        dir.join("corrupt.json"),
        serde_json::to_vec(&corrupt).unwrap(),
    )
    .unwrap();
    command(&dir, &["inspect", "corrupt.json"], false);
    foreign.sign.connection_id = Some(
        part.connections
            .iter()
            .find(|c| Some(&c.connection_id) != foreign.sign.connection_id.as_ref())
            .unwrap()
            .connection_id
            .clone(),
    );
    fs::write(
        dir.join("wrong.json"),
        serde_json::to_vec(&foreign).unwrap(),
    )
    .unwrap();
    command(&dir, &["inspect", "wrong.json"], false);
    let reason = command(
        &dir,
        &["run", "spectra.conduit", "--placements", "unused.json"],
        false,
    );
    assert!(
        reason.contains("without Body or route overrides"),
        "{reason}"
    );
    let live = src.replace("}.", "}");
    fs::write(&path, &live).unwrap();
    let reason = command(&dir, &["run", "spectra.conduit", "--await-terminal"], false);
    assert!(reason.contains("standing closed Value Plot"), "{reason}");
    let stopped = command(
        &dir,
        &[
            "run",
            "spectra.conduit",
            "--report",
            "stopped.json",
            "--artifacts",
            "cancelled",
        ],
        true,
    );
    assert!(read_values(&stopped).is_empty());
    let saved: ObservatorySnapshot =
        serde_json::from_slice(&fs::read(dir.join("stopped.json")).unwrap()).unwrap();
    conduit_observatory::validate_snapshot(&saved).unwrap();
    assert_eq!(saved.observations.len(), 1);
    assert!(matches!(
        saved.plays[0].terminal_disposition,
        Some(TerminalDisposition::Cancelled { .. })
    ));
    assert_ne!(saved.plays[0].boot_id, play.boot_id);
    fs::write(&path,src.replace("}."," message: text/literal(\"hidden\")\n show: face/text(\"Message\")\n message >> show\n}.")).unwrap();
    let reason = command(
        &dir,
        &["run", "spectra.conduit", "--report", "refused.json"],
        false,
    );
    assert!(reason.contains("unowned numeric operation"), "{reason}");
    assert!(!dir.join("refused.json").exists());
    fs::write(&path,"plot words {\n message: text/literal(\"structured-info/result\")\n show: face/text(\"Message\")\n message >> show\n}.\n").unwrap();
    assert!(command(&dir, &["run", "spectra.conduit"], true)
        .contains("Message: structured-info/result"));
}

#[path = "numeric_results/presentation.rs"]
mod presentation;

#[path = "numeric_results/observatory.rs"]
mod observatory;
