use super::*;

#[test]
fn admitted_standing_pcm_reuses_one_provider_until_cancelled() {
    let _process = microphone_process();
    let (root, mut host, plan) = capture_plan(
        r#"#!/bin/sh
for arg in "$@"; do [ "$arg" != --samples ] || exit 88; done
printf '%s\n' "$$" >> "$(dirname "$0")/provider-pid"
exec cat /dev/zero
"#,
        "capture",
        AlsaMicrophoneFormat::AlsaPlug,
        CaptureMode::Standing,
    );
    let fragment = &plan.fragments[0];
    assert_eq!(
        fragment.completion_policy,
        conduit_core::PlanCompletionPolicy::Live
    );
    let mut remote = host.prepare_remote_fragment(fragment).unwrap();
    assert!(!root.join("provider-pid").exists());
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut count = 0;
    while count < 256 {
        assert!(Instant::now() < deadline);
        if let Some(request) = remote.next_host_request() {
            let work = remote.host_request_view(request).unwrap();
            if work.contract_id.as_str() == conduit_std_offers::MICROPHONE_PCM_OPERATION {
                assert_eq!(request.request.0, count);
                assert!(host
                    .complete_remote_microphone_host_call(&mut remote, request, || false)
                    .unwrap());
                count += 1;
            } else {
                assert!(remote.complete_portable_host_call(request).unwrap());
            }
        } else {
            assert_ne!(
                remote.step().unwrap(),
                conduit_kernel::scheduler::SchedulerStatus::Drained
            );
        }
    }
    let pid = fs::read_to_string(root.join("provider-pid")).unwrap();
    assert_eq!(pid.lines().count(), 1);
    remote.cancel().unwrap();
    host.release_remote_fragment(remote).unwrap();
    assert!(!Path::new("/proc").join(pid.trim()).exists());
    fs::remove_dir_all(root).unwrap();
}
