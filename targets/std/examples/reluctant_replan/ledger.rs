//! Reopen the observation file after dropping the Host and all reports.
//! This is evidence custody only. It cannot authorize execution on restart.
use super::*;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::BufReader,
    path::Path,
};

fn check_receipt(receipt: &Value) -> Result<(ActivePlayIdentity, SignId), Error> {
    let play: ActivePlayIdentity = serde_json::from_value(receipt["active_play"].clone())?;
    let terminal: Observation = serde_json::from_value(receipt["terminal"].clone())?;
    let events = receipt["kernel_sign"].as_array().ok_or("missing events")?;
    let count = |kind: &str| events.iter().filter(|e| e["kind"] == kind).count();
    if !play.has_canonical_id()
        || receipt["plan_id"] != play.plan_id.as_str()
        || !matches!(
            terminal.kind,
            ObservationKind::PlanTerminal {
                disposition: TerminalDisposition::Completed
            }
        )
        || terminal.host_id != play.host_id
        || terminal.boot_id != play.boot_id
        || terminal.plan_id.as_ref() != Some(&play.plan_id)
        || terminal.active_play_id.as_ref() != Some(&play.active_play_id)
        || bind_sign(
            &play.host_id,
            &play.boot_id,
            Some(&play.active_play_id),
            receipt["terminal_sequence"]
                .as_u64()
                .ok_or("terminal sequence")?,
        )
        .sign_id
            != terminal.sign_id
        || receipt["observations"]
            .as_array()
            .ok_or("missing observations")?
            .iter()
            .filter(|o| o["kind"].get("PlanTerminal").is_some())
            .ne(std::iter::once(&receipt["terminal"]))
        || !events.iter().enumerate().all(|(i, v)| v["sequence"] == i)
        || count("BackCompleted") != 1
        || count("RemoteValueDelivered") != 1
        || receipt["output"]["bytes"] != json!(231u64.to_le_bytes())
        || receipt["output"]["sequence"] != 0
        || receipt["output"]["kind"] != "value/u64"
        || receipt["output"]["port"] != "result"
        || receipt["output"]["track"] != "payload"
        || receipt["value_capacity_before"] != receipt["value_capacity_after"]
    {
        return Err("invalid reopened receipt".into());
    }
    Ok((play, terminal.sign_id))
}

type Span = (MonotonicInstant, MonotonicInstant);

fn measured(row: &Value, play: &ActivePlayIdentity) -> Result<Span, Error> {
    let clock = identity(play.host_id.clone(), play.boot_id.clone())?;
    let read = |stage: &Value| -> Result<Span, Error> {
        let endpoint = |key: &str| -> Result<MonotonicInstant, Error> {
            MonotonicInstant::new(
                stage[key].as_str().ok_or("missing tick")?.parse()?,
                clock.clone(),
            )
            .map_err(fail)
        };
        let start = endpoint("start")?;
        let end = endpoint("end")?;
        let expected = CostMeasuredDuration::measure(&start, &end, &mut work()).map_err(fail)?;
        if stage != &observation(&expected)? {
            return Err("changed timing evidence".into());
        }
        Ok((start, end))
    };
    let (start, ready) = read(&row["queue"])?;
    let (service, end) = read(&row["service"])?;
    if ready != service {
        return Err("queue/service discontinuity".into());
    }
    Ok((start, end))
}

// Reconstruct totals from the reopened per-Play receipts and independent
// outer spans. A consistent subtraction between two altered totals is not enough.
fn check_totals(
    row: &Value,
    requests: &BTreeMap<String, Span>,
    trials: &BTreeMap<String, Span>,
) -> Result<(), Error> {
    for arm in ["reference", "candidate", "same-order"] {
        let mut foreground = 0u64;
        let mut outer = 0u64;
        let mut loaded = 0u64;
        for i in 0..COUNT {
            let pressure = (1..COUNT / 2).contains(&i);
            if arm == "same-order" && !pressure {
                continue;
            }
            let key = format!("{arm}/{i}");
            let (start, end) = requests.get(&key).ok_or("response missing")?;
            let (begin, finish) = trials.get(&key).ok_or("trial missing")?;
            if start != begin || end.clock() != finish.clock() || end.ticks() > finish.ticks() {
                return Err("invalid trial span".into());
            }
            if pressure {
                let mut cursor = if arm == "candidate" { end } else { start };
                for j in 0..PEERS {
                    let (a, b) = requests
                        .get(&format!("{key}/peer/{j}"))
                        .ok_or("missing peer")?;
                    if a.clock() != start.clock() || cursor.ticks() > a.ticks() {
                        return Err("peer order".into());
                    }
                    cursor = b;
                }
                if cursor.ticks()
                    > if arm == "candidate" {
                        finish.ticks()
                    } else {
                        end.ticks()
                    }
                {
                    return Err("peer outside trial".into());
                }
                loaded = loaded.checked_add(ticks(start, end)).ok_or("overflow")?;
            }
            foreground = foreground
                .checked_add(ticks(start, end))
                .ok_or("overflow")?;
            outer = outer.checked_add(ticks(begin, finish)).ok_or("overflow")?;
        }
        if arm != "same-order"
            && (row[format!("{arm}_ns")] != foreground
                || row[format!("{arm}_including_peers_ns")] != outer)
        {
            return Err("trial totals changed".into());
        }
        if (arm == "reference" && row["loaded_reference_ns"] != loaded)
            || (arm == "same-order" && row["same_order_loaded_ns"] != loaded)
        {
            return Err("loaded comparison changed".into());
        }
    }
    Ok(())
}

