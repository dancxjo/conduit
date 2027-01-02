use super::*;
use std::{
    fs,
    io::{BufRead, BufReader},
    thread,
};

fn send(peer: &mut UnixStream, frame: Value) {
    serde_json::to_writer(&mut *peer, &frame).unwrap();
    peer.write_all(b"\n").unwrap();
}
fn read(peer: &mut BufReader<UnixStream>) -> Value {
    let mut line = String::new();
    peer.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}
fn select_tool(peer: &mut UnixStream) -> BufReader<UnixStream> {
    peer.set_read_timeout(Some(Duration::from_secs(15)))
        .unwrap();
    let mut reader = BufReader::new(peer.try_clone().unwrap());
    send(
        peer,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"action-proof","version":"1"}}}),
    );
    let init = read(&mut reader);
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(init["result"]["capabilities"], json!({"tools":{}}));
    send(
        peer,
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    );
    send(peer, json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}));
    let listing = read(&mut reader);
    assert_eq!(listing["result"]["tools"].as_array().unwrap().len(), 1);
    assert_eq!(listing["result"]["tools"][0]["name"], "todo.add");
    assert_eq!(
        listing["result"]["tools"][0]["inputSchema"]["required"],
        json!(["text"])
    );
    reader
}
fn client(mut peer: UnixStream, call: &[u8], replay: bool) -> Value {
    let mut reader = select_tool(&mut peer);
    peer.write_all(call).unwrap();
    peer.write_all(b"\n").unwrap();
    if replay {
        // The client pipelines precisely the same call; the affine owner
        // route can consume at most one and the second cannot mint authority.
        peer.write_all(call).unwrap();
        peer.write_all(b"\n").unwrap();
    }
    read(&mut reader)
}

