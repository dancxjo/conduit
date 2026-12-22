//! The joined control actor owns the actual preparation through positive abort.
use super::*;

#[test]
fn authenticated_fragment_prepare_keeps_exact_custody_until_abort() {
    let mut f = hosted_fragment_fixture();
    let scope = f.session.realization().unwrap();
    let wake = scope.wake.clone();
    let plan = scope.plan.clone();
    let global_play = f.challenge.global_play.clone();
    let id = f.wire_session.id;
    let prepare = || Command::PrepareFragments {
        session_id: id,
        wake: Box::new(wake.clone()),
        plan: Box::new(plan.clone()),
        global_play: global_play.clone(),
    };
    assert!(f.runtime.startup_member_command(prepare()).is_err());
    authenticate(&mut f);
    let request = serde_json::to_vec(&serde_json::json!({
        "kind": "startup-member", "protocol": 1, "command": prepare()
    }))
    .unwrap();
    let response = crate::host_rendezvous::wire_fixture_exchange(&request, |command| {
        f.runtime.startup_member_command(command)
    })
    .unwrap();
    preflight::reply(&response).unwrap();
    let mut envelope: serde_json::Value = serde_json::from_slice(&response).unwrap();
    let reply: Reply = serde_json::from_value(envelope["reply"].take()).unwrap();
    let Reply::FragmentsPrepared { receipt } = reply else {
        panic!("actual fragment preparation receipt required");
    };
    assert_eq!(receipt.global_play, global_play);
    assert_eq!(receipt.host_id, f.runtime.host.advertisement().host_id);
    let [fragment] = receipt.fragments.as_slice() else {
        panic!("expected one exact local fragment");
    };
    let original = &plan.plots[0].plan.fragments[0];
    assert_eq!(fragment.fragment_id, original.fragment_id);
    assert_eq!(fragment.play.plan_id, original.plan_id);
    assert_eq!(
        f.runtime
            .startup_member
            .as_ref()
            .unwrap()
            .fragments
            .as_ref()
            .unwrap()
            .fragment(&original.fragment_id)
            .unwrap()
            .identity(),
        &fragment.play,
    );
    assert!(f.runtime.startup_member_custody_retained());
    assert!(f.runtime.startup_member_command(prepare()).is_err());
    let stale = BodyPlayIdentity::bind(&plan, global_play.play_sequence + 1);
    assert!(f
        .runtime
        .startup_member_command(Command::AbortFragments {
            session_id: id,
            global_play: stale,
        })
        .is_err());
    assert!(f.runtime.startup_member_custody_retained());
    assert!(matches!(
        f.runtime.startup_member_command(Command::AbortFragments {
            session_id: id,
            global_play: global_play.clone(),
        }).unwrap(),
        Reply::FragmentsAborted { session_id, global_play: reported }
            if session_id == id && reported == global_play
    ));
    assert!(!f.runtime.startup_member_custody_retained());
    let replacement = f.runtime.host.prepare_remote_fragment(original).unwrap();
    assert_ne!(replacement.identity(), &fragment.play);
    f.runtime.host.release_remote_fragment(replacement).unwrap();
}

#[test]
fn selected_image_fragment_prepare_refuses_unsupported_remote_shape() {
    let mut f = fixture();
    authenticate(&mut f);
    let scope = f.session.realization().unwrap();
    let result = f.runtime.startup_member_command(Command::PrepareFragments {
        session_id: f.wire_session.id,
        wake: Box::new(scope.wake.clone()),
        plan: Box::new(scope.plan.clone()),
        global_play: f.challenge.global_play.clone(),
    });
    assert!(
        matches!(result, Err(error) if error.contains("remote fragment exceeds the installed std kernel profile"))
    );
    assert!(!f.runtime.startup_member_custody_retained());
    let play = f.challenge.global_play.clone();
    let id = f.wire_session.id;
    let wrong = BodyPlayIdentity::bind(&scope.plan, play.play_sequence + 1);
    assert!(f
        .runtime
        .startup_member_command(Command::AbortFragments {
            session_id: id,
            global_play: wrong,
        })
        .is_err());
    assert!(matches!(
        f.runtime.startup_member_command(Command::AbortFragments {
            session_id: id,
            global_play: play.clone(),
        }).unwrap(),
        Reply::FragmentsAborted { session_id, global_play } if session_id == id && global_play == play
    ));
    assert!(f.runtime.startup_member.is_none());
}

