use super::*;

fn fixture(standing: bool) -> (std::path::PathBuf, DurableHostRuntime) {
    let (root, owner) = if standing {
        crate::durable_host::owner::standing_service_workset_fixture()
    } else {
        crate::durable_host::owner::service_workset_fixture()
    };
    let mut runtime = DurableHostRuntime::new(
        "std/x86_64/computer".into(),
        "fixture".into(),
        conduit_std_host::StdHost::new(),
    );
    runtime.host = HostSource::Body {
        owner: Box::new(owner),
        root: root.clone(),
        running: None,
    };
    (root, runtime)
}

fn wait_for_started_play(runtime: &mut DurableHostRuntime) -> String {
    let wait = Instant::now() + Duration::from_secs(30);
    loop {
        runtime.progress_owned_body().unwrap();
        let HostSource::Body { owner, .. } = &runtime.host else {
            panic!("expected installed owner");
        };
        if let Some(play) = owner.current_play_id() {
            break play.as_str().to_owned();
        }
        assert!(
            runtime.host.body_is_running(),
            "Play retired before it could be observed: {}",
            owner.truth()["last_execution"]
        );
        assert!(Instant::now() < wait, "standing Play must start");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn clean_deadline_starts_one_additional_play_on_the_same_boot() {
    let (root, mut runtime) = fixture(false);
    let original_boot = runtime.host.advertisement().boot_id.clone();
    let HostSource::Body { owner, .. } = &runtime.host else {
        panic!("expected installed owner");
    };
    let original_body = owner.truth()["biography"]["body_id"].clone();
    runtime
        .start_owned_body_selected(100, None, None, 1, false, false)
        .unwrap();

    let wait = Instant::now() + Duration::from_secs(10);
    // Do not acknowledge Started until the actual service timer has fired.
    std::thread::sleep(Duration::from_millis(200));
    while runtime.body_renewal.is_some() {
        runtime.progress_owned_body().unwrap();
        assert!(Instant::now() < wait, "first Play must retain its deadline");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(runtime.host.body_is_running(), "one renewal must start");
    assert_eq!(runtime.host.advertisement().boot_id, original_boot);
    let HostSource::Body { owner, .. } = &runtime.host else {
        panic!("expected installed owner after renewal");
    };
    assert_eq!(owner.truth()["biography"]["body_id"], original_body);

    while runtime.host.body_is_running() {
        runtime.progress_owned_body().unwrap();
        assert!(Instant::now() < wait, "second Play must finish");
        std::thread::sleep(Duration::from_millis(5));
    }
    runtime.progress_owned_body().unwrap();
    assert!(
        !runtime.host.body_is_running(),
        "no third Play was admitted"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn explicit_lull_disarms_renewal_even_when_deadline_already_requested_stop() {
    let (root, mut runtime) = fixture(false);
    runtime
        .start_owned_body_selected(100, None, None, 1, false, false)
        .unwrap();
    std::thread::sleep(Duration::from_millis(200));
    // A competing deadline may already own the single stop slot. Lull still
    // withdraws the separate authority to start a successor Play.
    assert_eq!(runtime.request_owned_body_lull().unwrap(), (None, true));
    assert!(runtime.body_renewal.is_none());

    let wait = Instant::now() + Duration::from_secs(10);
    while runtime.host.body_is_running() {
        runtime.progress_owned_body().unwrap();
        assert!(Instant::now() < wait, "owner must settle after Lull");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(runtime.body_renewal.is_none());
    runtime.progress_owned_body().unwrap();
    assert!(!runtime.host.body_is_running());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn maintenance_lull_leaves_running_play_at_the_last_outcome_slot() {
    let (root, mut runtime) = fixture(true);
    let HostSource::Body { owner, .. } = &runtime.host else {
        panic!("expected installed owner");
    };
    crate::durable_host::owner::fill_to_last_execution_slot(&root, owner);
    runtime
        .start_owned_body_selected(60_000, None, None, 0, false, false)
        .unwrap();
    let play = wait_for_started_play(&mut runtime);

    assert_eq!(
        runtime
            .request_owned_body_lull_with_reservation(true)
            .unwrap_err(),
        "execution custody capacity exhausted before Play"
    );
    assert_eq!(
        runtime.request_owned_body_lull().unwrap(),
        (Some(play.clone()), true),
        "ordinary Lull must still be able to stop the same Play"
    );
    let wait = Instant::now() + Duration::from_secs(10);
    while runtime.host.body_is_running() {
        runtime.progress_owned_body().unwrap();
        assert!(Instant::now() < wait, "owner must settle after Lull");
        std::thread::sleep(Duration::from_millis(5));
    }
    let HostSource::Body { owner, .. } = &runtime.host else {
        panic!("expected installed owner after Lull");
    };
    assert!(owner.current_play_id().is_none());
    let receipt = &owner.truth()["last_execution"];
    assert_eq!(receipt["play"]["active_play_id"], play);
    assert_eq!(receipt["accepted_stop_request_id"], "owner/service-lull");
    assert_eq!(
        receipt["terminal"]["Cancelled"]["reason"],
        "OperatorRequested"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn standing_contact_can_recheck_a_prepared_peer_during_play() {
    let token = [17; 32];
    let request = || Request::BodyMemberCarrierReceiver {
        protocol: PROTOCOL,
        token: token.to_vec(),
    };
    for prepare_first in [false, true] {
        let (root, mut runtime) = fixture(true);
        let prepared = prepare_first.then(|| {
            let Response::BodyMemberCarrierReceiver { peer, .. } =
                super::super::handle(request(), &token, &mut runtime)
            else {
                panic!("standing contact must prepare on an idle Host");
            };
            peer
        });
        runtime
            .start_owned_body_selected(60_000, None, None, 0, false, false)
            .unwrap();
        let play = wait_for_started_play(&mut runtime);
        match (
            prepared,
            super::super::handle(request(), &token, &mut runtime),
        ) {
            (Some(expected), Response::BodyMemberCarrierReceiver { peer, .. }) => {
                assert_eq!(peer, expected);
            }
            (None, Response::Refused { code, .. }) => {
                assert_eq!(
                    code,
                    "original owner identity has not been explicitly prepared"
                );
            }
            _ => panic!("active lookup must return only the prepared peer"),
        }
        assert_eq!(
            runtime.request_owned_body_lull().unwrap(),
            (Some(play), true)
        );
        let deadline = Instant::now() + Duration::from_secs(10);
        while runtime.host.body_is_running() {
            runtime.progress_owned_body().unwrap();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
