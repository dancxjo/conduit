//! Verify the same evidence and decision across both installed Plans.
use crate::installed;
use conduit_core::*;
use conduit_std_host::ExternalForeInput;

pub(super) fn run(
    case: &mut installed::Case,
    input: &[ExternalForeInput],
    port: &str,
    expected: bool,
) -> bool {
    assert_eq!(
        case.previous.checked_plot_id,
        case.candidate.checked_plot_id
    );
    assert_ne!(
        case.previous.fragments[0].placements[0].implementation_id,
        case.candidate.fragments[0].placements[0].implementation_id
    );
    let mut decision = None;
    for plan in [&case.previous, &case.candidate] {
        let mut outputs = installed::Outputs::default();
        let report = case
            .host
            .run_external_plot_to(
                plan.fragments[0].clone(),
                input,
                &mut outputs,
                &mut std::io::sink(),
                &mut installed::NoTimer,
            )
            .unwrap();
        assert!(matches!(
            report.observations.last().map(|item| &item.kind),
            Some(ObservationKind::PlanTerminal {
                disposition: TerminalDisposition::Completed
            })
        ));
        let [delivery] = outputs.0.as_slice() else {
            panic!("one policy decision")
        };
        assert_eq!(delivery.front_port_id.as_str(), port);
        assert_eq!(delivery.track, ConnectionTrack::Payload);
        let eligible = InfoBool::decode(&delivery.bytes).unwrap().get();
        assert_eq!(eligible, expected);
        decision = Some(eligible);
    }
    decision.unwrap()
}