#[test]
fn selected_mcp_todo_action_commits_once_and_refuses_generic_replay() {
    let (mut runtime, root) = super::super::tests::runtime();
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let before = owner.local_face_snapshot().unwrap();
    let (provider, peer) = UnixStream::pair().unwrap();
    let grant = owner.select_mcp_todo_add_grant(provider).unwrap();
    let call = r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"todo.add","arguments":{"text":"Tea 茶"}}}"#.as_bytes();
    let worker = thread::spawn(move || {
        client(
            peer,
            call,
            cfg!(any(target_os = "linux", target_os = "android")),
        )
    });
    let committed = serve_granted_action(&root, &mut runtime, grant).unwrap();
    let response = worker.join().unwrap();
    assert_eq!(response["id"], 3);
    assert_eq!(response["result"]["isError"], false);
    let public: Value =
        serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(public["action"], "todo.add");
    assert_eq!(public["stateRevision"], 2);
    assert_eq!(public["readVerified"], true);
    assert_eq!(
        public["terminalSign"],
        committed["receipt"]["terminal_sign"]["sign_id"]
    );
    assert_eq!(committed["schema"], "conduit.todo/committed-action@1");
    let show: MaskShow = serde_json::from_value(committed["initiating_show"].clone()).unwrap();
    let interaction: conduit_face::FaceInteraction =
        serde_json::from_value(committed["initiating_action"].clone()).unwrap();
    assert_eq!(show.show.target_subject, "mcp/action");
    assert_eq!(show.face_id, before.identity);
    assert_eq!(interaction.arguments[0].value, "Tea 茶".as_bytes());
    assert_eq!(
        committed["receipt"]["interaction_id"],
        json!(interaction.identity)
    );
    assert!(runtime.mcp_route.is_none());
    assert!(!is_attached(&runtime));
    // The actual returned MCP Show cannot be replayed through generic owner
    // ingress, even with the canonical exact typed interaction.
    assert_eq!(
        runtime
            .owned_body_local_interaction(&show, &interaction)
            .unwrap_err(),
        "mcp-action-route-requires-selected-grant"
    );
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let after = owner.local_face_snapshot().unwrap();
    assert_eq!(after.basis.body_id, before.basis.body_id);
    assert_eq!(
        after.subjects.iter().filter(|s| s.name == "Tea 茶").count(),
        1
    );
    assert!(after.revision > before.revision);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn selected_mcp_todo_action_refuses_unexposed_replayed_and_invalid_arguments_without_effect() {
    // Character count can be within JSON Schema's maxLength while the
    // admitted UTF-8 byte bound is exceeded. The actual typed Fore refuses.
    let oversized = serde_json::to_vec(&json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{
        "name":"todo.add","arguments":{"text":"茶".repeat(conduit_todo_plot::MAX_TODO_TEXT_BYTES / 3 + 1)}
    }})).unwrap();
    let cases: &[&[u8]] = &[
        &oversized,
        br#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"todo.complete.task-1","arguments":{"text":"Tea"}}}"#,
        br#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"todo.add","arguments":{"text":"Tea"}}}"#,
        br#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"todo.add","arguments":{}}}"#,
        br#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"todo.add","arguments":{"text":42}}}"#,
        br#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"todo.add","arguments":{"text":""}}}"#,
        br#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"todo.add","arguments":{"text":"Tea","text":"Coffee"}}}"#,
        br#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"todo.add","arguments":{"text":"Tea","extra":true}}}"#,
    ];
    let (mut runtime, root) = super::super::tests::runtime();
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let before = owner.local_face_snapshot().unwrap();
    for &call in cases {
        let HostSource::Body { owner, .. } = &runtime.host else {
            unreachable!()
        };
        let (provider, peer) = UnixStream::pair().unwrap();
        let grant = owner.select_mcp_todo_add_grant(provider).unwrap();
        let call = call.to_vec();
        let worker = thread::spawn(move || client(peer, &call, false));
        assert!(serve_granted_action(&root, &mut runtime, grant).is_err());
        assert!(worker.join().unwrap()["error"].is_object());
        assert!(runtime.mcp_route.is_none());
        assert!(!is_attached(&runtime));
        let HostSource::Body { owner, .. } = &runtime.host else {
            unreachable!()
        };
        assert_eq!(owner.local_face_snapshot().unwrap(), before);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn stale_owner_grant_after_real_provider_replacement_cannot_expose_any_tool() {
    let (mut runtime, root) = super::super::tests::runtime();
    let HostSource::Body { owner, .. } = &mut runtime.host else {
        unreachable!()
    };
    let before = owner.local_face_snapshot().unwrap();
    let (selected, peer) = UnixStream::pair().unwrap();
    let grant = owner.select_mcp_todo_add_grant(selected).unwrap();
    let (provider, _client) = UnixStream::pair().unwrap();
    owner
        .host
        .current_mut()
        .attach_mcp_resource_mask(
            provider,
            &before,
            "todo/list".into(),
            "remaining-count".into(),
        )
        .unwrap();
    owner.host.current_mut().detach_mcp_resource_mask().unwrap();
    assert_eq!(
        serve_granted_action(&root, &mut runtime, grant).unwrap_err(),
        "MCP action grant stale owner Host"
    );
    let mut response = Vec::new();
    (&peer).read_to_end(&mut response).unwrap();
    assert!(response.is_empty());
    assert!(!is_attached(&runtime));
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    assert_eq!(owner.local_face_snapshot().unwrap(), before);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lost_result_after_committed_action_is_unknown_without_second_effect() {
    let (mut runtime, root) = super::super::tests::runtime();
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let (provider, mut peer) = UnixStream::pair().unwrap();
    let grant = owner.select_mcp_todo_add_grant(provider).unwrap();
    let worker = thread::spawn(move || {
        let reader = select_tool(&mut peer);
        // Preserve the write end so provider liveness is real, but refuse
        // all response bytes before the owner begins the workload.
        peer.shutdown(std::net::Shutdown::Read).unwrap();
        send(
            &mut peer,
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"todo.add","arguments":{"text":"Unknown result"}}}),
        );
        (peer, reader)
    });
    assert_eq!(
        serve_granted_action(&root, &mut runtime, grant).unwrap_err(),
        super::super::super::CONTROL_OUTCOME_UNKNOWN
    );
    let _peer = worker.join().unwrap();
    assert!(!is_attached(&runtime));
    assert!(runtime.mcp_route.is_none());
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let after = owner.local_face_snapshot().unwrap();
    assert_eq!(
        after
            .subjects
            .iter()
            .filter(|s| s.name == "Unknown result")
            .count(),
        1
    );
    let receipt = owner.todo_verified_read_receipt().unwrap();
    assert_eq!(receipt["read_terminal"], "Completed");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn equivalent_real_terminal_action_restores_the_same_todo_semantics() {
    use conduit_std_host::hosted_terminal_mask_host::receive_terminal_frame_and_ack;
    let (mut runtime, root) = super::super::tests::runtime();
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let before = owner.local_face_snapshot().unwrap();
    let (provider, peer) = UnixStream::pair().unwrap();
    let grant = owner.select_mcp_todo_add_grant(provider).unwrap();
    let call = r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"todo.add","arguments":{"text":"Tea 茶"}}}"#.as_bytes();
    let worker = thread::spawn(move || client(peer, call, false));
    let mcp = serve_granted_action(&root, &mut runtime, grant).unwrap();
    assert_eq!(worker.join().unwrap()["result"]["isError"], false);
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let mcp_face = owner.local_face_snapshot().unwrap();

    // Independently restored disposable installed owner, actual terminal
    // provider and owner service, not an MCP result rendered as terminal.
    let (mut terminal_runtime, terminal_root) = super::super::tests::runtime();
    let token = [7; 32];
    let HostSource::Body { owner, .. } = &terminal_runtime.host else {
        unreachable!()
    };
    let terminal_before = owner.local_face_snapshot().unwrap();
    let host = owner.host.advertisement();
    let request = AttachRequest {
        protocol: PROTOCOL,
        token: token.to_vec(),
        body_id: terminal_before.basis.body_id.clone().unwrap(),
        host_id: host.host_id.clone(),
        boot_id: host.boot_id.clone(),
        offer_generation: host.offer_generation,
        face_id: terminal_before.identity.clone(),
        face_revision: terminal_before.revision,
    };
    let (mut service, mut terminal) = UnixStream::pair().unwrap();
    let worker = thread::spawn(move || {
        terminal.write_all(b"CDTERM01").unwrap();
        write_frame(&mut terminal, &request, MAX_REQUEST).unwrap();
        let ack: Value = read_frame(
            &mut terminal,
            super::super::super::MAXIMUM_LOCAL_CONTROL_FRAME_BYTES,
            Instant::now() + DEADLINE,
        )
        .unwrap();
        assert_eq!(ack["outcome"], "attached");
        let mut output = Vec::new();
        receive_terminal_frame_and_ack(&mut terminal, &mut output).unwrap();
        let reply: Value = read_frame(
            &mut terminal,
            super::super::super::MAXIMUM_LOCAL_CONTROL_FRAME_BYTES,
            Instant::now() + DEADLINE,
        )
        .unwrap();
        assert!(!output.is_empty());
        (terminal, reply)
    });
    super::super::super::client_frame::serve_client(
        &terminal_root,
        &mut service,
        &mut terminal_runtime,
        &token,
    )
    .unwrap();
    let (_terminal, reply) = worker.join().unwrap();
    let show: MaskShow = serde_json::from_value(reply["show"].clone()).unwrap();
    let route: PlanId = serde_json::from_value(reply["route_plan_id"].clone()).unwrap();
    let interaction = crate::body_terminal_owner::interaction_for_action(
        &terminal_before,
        &show,
        Some("todo.add"),
        "Tea 茶",
    )
    .unwrap();
    let terminal = terminal_runtime
        .attached_terminal_interaction(&route, &show, interaction)
        .unwrap();
    let HostSource::Body { owner, .. } = &terminal_runtime.host else {
        unreachable!()
    };
    let terminal_face = owner.local_face_snapshot().unwrap();

    // Compare selected Todo semantic facts, available typed actions and
    // targets; Body identity and carrier Show are deliberately distinct.
    fn todo_semantics(face: &conduit_face::Face) -> Value {
        json!({
            "subjects":face.subjects.iter().filter(|p| p.identity.starts_with("todo/")).collect::<Vec<_>>(),
            "properties":face.properties.iter().filter(|p| p.subject.starts_with("todo/")).collect::<Vec<_>>(),
            "actions":face.actions.iter().filter(|p| p.identity.starts_with("todo.")).collect::<Vec<_>>(),
        })
    }
    assert_eq!(todo_semantics(&before), todo_semantics(&terminal_before));
    assert_eq!(todo_semantics(&mcp_face), todo_semantics(&terminal_face));
    assert_eq!(mcp["state_revision"], terminal["state_revision"]);
    assert_eq!(terminal["read_receipt"]["verified"], true);
    assert_ne!(
        mcp["initiating_show"]["show_id"],
        terminal["initiating_show"]["show_id"]
    );
    assert_ne!(
        mcp["initiating_show"]["show"]["target_subject"],
        terminal["initiating_show"]["show"]["target_subject"]
    );
    fs::remove_dir_all(root).unwrap();
    fs::remove_dir_all(terminal_root).unwrap();
}

