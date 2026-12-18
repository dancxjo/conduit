//! Deliver selected speech segments on their bounded live Fore.
use crate::{
    BodyLiveForeAdmission, BodyLiveForeQueue, ExternalForeInput, ExternalForeOutputAdapter,
    RunControl, RunControlRequestId, StdHost, StdRunReport, TimerAdapter,
};
use conduit_core::PlanFragment;

pub(super) fn run<T: TimerAdapter>(
    host: &mut StdHost,
    fragment: PlanFragment,
    inputs: &[ExternalForeInput],
    output: &mut dyn ExternalForeOutputAdapter,
    timer: &mut T,
    control: &RunControl,
) -> Result<StdRunReport, String> {
    let maximum_items = u16::try_from(inputs.len())
        .map_err(|_| "spoken segment count exceeds its admitted bound")?;
    let queue = BodyLiveForeQueue::for_local_unseeded_flow_fragment(
        &fragment,
        "segments",
        control.clone(),
        1,
        maximum_items,
    )?;
    let stop = RunControlRequestId::new("spoken-mask/segment-ingress-failed")?;
    std::thread::scope(|scope| {
        let producer = std::thread::Builder::new()
            .name("spoken-mask-segments".into())
            .spawn_scoped(scope, || match feed(&queue, inputs, control) {
                Err(_) if control.stop_requested() || queue.status().play_terminal => Ok(()),
                Err(error) => {
                    let _ = control.request_stop(stop);
                    Err(error)
                }
                Ok(()) => Ok(()),
            })
            .map_err(|error| format!("start selected speech segment producer: {error}"))?;
        let result = host.run_external_plot_live_to(
            fragment,
            &queue,
            output,
            &mut std::io::sink(),
            timer,
            control,
        );
        let supplied = producer
            .join()
            .map_err(|_| "selected speech segment producer panicked")?;
        let report = result?;
        supplied?;
        Ok(report)
    })
}

fn feed(
    queue: &BodyLiveForeQueue,
    inputs: &[ExternalForeInput],
    control: &RunControl,
) -> Result<(), String> {
    for (index, input) in inputs.iter().enumerate() {
        loop {
            let observed = control.activity_generation();
            match queue.submit(&input.bytes)? {
                BodyLiveForeAdmission::Accepted { sequence } if sequence == index as u64 => break,
                BodyLiveForeAdmission::Accepted { .. } => {
                    return Err("selected speech segment sequence changed".into());
                }
                BodyLiveForeAdmission::Full => control.wait_for_activity_or_stop(observed),
            }
        }
    }
    queue.close()
}
