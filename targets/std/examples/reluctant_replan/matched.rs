//! Matched, separately authorized pure submissions to both Plans. The
//! unchosen arm is always a diagnostic control. No input is retried.
use super::*;

#[derive(Default)]
struct Cost {
    response: u64,
    all: u64,
    requests: usize,
}
impl Cost {
    fn add(&mut self, sample: &Sample, all: u64) {
        let response = ticks(sample.queue.started(), sample.service.completed());
        assert!(all >= response);
        self.response = self.response.checked_add(response).unwrap();
        self.all = self.all.checked_add(all).unwrap();
        self.requests += 1;
    }
}

pub(super) fn compare_horizon(
    host: &mut StdHost,
    e: &Evaluation<'_>,
    log: &mut Log,
    first: Option<Sample>,
) -> Result<(), Error> {
    let switched = first.is_some();
    let mut old = Cost::default();
    let mut alternative = Cost::default();
    let mut loaded_reference = Cost::default();
    let mut same_order = Cost::default();
    // Request zero includes the entire installed bridge on a switch. Neither
    // arm receives peers for this first request. The oracle has no effects.
    if let Some(sample) = first {
        eprintln!(
            "trial=candidate/0 bounds={}..{}",
            sample.queue.started().ticks(),
            sample.service.completed().ticks()
        );
        alternative.add(
            &sample,
            ticks(sample.queue.started(), sample.service.completed()),
        );
    } else {
        let (sample, total) = trial(host, e, log, "candidate/0", true, false, false)?;
        alternative.add(&sample, total);
    }
    let (sample, total) = trial(host, e, log, "reference/0", false, false, false)?;
    old.add(&sample, total);

    // Alternate order; then remove pressure for the second half without
    // changing either Plan. Each submission is a distinct pure request.
    for i in 1..COUNT {
        let loaded = i < COUNT / 2;
        // Separate the local Back from issuer priority under equal pressure.
        // Alternate which of the reference/control trials runs first.
        let control = |host: &mut StdHost, log: &mut Log, cost: &mut Cost| -> Result<(), Error> {
            let (sample, total) =
                trial(host, e, log, &format!("same-order/{i}"), true, true, true)?;
            cost.add(&sample, total);
            Ok(())
        };
        if loaded && i % 2 == 0 {
            control(host, log, &mut same_order)?;
        }
        for reference in [i % 2 == 1, i % 2 == 0] {
            let arm = if reference { "reference" } else { "candidate" };
            let (sample, total) = trial(
                host,
                e,
                log,
                &format!("{arm}/{i}"),
                !reference,
                loaded,
                false,
            )?;
            if reference {
                old.add(&sample, total);
                if loaded {
                    loaded_reference.add(&sample, total);
                }
            } else {
                alternative.add(&sample, total)
            }
        }
        if loaded && i % 2 == 1 {
            control(host, log, &mut same_order)?;
        }
    }
    assert_eq!(old.requests, usize::from(COUNT));
    assert_eq!(alternative.requests, old.requests);
    let (num, den) = e
        .costs
        .sequential_overhead()
        .upper()
        .seconds()
        .checked_unsigned_ratio()
        .map_err(fail)?;
    let overhead = i128::try_from(
        num.checked_mul(1_000_000_000)
            .ok_or("time overflow")?
            .div_ceil(den),
    )?;
    let net = |a: u64, b: u64| i128::from(a) - i128::from(b) - overhead;
    // This charge belongs to the switch scenario. A keep decision did
    // not install the candidate or pay an additional replacement cost.
    let row = json!({"case":"matched","switched":switched,"selected_arm":if switched {"candidate"} else {"reference"},"requests_per_arm":COUNT,
        "same_order_loaded_requests":same_order.requests,"loaded_reference_ns":loaded_reference.response,"same_order_loaded_ns":same_order.response,
        "generic_peers_per_arm":(usize::from(COUNT/2)-1)*PEERS,
        "candidate_switch_upper_ns":overhead,"reference_ns":old.response,"candidate_ns":alternative.response,
        "foreground_net_ns":net(old.response,alternative.response),
        "reference_including_peers_ns":old.all,"candidate_including_peers_ns":alternative.all,
        "serial_net_ns":net(old.all,alternative.all)});
    log.row(&row)?;
    eprintln!("{row}");
    Ok(())
}
