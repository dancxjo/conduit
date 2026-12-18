//! Actual sender encoding through receiver wire types and token-authenticated control.
use super::*;
#[test]
fn fixed_commit_wire_preserves_retained_scope_and_refuses_missing_fields() {
    let (host, session, receipt, mut receiver) =
        crate::durable_host_control::startup_member::prepared_wire_custody();
    let root = receiver.joined.root.parent().unwrap().join("wire-owner");
    std::fs::create_dir(&root).unwrap();
    let mut installation: crate::durable_host::Installation = serde_json::from_slice(
        &std::fs::read(receiver.joined.root.join("installation.json")).unwrap(),
    )
    .unwrap();
    installation.host_id = host.advertisement().host_id.as_str().into();
    installation.joined_body_state = None;
    installation.body_state = None;
    std::fs::write(
        root.join("installation.json"),
        serde_json::to_vec(&installation).unwrap(),
    )
    .unwrap();
    let resident = session.evidence().body.workset.plots()[0].clone();
    let mut owner = Owner::open(host, resident, None, "Actual wire custody").unwrap();
    owner.session = session;
    owner.persist(&root).unwrap();
    let retained = super::super::super::super::super::state::load(&root)
        .unwrap()
        .unwrap();
    let workspace = owner
        .host
        .prepare_startup_member_control_workspace()
        .unwrap()
        .into_shared();
    let session_id = receiver.wire_session_id();
    let length = encode_commit(&workspace, session_id, &receipt, &retained).unwrap();
    let bytes = workspace.lock().unwrap().write_buffer()[..length].to_vec();
    for field in ["biography", "preparation_id"] {
        let mut missing: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        missing["command"].as_object_mut().unwrap().remove(field);
        let invoked = std::cell::Cell::new(false);
        assert!(crate::host_rendezvous::wire_fixture_exchange(
            &serde_json::to_vec(&missing).unwrap(),
            |command| {
                invoked.set(true);
                receiver.dispatch(command)
            }
        )
        .is_err());
        assert!(!invoked.get());
        assert!(receiver.retains_ticket());
    }
    let invoked = std::cell::Cell::new(false);
    assert!(
        crate::host_rendezvous::wire_fixture_exchange(b"{", |command| {
            invoked.set(true);
            receiver.dispatch(command)
        })
        .is_err()
    );
    assert!(!invoked.get());
    let reply =
        crate::host_rendezvous::wire_fixture_exchange(&bytes, |command| receiver.dispatch(command))
            .unwrap();
    crate::durable_host_control::startup_member::preflight::reply(&reply).unwrap();
    let response: Response = serde_json::from_slice(&reply).unwrap();
    assert_eq!(
        (response.kind.as_str(), response.protocol),
        ("startup-member", 1)
    );
    assert!(matches!(response.reply,Reply::Committed {receipt:actual} if *actual==receipt));
    assert!(matches!(
        receiver
            .dispatch(Command::Cancel {
                session_id,
                preparation_id: receipt.preparation_id
            })
            .unwrap(),
        Reply::Progress {
            progress: Progress::Terminal,
            ..
        }
    ));
    receiver.release().unwrap();
}

#[test]
fn fragment_readiness_and_commit_wire_retain_the_entire_preparation_receipt() {
    let (host, session, delegated, receiver) =
        crate::durable_host_control::startup_member::prepared_wire_custody();
    let receipt = MemberFragmentPreparationReceipt {
        global_play: delegated.global_play,
        host_id: delegated.host_id,
        boot_id: delegated.boot_id,
        offer_generation: delegated.offer_generation,
        fragments: vec![conduit_std_host::FragmentPreparationReceipt {
            fragment_id: session.realization().unwrap().plan.plots[0].plan.fragments[0]
                .fragment_id
                .clone(),
            play: delegated.member_play,
        }],
    };
    let workspace = host
        .prepare_startup_member_control_workspace()
        .unwrap()
        .into_shared();
    let session_id = receiver.wire_session_id();
    let ready_length = encode_retained_command(
        &workspace,
        &super::super::fragments::FragmentCommand::ConfirmCords {
            session_id,
            receipt: &receipt,
        },
    )
    .unwrap();
    let bytes = workspace.lock().unwrap().write_buffer()[..ready_length].to_vec();
    let reply = crate::host_rendezvous::wire_fixture_exchange(&bytes, |command| match command {
        Command::ConfirmFragmentCords {
            session_id: actual,
            receipt: decoded,
        } => {
            assert_eq!(actual, session_id);
            assert_eq!(*decoded, receipt);
            Ok(Reply::FragmentCordsReady { receipt: decoded })
        }
        _ => panic!("expected fragment Cord confirmation"),
    })
    .unwrap();
    crate::durable_host_control::startup_member::preflight::reply(&reply).unwrap();
    let result: Response = serde_json::from_slice(&reply).unwrap();
    assert!(
        matches!(result.reply, Reply::FragmentCordsReady { receipt: actual } if *actual == receipt)
    );

    let retained = session.evidence();
    let realization = session.realization().unwrap();
    let context = conduit_body::BodyConversationContext::from_current_body_plan_truth(
        &retained.friendly_name,
        &retained.body,
        &realization.wake,
        None,
        &realization.plan,
        &[],
        1,
    )
    .unwrap();
    assert_eq!(
        context.active_play_id.as_ref(),
        Some(&receipt.global_play.active_play_id)
    );
    for expected in [None, Some(&context)] {
        let length =
            Carrier::encode_fragment_commit(&workspace, session_id, &receipt, retained, expected)
                .unwrap();
        let bytes = workspace.lock().unwrap().write_buffer()[..length].to_vec();
        let reply =
            crate::host_rendezvous::wire_fixture_exchange(&bytes, |command| match command {
                Command::CommitFragments {
                    session_id: actual,
                    receipt: decoded,
                    biography,
                    context,
                } => {
                    assert_eq!(actual, session_id);
                    assert_eq!(*decoded, receipt);
                    assert_eq!(*biography, *retained);
                    assert_eq!(context.as_deref(), expected);
                    Ok(Reply::FragmentsCommitted { receipt: decoded })
                }
                _ => panic!("expected fragment Commit"),
            })
            .unwrap();
        crate::durable_host_control::startup_member::preflight::reply(&reply).unwrap();
        let result: Response = serde_json::from_slice(&reply).unwrap();
        assert!(
            matches!(result.reply, Reply::FragmentsCommitted { receipt: actual } if *actual == receipt)
        );
    }
}