pub(super) fn verify(file: &Path) -> Result<(), Error> {
    let mut plays = BTreeSet::new();
    let mut requests = BTreeMap::new();
    let mut trials = BTreeMap::new();
    let mut original = None;
    let mut previous = Value::Null;
    let mut candidate = Value::Null;
    let mut source = Value::Null;
    let mut matched = false;
    let mut summary = None;
    let mut switched = 0;
    let mut definition = None;
    let mut first = None;
    let mut recovery = None;
    let mut previous_tick = None;
    let mut sequence = None;
    let mut decisions = 0;
    for line in BufReader::new(File::open(file)?).lines() {
        let row: Value = serde_json::from_str(&line?)?;
        match row["case"].as_str().ok_or("row identity")? {
            "initial" | "execution" => {
                let r = &row["receipt"];
                let (play, terminal) = check_receipt(r)?;
                assert!(plays.insert(play.active_play_id.clone()));
                if row["case"] == "initial" {
                    assert!(original.replace(digest(r)?).is_none());
                    let mut foreign = r.clone();
                    foreign["active_play"]["play_sequence"] = json!(play.play_sequence + 1);
                    assert!(check_receipt(&foreign).is_err());
                    first = Some(play.clone());
                    source = r["source_document_id"].clone();
                    let mut conflict = r.clone();
                    let mut other = r["terminal"].clone();
                    other["boot_id"] = json!("another-boot");
                    conflict["observations"].as_array_mut().unwrap().push(other);
                    assert!(check_receipt(&conflict).is_err());
                    eprintln!("original={r}");
                } else {
                    let name = row["request"].as_str().ok_or("request identity")?;
                    assert!(requests
                        .insert(name.to_owned(), measured(&row, &play)?)
                        .is_none());
                    assert_eq!(row["ordinal"], requests.len());
                    if name == "candidate/1" {
                        let mut corrupt = row.clone();
                        corrupt["service"]["end"] = json!("0");
                        assert!(measured(&corrupt, &play).is_err());
                        corrupt["receipt"]["output"]["sequence"] = json!(1);
                        assert!(check_receipt(&corrupt["receipt"]).is_err());
                    }
                    assert_eq!(r["source_document_id"], source);
                    let origin = first.as_ref().ok_or("no old report")?;
                    assert_eq!(play.host_id, origin.host_id);
                    if name == "new-boot" {
                        assert_ne!(play.boot_id, origin.boot_id);
                        assert_eq!(Some(json!(play.plan_id)), recovery);
                    } else {
                        assert_eq!(play.boot_id, origin.boot_id);
                        let local = name.ends_with("/candidate")
                            || name.ends_with("/true")
                            || ((name.starts_with("candidate/")
                                || name.starts_with("same-order/"))
                                && !name.contains("/peer/"));
                        assert_eq!(
                            &r["plan_id"],
                            if local { &candidate } else { &previous },
                            "{name}"
                        );
                    }
                    eprintln!(
                        "request={name} play={} plan={} terminal={} queue={}..{} service={}..{}",
                        play.active_play_id.as_str(),
                        play.plan_id.as_str(),
                        terminal.as_str(),
                        row["queue"]["start"],
                        row["queue"]["end"],
                        row["service"]["start"],
                        row["service"]["end"]
                    );
                }
                if row["request"] != "new-boot" {
                    if let Some(last) = sequence {
                        assert_eq!(play.play_sequence, last + 1);
                    }
                    sequence = Some(play.play_sequence);
                }
            }
            "trial" => {
                let label = row["label"].as_str().ok_or("trial label")?.to_owned();
                assert!(trials
                    .insert(
                        label,
                        (
                            serde_json::from_value(row["start"].clone())?,
                            serde_json::from_value(row["end"].clone())?
                        )
                    )
                    .is_none());
            }
            "definition" => {
                previous = row["previous_plan"]["plan_id"].clone();
                candidate = row["candidate_plan"]["plan_id"].clone();
                assert_ne!(previous, candidate);
                assert_eq!(
                    previous,
                    first.as_ref().ok_or("no old receipt")?.plan_id.as_str()
                );
                assert!(definition
                    .replace(row["old_receipt_sha256"].clone())
                    .is_none());
            }
            "evaluation" => {
                let at: MonotonicInstant = serde_json::from_value(row["decision"]["at"].clone())?;
                if let Some(previous) = previous_tick {
                    assert!(at.ticks() > previous);
                }
                previous_tick = Some(at.ticks());
                assert_eq!(row["decision"]["previous_plan_id"], previous);
                assert_eq!(row["decision"]["candidate_plan_id"], candidate);
                assert_eq!(row["accepted"], row["decision"]["keep_current"].is_null());
                assert_eq!(row["decision"]["objective"], "ForegroundResponse");
                assert_eq!(row["decision"]["operations"], json!([COUNT, COUNT]));
                if decisions == 2 {
                    assert_eq!(row["accepted"], false);
                }
                decisions += 1;
                if row["accepted"] == true {
                    switched += 1;
                }
            }
            "loss" => {
                assert!(recovery.replace(row["recovery"].clone()).is_none());
            }
            "summary" => {
                assert!(summary.replace(row).is_none());
            }
            "matched" => {
                assert!(!matched);
                matched = true;
                check_totals(&row, &requests, &trials)?;
                let mut changed = row.clone();
                for key in ["reference_ns", "foreground_net_ns"] {
                    changed[key] = json!(row[key].as_i64().unwrap() + 1);
                }
                assert!(check_totals(&changed, &requests, &trials).is_err());
                assert_eq!(row["switched"], switched == 1);
                assert_eq!(
                    row["selected_arm"],
                    if switched == 1 {
                        "candidate"
                    } else {
                        "reference"
                    }
                );
                assert_eq!(row["requests_per_arm"], COUNT);
                assert_eq!(row["same_order_loaded_requests"], COUNT / 2 - 1);
                for (old, new, net) in [
                    ("reference_ns", "candidate_ns", "foreground_net_ns"),
                    (
                        "reference_including_peers_ns",
                        "candidate_including_peers_ns",
                        "serial_net_ns",
                    ),
                ] {
                    let value = |key: &str| row[key].as_i64().unwrap();
                    assert_eq!(
                        value(net),
                        value(old) - value(new) - value("candidate_switch_upper_ns")
                    );
                }
            }
            _ => return Err("unknown evidence".into()),
        }
    }
    let report = summary.ok_or("summary missing")?;
    let old = original.ok_or("old receipt missing")?;
    assert_eq!(definition, Some(json!(old)));
    assert_eq!(report["old_receipt_before"], old);
    assert_eq!(report["old_receipt_after"], old);
    assert!(matched && switched <= 1);
    assert_eq!(decisions, 3);
    assert_eq!(report["replacement_accepted"], switched == 1);
    assert!(requests.contains_key("new-boot"));
    for i in 0..COUNT {
        if (1..COUNT / 2).contains(&i) {
            assert!(requests.contains_key(&format!("same-order/{i}")));
            for j in 0..PEERS {
                assert!(requests.contains_key(&format!("same-order/{i}/peer/{j}")));
            }
        }
        for arm in ["reference", "candidate"] {
            assert!(requests.contains_key(&format!("{arm}/{i}")));
            if (1..COUNT / 2).contains(&i) {
                for j in 0..PEERS {
                    assert!(requests.contains_key(&format!("{arm}/{i}/peer/{j}")));
                }
            }
        }
    }
    // Old + ten noisy + thirty sustained + both arms + their peers + recovery.
    assert_eq!(
        plays.len(),
        1 + 10 + 30 + 2 * usize::from(COUNT) + (3 * PEERS + 1) * usize::from(COUNT / 2 - 1) + 1
    );
    eprintln!(
        "reopened={} decisions={decisions} switches={switched} original_sha256={old}",
        plays.len()
    );
    Ok(())
}
