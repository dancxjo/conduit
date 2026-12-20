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
    assert!(
        f.runtime
            .startup_member_command(Command::AbortFragments {
                session_id: id,
                global_play: stale,
            })
            .is_err()
    );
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
    assert!(
        f.runtime
            .startup_member_command(Command::AbortFragments {
                session_id: id,
                global_play: wrong,
            })
            .is_err()
    );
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
    let mut foreign_readiness = receipt.clone();
    foreign_readiness.fragments[0].play.play_sequence += 1;
    assert!(
        f.runtime
            .startup_member_command(confirm(foreign_readiness))
            .is_err()
    );
    assert!(matches!(
        f.runtime.startup_member_command(confirm(receipt.clone())).unwrap(),
        Reply::FragmentCordsReady { receipt: ready } if ready == receipt
    ));
    let advance = |receipt| Command::AdvanceFragmentCords {
        session_id: id,
        receipt,
    };
    assert!(
        f.runtime
            .startup_member_command(advance(receipt.clone()))
            .is_err()
    );
    let drive = |receipt| Command::DriveFragments {
        session_id: id,
        receipt,
    };
    assert!(
        f.runtime
            .startup_member_command(drive(receipt.clone()))
            .is_err()
    );
    let release = |receipt| Command::ReleaseCompletedFragments {
        session_id: id,
        receipt,
    };
    assert!(
        f.runtime
            .startup_member_command(release(receipt.clone()))
            .is_err()
    );
    let commit = |receipt, biography| Command::CommitFragments {
        session_id: id,
        receipt,
        biography,
    };
    assert!(
        f.runtime
            .startup_member_command(commit(
                receipt.clone(),
                Box::new(f.session.evidence().clone())
            ))
            .is_err()
    );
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
    assert!(
        f.runtime
            .startup_member_command(commit(foreign, biography.clone()))
            .is_err()
    );
    assert!(matches!(
        f.runtime.startup_member_command(commit(receipt.clone(), biography.clone())).unwrap(),
        Reply::FragmentsCommitted { receipt: actual } if actual == receipt
    ));
    assert!(
        f.runtime
            .startup_member_command(confirm(receipt.clone()))
            .is_err()
    );
    assert!(f.runtime.startup_member_custody_retained());
    let now = crate::durable_host::current_time_millis().unwrap();
    let actor = f.runtime.startup_member.as_mut().unwrap();
    let Authentication::Authenticated(original_challenge) = &mut actor.authentication else {
        panic!("committed member must have authenticated custody");
    };
    // Place the already committed fixture near its lease boundary without a
    // wall-clock sleep. The replacement still goes through both real signatures.
    original_challenge.federation.expires_at_millis = now + 5_000;
    **original_challenge = (**original_challenge).clone().bind_session().unwrap();
    let original_challenge = original_challenge.clone();
    let original_budget = actor.remaining_frames;
    let response = f
        .runtime
        .startup_member_command(Command::BeginRefresh { session_id: id })
        .unwrap();
    let Reply::Challenge {
        session_id,
        challenge,
        ..
    } = response
    else {
        panic!("member-issued refresh challenge required");
    };
    assert_eq!(session_id, id);
    assert_eq!(challenge.global_play, original_challenge.global_play);
    assert_eq!(
        challenge.transport_binding_sha256,
        original_challenge.transport_binding_sha256
    );
    assert_ne!(
        challenge.federation.nonce,
        original_challenge.federation.nonce
    );
    assert!(
        challenge.federation.expires_at_millis > original_challenge.federation.expires_at_millis
    );
    assert!(
        f.runtime
            .startup_member_command(Command::BeginRefresh { session_id: id })
            .is_err()
    );

    let now = crate::durable_host::current_time_millis().unwrap();
    let signature = f.identity.sign_startup_challenge(&challenge, now).unwrap();
    let mut foreign = challenge.clone();
    foreign.global_play.play_sequence += 1;
    assert!(
        f.runtime
            .startup_member_command(Command::Refresh {
                session_id: id,
                challenge: foreign,
                owner_signature: Signature(signature),
            })
            .is_err()
    );
    #[cfg(unix)]
    {
        assert!(matches!(
            f.runtime.startup_member_command(advance(receipt.clone())).unwrap(),
            Reply::FragmentCordProgress { receipt: actual, ready: true } if actual == receipt
        ));
        assert!(matches!(
            f.runtime.startup_member_command(drive(receipt.clone())).unwrap(),
            Reply::FragmentRunProgress { receipt: actual, progress }
                if actual == receipt && progress.progressed && !progress.kernels_drained && !progress.pressured
        ));
    }
    let refresh = || Command::Refresh {
        session_id: id,
        challenge: challenge.clone(),
        owner_signature: Signature(signature),
    };
    assert!(matches!(
        f.runtime.startup_member_command(refresh()).unwrap(),
        Reply::Refreshed { session_id } if session_id == id
    ));
    assert!(f.runtime.startup_member_command(refresh()).is_err());
    let actor = f.runtime.startup_member.as_ref().unwrap();
    assert_eq!(
        actor.remaining_frames,
        original_budget - 2 - 2 * u32::from(cfg!(unix))
    );
    assert_eq!(
        actor.active_fragments.as_ref().unwrap()[0].identity(),
        &receipt.fragments[0].play
    );
    assert!(
        matches!(&actor.authentication, Authentication::Authenticated(active) if *active == challenge)
    );

    #[cfg(unix)]
    {
        let mut foreign = receipt.clone();
        foreign.fragments[0].play.play_sequence += 1;
        assert!(f.runtime.startup_member_command(advance(foreign)).is_err());
    }
    #[cfg(unix)]
    {
        let mut foreign = receipt.clone();
        foreign.fragments[0].play.play_sequence += 1;
        assert!(f.runtime.startup_member_command(drive(foreign)).is_err());
    }
    assert!(
        f.runtime
            .startup_member_command(release(receipt.clone()))
            .is_err()
    );
    let actor = f.runtime.startup_member.as_ref().unwrap();
    assert_eq!(
        actor.active_fragments.as_ref().unwrap()[0].identity(),
        &receipt.fragments[0].play
    );
    assert!(
        f.runtime
            .startup_member_command(commit(receipt.clone(), biography))
            .is_err()
    );
    assert!(
        f.runtime
            .startup_member_command(Command::AbortFragments {
                session_id: id,
                global_play
            })
            .is_err()
    );
    let authenticated = std::mem::replace(
        &mut f.runtime.startup_member.as_mut().unwrap().authentication,
        Authentication::Failed,
    );
    assert!(
        f.runtime
            .startup_member_command(Command::BeginResume {
                session: Box::new(f.wire_session.clone()),
                challenge: Box::new(f.challenge.clone()),
            })
            .is_err()
    );
    assert!(f.runtime.startup_member_custody_retained());
    f.runtime.startup_member.as_mut().unwrap().authentication = authenticated;
    let mut wrong = receipt.clone();
    wrong.fragments[0].play.play_sequence += 1;
    assert!(
        f.runtime
            .startup_member_command(Command::CancelFragments {
                session_id: id,
                receipt: wrong
            })
            .is_err()
    );
    assert!(f.runtime.startup_member_custody_retained());
    let actor = f.runtime.startup_member.as_mut().unwrap();
    let Authentication::Authenticated(active) = &mut actor.authentication else {
        panic!("expected retained authentication");
    };
    active.federation.expires_at_millis = crate::durable_host::current_time_millis().unwrap() - 1;
    **active = (**active).clone().bind_session().unwrap();
    let budget = actor.remaining_frames;
    assert!(
        f.runtime
            .startup_member_command(Command::BeginRefresh { session_id: id })
            .is_err()
    );
    let actor = f.runtime.startup_member.as_ref().unwrap();
    assert_eq!(actor.remaining_frames, budget);
    assert!(actor.pending_refresh.is_none());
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