#[test]
fn fully_closed_peer_with_buffered_valid_call_and_extra_frame_never_consumes() {
    use std::sync::mpsc;
    let (mut runtime, root) = super::super::tests::runtime();
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let before = owner.local_face_snapshot().unwrap();
    let prior_receipt = owner.todo_verified_read_receipt().unwrap().clone();
    let (provider, mut peer) = UnixStream::pair().unwrap();
    let grant = owner.select_mcp_todo_add_grant(provider).unwrap();
    let (closed, observed_close) = mpsc::channel();
    let worker = thread::spawn(move || {
        let reader = select_tool(&mut peer);
        // One write contains a genuine valid call and the fifth frame. The
        // server is stopped at its pre-consume gate; every client fd closes
        // before the gate releases. MSG_PEEK alone sees buffered bytes.
        peer.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"todo.add\",\"arguments\":{\"text\":\"Must not commit\"}}}\n{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"todo.add\",\"arguments\":{\"text\":\"Extra\"}}}\n").unwrap();
        drop(reader);
        drop(peer);
        closed.send(()).unwrap();
    });
    let result = serve_granted_action_before_receive(&root, &mut runtime, grant, || {
        observed_close.recv_timeout(Duration::from_secs(5)).unwrap();
    });
    worker.join().unwrap();
    let refusal = result.unwrap_err();
    assert!(
        refusal.contains("MCP action provider closed")
            || refusal.contains("MCP action trailing input"),
        "{refusal}"
    );
    assert!(runtime.mcp_route.is_none());
    assert!(!is_attached(&runtime));
    let HostSource::Body {
        owner,
        running: None,
        ..
    } = &runtime.host
    else {
        panic!("workload started")
    };
    assert_eq!(owner.local_face_snapshot().unwrap(), before);
    assert_eq!(owner.todo_verified_read_receipt().unwrap(), &prior_receipt);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn actual_post_commit_marker_failure_returns_unknown_not_definite_refusal() {
    let (mut runtime, root) = super::super::tests::runtime();
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let before = owner.local_face_snapshot().unwrap();
    let (provider, mut peer) = UnixStream::pair().unwrap();
    let grant = owner.select_mcp_todo_add_grant(provider).unwrap();
    let worker = thread::spawn(move || {
        let mut reader = select_tool(&mut peer);
        send(
            &mut peer,
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{
            "name":"todo.add","arguments":{"text":"Marker fault"}}}),
        );
        // The owner must not return a false success nor definite refusal.
        let mut line = String::new();
        assert_eq!(reader.read_line(&mut line).unwrap(), 0);
    });
    struct RestoreMarker(std::path::PathBuf);
    impl Drop for RestoreMarker {
        fn drop(&mut self) {
            let marker = self.0.join("runtime.json");
            let backup = self.0.join("runtime-before-fault.json");
            if backup.exists() {
                fs::remove_dir(&marker).unwrap();
                fs::rename(backup, marker).unwrap();
            }
        }
    }
    let restore = RestoreMarker(root.clone());
    let result = super::super::super::body_run::with_todo_after_readback_fault(
        |root| {
            fs::rename(
                root.join("runtime.json"),
                root.join("runtime-before-fault.json"),
            )
            .unwrap();
            fs::create_dir(root.join("runtime.json")).unwrap();
        },
        || serve_granted_action(&root, &mut runtime, grant),
    );
    assert_eq!(
        result.unwrap_err(),
        super::super::super::CONTROL_OUTCOME_UNKNOWN
    );
    worker.join().unwrap();
    assert!(runtime.require_mcp_action_service_current().is_err());
    drop(restore);
    assert!(!is_attached(&runtime));
    assert!(runtime.mcp_route.is_none());
    let HostSource::Body {
        owner,
        running: None,
        ..
    } = &runtime.host
    else {
        unreachable!()
    };
    let after = owner.local_face_snapshot().unwrap();
    assert_eq!(after.basis.body_id, before.basis.body_id);
    assert_eq!(
        after
            .subjects
            .iter()
            .filter(|s| s.name == "Marker fault")
            .count(),
        1
    );
    assert_eq!(
        owner.todo_verified_read_receipt().unwrap()["read_terminal"],
        "Completed"
    );
    fs::remove_dir_all(root).unwrap();
}