#[test]
fn authenticated_fragment_commit_requires_exact_preparation_and_retained_started() {
    let mut f = hosted_fragment_fixture();
    authenticate(&mut f);
    let scope = f.session.realization().unwrap();
    let original = scope.plan.plots[0].plan.fragments[0].clone();
    let id = f.wire_session.id;
    let global_play = f.challenge.global_play.clone();
    let Reply::FragmentsPrepared { receipt } = f
        .runtime
        .startup_member_command(Command::PrepareFragments {
            session_id: id,
            wake: Box::new(scope.wake.clone()),
            plan: Box::new(scope.plan.clone()),
            global_play: global_play.clone(),
        })
        .unwrap()
    else {
        panic!("fragment preparation receipt required");
    };
    let confirm = |receipt| Command::ConfirmFragmentCords {
        session_id: id,
        receipt,
    };
    let pin = f
        .runtime
        .birth_root
        .as_ref()
        .unwrap()
        .join("body/member-contact.json");
    let retained = std::fs::read(&pin).unwrap();
    std::fs::remove_file(&pin).unwrap();
    let refused = f.runtime.startup_member_command(confirm(receipt.clone()));
    std::fs::write(&pin, retained).unwrap();
    let Err(error) = refused else {
        panic!("Cord readiness accepted a removed owner pin");
    };
    assert!(error.contains("owner pin is unavailable"), "{error}");

    let mut foreign_readiness = receipt.clone();
    foreign_readiness.fragments[0].play.play_sequence += 1;
    assert!(f
        .runtime
        .startup_member_command(confirm(foreign_readiness))
        .is_err());
    assert!(matches!(
        f.runtime.startup_member_command(confirm(receipt.clone())).unwrap(),
        Reply::FragmentCordsReady { receipt: ready } if ready == receipt
    ));
    let advance = |receipt| Command::AdvanceFragmentCords {
        session_id: id,
        receipt,
    };
    assert!(f
        .runtime
        .startup_member_command(advance(receipt.clone()))
        .is_err());
    let drive = |receipt| Command::DriveFragments {
        session_id: id,
        receipt,
    };
    assert!(f
        .runtime
        .startup_member_command(drive(receipt.clone()))
        .is_err());
    let release = |receipt| Command::ReleaseCompletedFragments {
        session_id: id,
        receipt,
    };
    assert!(f
        .runtime
        .startup_member_command(release(receipt.clone()))
        .is_err());
    let commit = |receipt, biography| Command::CommitFragments {
        session_id: id,
        receipt,
        biography,
    };
    assert!(f
        .runtime
        .startup_member_command(commit(
            receipt.clone(),
            Box::new(f.session.evidence().clone())
        ))
        .is_err());
    let (play, wake) = f
        .owner
        .acknowledge_member_fragment_preparations(
            &scope.wake,
            &scope.plan,
            &[(f.runtime.host.advertisement(), &receipt)],
        )
        .unwrap();
    f.session
        .started(
            &f.identity.peer().host_id,
            &f.identity.peer().boot_id,
            play,
            wake,
        )
        .unwrap();
    let biography = Box::new(f.session.evidence().clone());
    let mut foreign = receipt.clone();
    foreign.fragments[0].play.play_sequence += 1;
    assert!(f
        .runtime
        .startup_member_command(commit(foreign, biography.clone()))
        .is_err());
    assert!(matches!(
        f.runtime.startup_member_command(commit(receipt.clone(), biography.clone())).unwrap(),
        Reply::FragmentsCommitted { receipt: actual } if actual == receipt
    ));
    assert!(f
        .runtime
        .startup_member_command(confirm(receipt.clone()))
        .is_err());
    assert!(f.runtime.startup_member_custody_retained());
    #[cfg(unix)]
    {
        let mut foreign = receipt.clone();
        foreign.fragments[0].play.play_sequence += 1;
        assert!(f.runtime.startup_member_command(advance(foreign)).is_err());
        assert!(matches!(
            f.runtime.startup_member_command(advance(receipt.clone())).unwrap(),
            Reply::FragmentCordProgress { receipt: actual, ready: true } if actual == receipt
        ));
    }
    #[cfg(unix)]
    {
        let mut foreign = receipt.clone();
        foreign.fragments[0].play.play_sequence += 1;
        assert!(f.runtime.startup_member_command(drive(foreign)).is_err());
        assert!(matches!(
            f.runtime.startup_member_command(drive(receipt.clone())).unwrap(),
            Reply::FragmentRunProgress { receipt: actual, progress }
                if actual == receipt && progress.progressed && !progress.kernels_drained && !progress.pressured
        ));
        let pin = f
            .runtime
            .birth_root
            .as_ref()
            .unwrap()
            .join("body/member-contact.json");
        let retained = std::fs::read(&pin).unwrap();
        std::fs::remove_file(&pin).unwrap();
        match f.runtime.startup_member_command(drive(receipt.clone())) {
            Err(error) => assert!(error.contains("owner pin is unavailable"), "{error}"),
            Ok(_) => panic!("Drive accepted a removed owner pin"),
        }
        std::fs::write(&pin, retained).unwrap();
    }
    assert!(f
        .runtime
        .startup_member_command(release(receipt.clone()))
        .is_err());
    let actor = f.runtime.startup_member.as_ref().unwrap();
    assert_eq!(
        actor.active_fragments.as_ref().unwrap()[0].identity(),
        &receipt.fragments[0].play
    );
    assert!(f
        .runtime
        .startup_member_command(commit(receipt.clone(), biography))
        .is_err());
    assert!(f
        .runtime
        .startup_member_command(Command::AbortFragments {
            session_id: id,
            global_play
        })
        .is_err());
    let authenticated = std::mem::replace(
        &mut f.runtime.startup_member.as_mut().unwrap().authentication,
        Authentication::Failed,
    );
    assert!(f
        .runtime
        .startup_member_command(Command::BeginResume {
            session: Box::new(f.wire_session.clone()),
            challenge: Box::new(f.challenge.clone()),
        })
        .is_err());
    assert!(f.runtime.startup_member_custody_retained());
    f.runtime.startup_member.as_mut().unwrap().authentication = authenticated;
    let mut wrong = receipt.clone();
    wrong.fragments[0].play.play_sequence += 1;
    assert!(f
        .runtime
        .startup_member_command(Command::CancelFragments {
            session_id: id,
            receipt: wrong
        })
        .is_err());
    assert!(f.runtime.startup_member_custody_retained());
    assert!(matches!(
        f.runtime.startup_member_command(Command::CancelFragments {
            session_id: id,
            receipt: receipt.clone(),
        }).unwrap(),
        Reply::FragmentsCancelled { receipt: cancelled } if cancelled == receipt
    ));
    assert!(!f.runtime.startup_member_custody_retained());
    let replacement = f.runtime.host.prepare_remote_fragment(&original).unwrap();
    assert_ne!(replacement.identity(), &receipt.fragments[0].play);
    f.runtime.host.release_remote_fragment(replacement).unwrap();
}

