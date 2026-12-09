//! The original initialized worker backs ordinary nonblocking resident turns.
use super::{ambient_plan, checked_image, initialized_host, Capture};
use crate::{
    body_execution::resident_kernel::PreparedResidentKernel,
    body_execution::{tick_partition, timer_host, BodyRunRequest, CommittedBodyStartup},
    MemberKernelTurn, RunControl, StdHostConfig, ThreadTimer,
};
use conduit_body::{Body, BodyBiographyEvidence, BodyMembership, BodyPlan, BodyWorkset};
use conduit_core::{OfferGeneration, TerminalDisposition};
use conduit_kernel::scheduler::SchedulerStatus;
use std::time::{Duration, Instant};

#[test]
fn ambient_and_member_advance_under_one_body_play_and_retire_on_stop() {
    let (endpoint, weather, start) = super::super::weather_fixture_after_start();
    let (checked, image) = checked_image(endpoint);
    let mut host = initialized_host(&checked, &image, endpoint, false);
    let (_, mut ambient_plan) =
        ambient_plan(&host, conduit_std_offers::AmbientFaceProjection::Home);
    let mut remote = timer_host(StdHostConfig {
        host_id: "fixture/ambient-member".into(),
        boot_id: "boot/ambient-member".into(),
        offer_generation: OfferGeneration(1),
    });
    ambient_plan
        .plots
        .push(tick_partition(&remote, "remote-clock"));
    let workset =
        BodyWorkset::from_plots(ambient_plan.plots.iter().map(|part| part.plot.clone())).unwrap();
    let body = Body::born_with_plots(workset, 1, "sign/ambient-cohort-born".into()).unwrap();
    let (awake, wake) = body.wake(1, "sign/ambient-cohort-wake".into()).unwrap();
    let plan = BodyPlan::seal(&wake, ambient_plan.plots).unwrap();
    let provisional = host.prospective_body_play(&wake, &plan).unwrap();
    let (play, owner_fragments) = host
        .prepare_owner_fragment_complement(&wake, &plan)
        .unwrap();
    assert_eq!(play, provisional);
    assert!(owner_fragments.is_none());
    let control = RunControl::default();
    let mut observer = Capture {
        control: control.clone(),
        current: None,
        repeated: false,
    };
    host.with_resident_source_custody(|host, owners| {
        let request = BodyRunRequest {
            wake: &wake,
            plan: &plan,
            control: &control,
            keyboard: None,
        };
        let mut timer = ThreadTimer;
        let [mut ambient, mut compiler] = owners;
        let baseline = format!("{:?}", host.kernel_resources);
        let mut unstarted = PreparedResidentKernel::prepare(
            host,
            &request,
            &play,
            [ambient.as_deref_mut(), compiler.as_deref_mut()],
            &mut timer,
            None,
            true,
        )
        .unwrap();
        let prepared = format!("{:?}", host.kernel_resources);
        assert_ne!(prepared, baseline);
        assert!(unstarted.abort(&mut remote).is_err());
        assert_eq!(format!("{:?}", host.kernel_resources), prepared);
        unstarted.abort(host).unwrap();
        drop(unstarted);
        assert_eq!(format!("{:?}", host.kernel_resources), baseline);
        let mut resident = PreparedResidentKernel::prepare(
            host,
            &request,
            &play,
            [ambient, compiler],
            &mut timer,
            None,
            true,
        )
        .unwrap();
        assert!(resident
            .advance(
                host,
                &mut timer,
                &control,
                &mut None,
                &mut Some(&mut observer)
            )
            .is_err());
        let mut prepared_member = remote
            .prepare_member_fragments(&wake, &plan, &play, None, &mut timer)
            .unwrap();
        assert_eq!(prepared_member.receipt().global_play, play);
        let coverage = [(remote.advertisement(), prepared_member.receipt())];
        assert!(host
            .acknowledge_member_fragment_preparations(&wake, &plan, &coverage)
            .is_err());
        assert_eq!(host.prospective_body_play(&wake, &plan).unwrap(), play);
        let (acknowledged, started) = host
            .acknowledge_fragment_and_resident_preparations(
                &wake,
                &plan,
                &coverage,
                Some(&resident),
            )
            .unwrap();
        assert_eq!(acknowledged, play);
        let membership = BodyMembership::new(body.body_id.clone()).unwrap();
        let mut history =
            BodyBiographyEvidence::born(body, membership, "ambient-mixed-fixture".into()).unwrap();
        let next = history.records.last().unwrap().sequence + 1;
        history.append_wake(awake, started, next).unwrap();
        let startup = CommittedBodyStartup::from_retained(&history, &plan, &play).unwrap();
        resident.commit(&startup).unwrap();
        assert!(resident.abort(host).is_err());
        let mut member = remote
            .commit_member_fragment_preparation(&mut prepared_member, &plan, &startup)
            .unwrap();
        assert_eq!(member.len(), 1);
        let member_play = member[0].identity().clone();
        let mut member_progressed = false;
        let mut member_cancelled = false;
        start.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            // The original Host is usable each round while the kernel owns
            // the resident reservation and borrows the scoped provider.
            assert!(!host.kernel_resources.is_idle());
            if !member_cancelled {
                let status = member
                    .advance_member_kernel(&mut remote, &member_play, &mut timer, &control)
                    .unwrap();
                member_progressed |= matches!(
                    status,
                    MemberKernelTurn::HostWork
                        | MemberKernelTurn::Scheduler(SchedulerStatus::Progress { .. })
                );
                member_cancelled = matches!(
                    status,
                    MemberKernelTurn::Scheduler(SchedulerStatus::Cancelled)
                );
            }
            if resident
                .advance(
                    host,
                    &mut timer,
                    &control,
                    &mut None,
                    &mut Some(&mut observer),
                )
                .unwrap()
            {
                break;
            }
            assert!(Instant::now() < deadline, "resident Source did not retire");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(member_progressed);
        if !member_cancelled {
            assert!(matches!(
                member
                    .advance_member_kernel(&mut remote, &member_play, &mut timer, &control)
                    .unwrap(),
                MemberKernelTurn::Scheduler(SchedulerStatus::Cancelled),
            ));
        }
        remote
            .release_committed_member_fragments(&mut member)
            .unwrap();
        assert!(remote.kernel_resources.is_idle());
        let result = resident.finish(host, &mut timer).unwrap();
        assert!(matches!(
            result.terminal,
            TerminalDisposition::Cancelled { .. }
        ));
        assert!(result.failure.is_none());
        assert!(result.cleanup_failure.is_none());
    });
    assert!(observer.repeated);
    let current = observer.current.take().unwrap();
    assert_eq!(current.scope().body_play(), &play);
    assert!(current.scope().is_retired());
    assert!(
        host.native_source_worker_inspection()
            .unwrap()
            .idle_backing_is_reserved
    );
    weather.join().unwrap();
}
