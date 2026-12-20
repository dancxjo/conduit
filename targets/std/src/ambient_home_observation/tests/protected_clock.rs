//! Real local civil observations through the funded member kernel.
use super::{ambient_plan_with_body, checked_image_for, initialized_host};
use crate::{body_execution::CommittedBodyStartup, RunControl, RunControlRequestId, ThreadTimer};
use conduit_body::{BodyBiographyEvidence, BodyMembership};
use conduit_std_offers::AmbientFaceProjection;
use std::time::{Duration, Instant};

#[test]
fn protected_member_clock_repeats_in_one_wake_and_releases_its_worker() {
    protected_ambient_repeats(
        AmbientFaceProjection::Clock,
        conduit_std_offers::AMBIENT_CLOCK_FACE_IMPLEMENTATION,
    );
}

#[test]
fn protected_member_home_repeats_in_one_wake_and_releases_its_worker() {
    protected_ambient_repeats(
        AmbientFaceProjection::Home,
        conduit_std_offers::AMBIENT_HOME_FACE_IMPLEMENTATION,
    );
}

fn protected_ambient_repeats(projection: AmbientFaceProjection, implementation: &str) {
    let (endpoint, weather, allow_weather) = super::super::weather_fixture_after_start();
    let (checked, image) = checked_image_for(endpoint, projection);
    let mut host = initialized_host(&checked, &image, endpoint, false);
    let ((body, awake), wake, plan) = ambient_plan_with_body(&host, projection);
    let fragment = &plan.plots[0].plan.fragments[0];
    let projector = fragment
        .placements
        .iter()
        .find(|placement| placement.implementation_id.as_str() == implementation)
        .unwrap();
    let mut prepared = host
        .prepare_owner_fragments(&wake, &plan, &mut ThreadTimer)
        .unwrap();
    assert!(host.native_source_worker_inspection().is_none());
    let child = prepared.receipt().fragments[0].play.clone();
    let advertisement = host.advertisement().clone();
    let (play, started_wake) = host
        .acknowledge_member_fragment_preparations(
            &wake,
            &plan,
            &[(&advertisement, prepared.receipt())],
        )
        .unwrap();
    let membership = BodyMembership::new(body.body_id.clone()).unwrap();
    let mut history = BodyBiographyEvidence::born(body, membership, "Clock proof".into()).unwrap();
    let sequence = history.records.last().unwrap().sequence + 1;
    history.append_wake(awake, started_wake, sequence).unwrap();
    let startup = CommittedBodyStartup::from_retained(&history, &plan, &play).unwrap();
    let mut active = host
        .commit_member_fragment_preparation(&mut prepared, &plan, &startup)
        .unwrap();
    allow_weather.send(()).unwrap();

    let control = RunControl::default();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut last: Option<crate::body_execution::CommittedFaceContribution> = None;
    let mut repeated = false;
    while !repeated && Instant::now() < deadline {
        active
            .advance_member_kernel(&mut host, &child, &mut ThreadTimer, &control)
            .unwrap();
        if let Some(face) = active[0].runtime_mut().take_member_clock_face() {
            assert_eq!(face.scope().body_play(), &play);
            assert_eq!(face.scope().placement(), &projector.placement_id);
            assert_eq!(face.scope().fragment(), &fragment.fragment_id);
            assert!(!face.scope().is_retired());
            assert!(face
                .fragment()
                .properties
                .iter()
                .any(|property| { property.name == "local-date-time" }));
            if let Some(previous) = last.replace(face) {
                assert!(previous.request() < last.as_ref().unwrap().request());
                repeated = true;
            }
        }
        std::thread::park_timeout(Duration::from_millis(1));
    }
    assert!(
        repeated,
        "selected clock committed fewer than two observations"
    );
    control
        .request_stop(RunControlRequestId::new("fixture/clock-member-stop").unwrap())
        .unwrap();
    let stop_deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let turn = active
            .advance_member_kernel(&mut host, &child, &mut ThreadTimer, &control)
            .unwrap();
        if turn
            == crate::MemberKernelTurn::Scheduler(
                conduit_kernel::scheduler::SchedulerStatus::Cancelled,
            )
        {
            break;
        }
        assert!(
            Instant::now() < stop_deadline,
            "member clock did not settle"
        );
        std::thread::park_timeout(Duration::from_millis(1));
    }
    host.release_committed_member_fragments(&mut active)
        .unwrap();
    assert!(last.unwrap().scope().is_retired());
    assert!(
        host.native_source_worker_inspection()
            .unwrap()
            .idle_backing_is_reserved
    );
    weather.join().unwrap();
}