#[test]
fn authenticated_context_commit_publishes_exact_retained_play() {
    let mut f = context_fixture();
    authenticate(&mut f);
    let scope = f.session.realization().unwrap();
    let plan = scope.plan.clone();
    let id = f.wire_session.id;
    let ad = f.runtime.host.advertisement().clone();
    let Reply::FragmentsPrepared { receipt } = f
        .runtime
        .startup_member_command(Command::PrepareFragments {
            session_id: id,
            wake: Box::new(scope.wake.clone()),
            plan: Box::new(plan.clone()),
            global_play: f.challenge.global_play.clone(),
        })
        .unwrap()
    else {
        panic!("preparation")
    };
    assert!(receipt
        .preflight_context(&plan, f.session.evidence())
        .is_err());
    let (play, wake) = f
        .owner
        .acknowledge_member_fragment_preparations(&scope.wake, &plan, &[(&ad, &receipt)])
        .unwrap();
    f.session
        .started(
            &f.identity.peer().host_id,
            &f.identity.peer().boot_id,
            play.clone(),
            wake,
        )
        .unwrap();
    let evidence = f.session.evidence();
    receipt.preflight_context(&plan, evidence).unwrap();
    let context = BodyConversationContext::from_retained_startup(evidence, &plan, &play).unwrap();
    // Both routes must agree on the first Play when neither has observed a lease.
    let active = f.session.realization().unwrap();
    let clock = HostPresenceClock::new(
        active.wake.wake_id.as_str().into(),
        HostPresenceClockScale::Milliseconds,
        1,
        0,
    )
    .unwrap();
    let presence = HostPresenceTable::new(evidence.body_id.clone(), clock, 30_000).unwrap();
    let owner_context = BodyConversationContext::from_current_body_plan_truth(
        &evidence.friendly_name,
        &evidence.body,
        &active.wake,
        &presence,
        &active.plan,
        &[],
        1,
    )
    .unwrap();
    assert_eq!(context, owner_context);
    assert_eq!(context.display_name, evidence.friendly_name);
    assert_eq!(context.current_plan_id.as_ref(), Some(&plan.plan_id));
    assert_eq!(context.active_play_id.as_ref(), Some(&play.active_play_id));
    assert_eq!(context.basis.revision, 1);
    assert!(context.hosts.is_empty());
    let mut stale = play;
    stale.play_sequence += 1;
    assert!(BodyConversationContext::from_retained_startup(evidence, &plan, &stale).is_err());
    assert!(matches!(
        f.runtime
            .startup_member_command(Command::CommitFragments {
                session_id: id,
                receipt: receipt.clone(),
                biography: Box::new(evidence.clone()),
            })
            .unwrap(),
        Reply::FragmentsCommitted { .. }
    ));
    let source = f.runtime.host.body_conversation_context_source().unwrap();
    assert_eq!(
        source.replace(&context).unwrap(),
        conduit_std_host::BodyConversationContextReplacement::Coalesced
    );
    assert_eq!(f.runtime.host.advertisement(), &ad);
    #[cfg(unix)]
    {
        assert!(matches!(
            f.runtime
                .startup_member_command(Command::AdvanceFragmentCords {
                    session_id: id,
                    receipt: receipt.clone(),
                })
                .unwrap(),
            Reply::FragmentCordProgress { ready: true, .. }
        ));
        // The selected Plot has only one Gear, the context Source.
        for _ in 0..8 {
            let reply = f
                .runtime
                .startup_member_command(Command::DriveFragments {
                    session_id: id,
                    receipt: receipt.clone(),
                })
                .unwrap();
            assert!(matches!(reply, Reply::FragmentRunProgress { .. }));
            let actor = f.runtime.startup_member.as_ref().unwrap();
            let signs = actor.active_fragments.as_ref().unwrap()[0]
                .runtime()
                .kernel_signs();
            if signs
                .events()
                .any(|e| e.kind == conduit_kernel::KernelEventKind::HostCallCompleted)
            {
                return;
            }
        }
        panic!("the committed context Source never completed its Host Call");
    }
}
