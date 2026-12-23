//! Re-enter the retained conversation without replaying installation.
use super::*;
pub(super) fn install() -> (std::path::PathBuf, Owner, std::net::TcpListener) {
    let (root, prior) = named_fixture("Pete Oakesworth");
    let retained = prior.session.evidence().clone();
    let config = StdHostConfig {
        host_id: prior.host.advertisement().host_id.clone(),
        boot_id: "boot/three-residents".into(),
        offer_generation: conduit_core::OfferGeneration(1),
    };
    drop(prior);
    let weather = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    weather.set_nonblocking(true).unwrap();
    let host = prepare(config, &root, &weather);
    let mut owner = Owner::resume(host, retained.clone()).unwrap();
    owner.restore_execution(&root).unwrap();
    let plots = [
        (
            include_str!("../../../../plots/ambient-home/main.conduit"),
            "ambient-resident",
        ),
        (
            include_str!("../../../../plots/patchbay/main.conduit"),
            "patchbay",
        ),
    ]
    .map(|(text, entry)| {
        let source = crate::plot_source::parse(text).unwrap();
        let expanded = source.expand_named_for_authoring(entry).unwrap();
        (source, expanded)
    });
    let sources = plots.each_ref().map(|(source, plot)| (source, plot));
    owner
        .commit_ready_workset_revision(&root, &retained, &sources)
        .unwrap();
    let prior = state::load(&root).unwrap().unwrap();
    let config = StdHostConfig {
        host_id: owner.host.advertisement().host_id.clone(),
        boot_id: "boot/after-chat-install".into(),
        offer_generation: conduit_core::OfferGeneration(1),
    };
    drop(owner);
    let install = || {
        crate::durable_host::workset_review::WorksetCommand::InstallResidentChat {
            state_dir: root.clone(),
            expected_body: prior.body_id.as_str().into(),
            expected_workload_revision: prior.body.workload_revision,
        }
        .run()
    };
    install().unwrap();
    assert!(install().unwrap_err().contains("exact Body"));
    let owner = crate::durable_host::owner::resume_service(reopen(config, &root), &root).unwrap();
    let current = state::load(&root).unwrap().unwrap();
    assert_eq!(current.body_id, retained.body_id);
    assert_eq!(current.body.workset.len(), 3);
    (root, owner, weather)
}

#[test]
#[ignore = "requires explicitly selected Ollama equipment"]
fn chat_returns_after_lull_and_owner_restart() {
    let (root, mut owner, weather) = install();
    let basis = state::load(&root).unwrap().unwrap();
    let mut wakes = Vec::new();
    for (index, topic) in ["tides", "rainbows", "volcanoes"].into_iter().enumerate() {
        if index == 2 {
            let config = StdHostConfig {
                host_id: owner.host.advertisement().host_id.clone(),
                boot_id: "boot/chat-reentry".into(),
                offer_generation: conduit_core::OfferGeneration(1),
            };
            drop(owner);
            owner =
                crate::durable_host::owner::resume_service(reopen(config, &root), &root).unwrap();
        }
        let mut viewer = Viewer::prepare();
        let mut worker = owner.start_service_run(&root, 60000, false, 0).unwrap();
        let mut pending: Option<reply::Readout> = None;
        let mut completed = 0;
        let until = Instant::now() + Duration::from_secs(70);
        while !worker.progress(&mut owner, &root).unwrap() {
            assert!(Instant::now() < until);
            let _ = weather.accept();
            if let Some(turn) = &mut pending {
                if let Some(text) = turn.progress(&owner, None, &mut viewer) {
                    assert!(!text.trim().is_empty());
                    eprintln!("Wake {index}, {topic}: {text}");
                    completed += 1;
                    pending = None;
                    if completed == 2 {
                        worker.request_lull().unwrap();
                    }
                }
            } else if completed < 2
                && owner.runtime_chat.is_some()
                && owner.current_chat_contribution().unwrap().is_some()
            {
                let wake = owner.session.realization().unwrap().wake.wake_id.clone();
                if completed == 0 {
                    assert!(!wakes.contains(&wake));
                    wakes.push(wake);
                } else {
                    assert_eq!(wakes.last(), Some(&wake));
                }
                let face = owner.local_face_snapshot().unwrap();
                let prompt = if completed == 0 {
                    format!("What causes {topic}? Answer briefly.")
                } else {
                    "Explain that to a child in one sentence.".into()
                };
                pending = Some(reply::Readout::new(send(
                    &mut viewer,
                    &mut owner,
                    &face,
                    &prompt,
                    completed + 1,
                    completed,
                )));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        viewer.close();
        assert_eq!(completed, 2, "{:?}", owner.last_execution);
        assert!(owner.runtime_chat.is_none() && owner.session.realization().is_none());
        let saved = state::load(&root).unwrap().unwrap();
        assert_eq!(saved.body.state, BodyState::Lulled);
        assert_eq!(saved.body_id, basis.body_id);
        assert_eq!(saved.body.workload_revision, basis.body.workload_revision);
        assert_eq!(saved.body.workset, basis.body.workset);
    }
    fs::remove_dir_all(root).unwrap();
}
