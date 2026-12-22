use super::*;
use conduit_body::Body;
use conduit_core::SignId;

fn resident(workload: &ReviewedPeteWorkload, role: PeteWorkloadRole) -> &PeteResidentPlot {
    workload
        .resident_plots
        .iter()
        .find(|resident| resident.role == role)
        .unwrap()
}

#[test]
fn pete_birth_uses_five_ordinary_non_actuating_plots_without_seed_privilege() {
    let workload = reviewed_pete_workload().unwrap();
    assert_eq!(workload.initial.len(), 5);
    assert!(!workload.initial.contains(&workload.navigation));
    assert!(workload
        .resident_plots
        .iter()
        .filter(|resident| !resident.may_request_motion)
        .all(|resident| workload.initial.contains(&resident.plot)));

    let body =
        Body::born_with_plots(workload.initial.clone(), 8, SignId::from("pete/body-born")).unwrap();
    assert_eq!(body.workload_revision, 0);
    assert_eq!(body.workset, workload.initial);

    let with_navigation = workload.with_navigation().unwrap();
    assert_eq!(with_navigation.len(), 6);
    assert!(with_navigation.contains(&workload.navigation));
    let body_identity = body.body_id.clone();
    let embodied = body
        .admit_plot(
            workload.navigation.clone(),
            SignId::from("pete/navigation-admitted"),
        )
        .unwrap();
    assert_eq!(embodied.body_id, body_identity);
    assert_eq!(embodied.workset, with_navigation);
    assert_eq!(embodied.workload_revision, 1);
}

#[test]
fn exact_plot_requirements_and_reused_non_pete_plots_are_inspectable() {
    let workload = reviewed_pete_workload().unwrap();
    let requires = |role, kind: &str| {
        resident(&workload, role)
            .required_kinds
            .iter()
            .any(|required| required.as_str() == kind)
    };
    assert!(requires(
        PeteWorkloadRole::Situation,
        "pete/situation-select"
    ));
    assert!(requires(
        PeteWorkloadRole::AutobiographicalMemory,
        "pete/store-selected-memory"
    ));
    assert!(requires(
        PeteWorkloadRole::HistoricalIndex,
        "history/bounded-typed"
    ));
    assert!(requires(
        PeteWorkloadRole::Conversation,
        "house/context-to-prompt"
    ));
    assert!(requires(PeteWorkloadRole::Conversation, "llm/generate"));
    assert!(requires(
        PeteWorkloadRole::Homeostasis,
        "pete/assemble-homeostasis"
    ));
    let homeostasis = resident(&workload, PeteWorkloadRole::Homeostasis);
    assert!(requires(
        PeteWorkloadRole::Homeostasis,
        "pete/project-homeostasis-power"
    ));
    assert!(homeostasis
        .required_kinds
        .iter()
        .any(|kind| kind.as_str().starts_with("conduitese/pure-expression/")));
    assert!(!requires(
        PeteWorkloadRole::Homeostasis,
        "pete/reduce-homeostasis"
    ));
    assert!(requires(
        PeteWorkloadRole::Navigation,
        "navigation/route-grid4"
    ));
    assert!(requires(
        PeteWorkloadRole::Navigation,
        "navigation/local-control"
    ));
    assert!(resident(&workload, PeteWorkloadRole::Navigation).may_request_motion);
    assert!(!resident(&workload, PeteWorkloadRole::Conversation).may_request_motion);
}

#[test]
fn authored_meaning_has_no_deployment_role_or_mechanism_facts() {
    for source in [
        PETE_SITUATION_PLOT_SOURCE,
        PETE_MEMORY_PLOT_SOURCE,
        BOUNDED_TYPED_HISTORY_PLOT_SOURCE,
        HOUSE_CONVERSATION_PLOT_SOURCE,
        BOUNDED_NAVIGATION_PLOT_SOURCE,
        HOMEOSTASIS_PLOT_SOURCE,
    ] {
        for forbidden in [
            "forebrain",
            "motherbrain",
            "Brainstem",
            "WebSerial",
            "WebUSB",
            "/dev/",
            "Create opcode",
            "implementation-id",
        ] {
            assert!(
                !source.contains(forbidden),
                "authored plot contains {forbidden}"
            );
        }
    }
}

#[test]
fn no_motion_profiles_remain_useful_and_attended_motion_fails_closed() {
    let workload = reviewed_pete_workload().unwrap();
    let observation = workload
        .for_profile(PeteWorkloadProfile::ObservationOnly, false, false)
        .unwrap();
    assert_eq!(observation.len(), 4);
    assert!(!observation.contains(&workload.navigation));

    let conversational = workload
        .for_profile(PeteWorkloadProfile::Conversational, false, false)
        .unwrap();
    assert_eq!(conversational, workload.initial);
    assert!(!conversational.contains(&workload.navigation));

    assert_eq!(
        workload.for_profile(PeteWorkloadProfile::EmbodiedAttended, false, false),
        Err(PeteWorkloadRefusal::MotionUnavailable)
    );
    assert_eq!(
        workload.for_profile(PeteWorkloadProfile::EmbodiedAttended, true, false),
        Err(PeteWorkloadRefusal::AuthorityAbsent)
    );
    assert_eq!(
        workload
            .for_profile(PeteWorkloadProfile::EmbodiedAttended, true, true)
            .unwrap()
            .len(),
        6
    );
}
