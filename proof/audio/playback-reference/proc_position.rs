//! Fenced diagnosis of ALSA subprocess progress. A proc snapshot does not
//! establish the clock basis of a device timestamp.

const MAXIMUM_STATUS_BYTES: usize = 2048;

#[derive(Debug, PartialEq, Eq)]
enum PositionObservation {
    Closed,
    Active {
        hardware_frame: u64,
        application_frame: u64,
        trigger_ns: Option<u64>,
        timing: PositionTiming,
    },
}

#[derive(Debug, PartialEq, Eq)]
enum PositionTiming {
    Unavailable,
    UnqualifiedTimestamp { time_ns: u64 },
}

#[derive(Debug, PartialEq, Eq)]
enum Refusal {
    Extent,
    Malformed,
    WrongOwner,
    Discontinuous,
    Inactive,
}

fn observe(status: &str, expected_owner: u32) -> Result<PositionObservation, Refusal> {
    if status.is_empty() || status.len() > MAXIMUM_STATUS_BYTES {
        return Err(Refusal::Extent);
    }
    if status.trim() == "closed" {
        return Ok(PositionObservation::Closed);
    }
    let (mut state, mut owner, mut hardware, mut application, mut trigger, mut position_time) =
        (None, None, None, None, None, None);
    for (key, value) in status.lines().filter_map(|line| line.split_once(':')) {
        let slot = match key.trim() {
            "state" => &mut state,
            "owner_pid" => &mut owner,
            "hw_ptr" => &mut hardware,
            "appl_ptr" => &mut application,
            "trigger_time" => &mut trigger,
            "tstamp" => &mut position_time,
            _ => continue,
        };
        if slot.replace(value.trim()).is_some() {
            return Err(Refusal::Malformed);
        }
    }
    match state {
        Some("RUNNING" | "DRAINING") => {}
        Some("XRUN" | "SUSPENDED" | "DISCONNECTED") => return Err(Refusal::Discontinuous),
        Some(_) => return Err(Refusal::Inactive),
        None => return Err(Refusal::Malformed),
    }
    let owner = owner
        .and_then(|value| value.parse::<u32>().ok())
        .ok_or(Refusal::Malformed)?;
    if owner == 0 || owner != expected_owner {
        return Err(Refusal::WrongOwner);
    }
    let hardware_frame = hardware
        .and_then(|value| value.parse().ok())
        .ok_or(Refusal::Malformed)?;
    let application_frame = application
        .and_then(|value| value.parse().ok())
        .ok_or(Refusal::Malformed)?;
    let trigger_ns = trigger
        .map(timestamp)
        .transpose()?
        .filter(|&value| value != 0);
    let timing = match position_time.map(timestamp).transpose()? {
        Some(time_ns) if time_ns != 0 => PositionTiming::UnqualifiedTimestamp { time_ns },
        _ => PositionTiming::Unavailable,
    };
    Ok(PositionObservation::Active {
        hardware_frame,
        application_frame,
        trigger_ns,
        timing,
    })
}

fn timestamp(value: &str) -> Result<u64, Refusal> {
    let (seconds, nanos) = value.split_once('.').ok_or(Refusal::Malformed)?;
    if nanos.len() != 9 || !nanos.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Refusal::Malformed);
    }
    let seconds: u64 = seconds.parse().map_err(|_| Refusal::Malformed)?;
    let nanos: u64 = nanos.parse().map_err(|_| Refusal::Malformed)?;
    seconds
        .checked_mul(1_000_000_000)
        .and_then(|seconds| seconds.checked_add(nanos))
        .ok_or(Refusal::Malformed)
}

const RUNNING: &str = "state: RUNNING
owner_pid : 42
trigger_time: 390575.945000000
tstamp      : 0.000000000
hw_ptr      : 768
appl_ptr    : 1024
";

#[test]
fn start_time_does_not_stand_in_for_a_live_position_timestamp() {
    assert_eq!(
        observe(RUNNING, 42),
        Ok(PositionObservation::Active {
            hardware_frame: 768,
            application_frame: 1024,
            trigger_ns: Some(390_575_945_000_000),
            timing: PositionTiming::Unavailable,
        })
    );
    let stamped = RUNNING.replace("0.000000000", "390575.961000000");
    assert!(matches!(
        observe(&stamped, 42),
        Ok(PositionObservation::Active {
            timing: PositionTiming::UnqualifiedTimestamp {
                time_ns: 390_575_961_000_000
            },
            ..
        })
    ));
}

#[test]
fn process_mismatch_and_loss_do_not_produce_position_evidence() {
    assert_eq!(observe(RUNNING, 44), Err(Refusal::WrongOwner));
    assert_eq!(
        observe(
            "state: XRUN
",
            42
        ),
        Err(Refusal::Discontinuous)
    );
    assert_eq!(
        observe(
            "state: PREPARED
",
            42
        ),
        Err(Refusal::Inactive)
    );
    assert_eq!(
        observe(
            "closed
", 42
        ),
        Ok(PositionObservation::Closed)
    );
}

#[test]
fn ambiguous_and_oversized_snapshots_refuse() {
    assert_eq!(
        observe(
            &format!(
                "{RUNNING}owner_pid: 42
"
            ),
            42
        ),
        Err(Refusal::Malformed)
    );
    assert_eq!(
        observe(&"x".repeat(MAXIMUM_STATUS_BYTES + 1), 42),
        Err(Refusal::Extent)
    );
    let malformed = RUNNING.replace("0.000000000", "18446744073709551615.000000000");
    assert_eq!(observe(&malformed, 42), Err(Refusal::Malformed));
}
