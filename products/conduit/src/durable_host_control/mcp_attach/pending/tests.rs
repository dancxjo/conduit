use super::*;
use crate::durable_host_control::{Request, Response};
use conduit_std_host::hosted_terminal_mask_host::receive_terminal_frame_and_ack;
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader},
    thread,
};

const TOKEN: [u8; 32] = [7; 32];

fn request(runtime: &DurableHostRuntime) -> AttachRequest {
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let face = owner.local_face_snapshot().unwrap();
    let host = owner.host.advertisement();
    AttachRequest {
        protocol: PROTOCOL,
        token: TOKEN.to_vec(),
        body_id: face.basis.body_id.unwrap(),
        host_id: host.host_id.clone(),
        boot_id: host.boot_id.clone(),
        offer_generation: host.offer_generation,
        face_id: face.identity,
        face_revision: face.revision,
    }
}

fn terminal(runtime: &mut DurableHostRuntime, root: &Path) -> (UnixStream, PlanId, MaskShow) {
    let request = request(runtime);
    let (mut service, mut peer) = UnixStream::pair().unwrap();
    let worker = thread::spawn(move || {
        peer.write_all(b"CDTERM01").unwrap();
        write_frame(&mut peer, &request, MAX_REQUEST).unwrap();
        let ack: Value = read_frame(
            &mut peer,
            super::super::super::MAXIMUM_LOCAL_CONTROL_FRAME_BYTES,
            Instant::now() + DEADLINE,
        )
        .unwrap();
        assert_eq!(ack["outcome"], "attached");
        let mut terminal_output = Vec::new();
        receive_terminal_frame_and_ack(&mut peer, &mut terminal_output).unwrap();
        assert!(!terminal_output.is_empty());
        let reply: Value = read_frame(
            &mut peer,
            super::super::super::MAXIMUM_LOCAL_CONTROL_FRAME_BYTES,
            Instant::now() + DEADLINE,
        )
        .unwrap();
        assert_eq!(reply["outcome"], "show");
        (
            peer,
            serde_json::from_value(reply["route_plan_id"].clone()).unwrap(),
            serde_json::from_value(reply["show"].clone()).unwrap(),
        )
    });
    super::super::super::client_frame::serve_client(root, &mut service, runtime, &TOKEN).unwrap();
    worker.join().unwrap()
}

fn pending(
    runtime: &mut DurableHostRuntime,
    root: &Path,
    request: AttachRequest,
) -> (UnixStream, PendingReply) {
    let (mut service, mut peer) = UnixStream::pair().unwrap();
    peer.write_all(MAGIC).unwrap();
    write_frame(&mut peer, &request, MAX_REQUEST).unwrap();
    super::super::super::client_frame::serve_client(root, &mut service, runtime, &TOKEN).unwrap();
    let reply =
        read_frame::<PendingReply>(&mut peer, MAX_REQUEST, Instant::now() + DEADLINE).unwrap();
    (peer, reply)
}
fn session(reply: PendingReply) -> String {
    let PendingReply::Pending {
        protocol: PROTOCOL,
        session_id,
        action_id,
    } = reply
    else {
        panic!("{reply:?}")
    };
    assert_eq!(action_id, ACTION);
    session_id
}
fn approve_request(
    runtime: &mut DurableHostRuntime,
    plan: &PlanId,
    show: &MaskShow,
    session: &str,
    action: &str,
    token: [u8; 32],
) -> Response {
    super::super::super::handle(
        Request::BodyAttachedTerminalMcpGrant {
            protocol: PROTOCOL,
            token: token.to_vec(),
            route_plan_id: plan.clone(),
            show: Box::new(show.clone()),
            session_id: session.into(),
            action_id: action.into(),
        },
        &TOKEN,
        runtime,
    )
}
fn send(peer: &mut UnixStream, frame: Value) {
    serde_json::to_writer(&mut *peer, &frame).unwrap();
    peer.write_all(b"\n").unwrap();
}
fn read(reader: &mut BufReader<UnixStream>) -> Value {
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

#[test]
fn authenticated_pending_is_not_authority_owner_selected_show_grants_one_actual_call() {
    let (mut runtime, root) = super::super::tests::runtime();
    let request_before = request(&runtime);
    let (_, no_terminal) = pending(&mut runtime, &root, request_before);
    assert!(matches!(no_terminal, PendingReply::Refused { .. }));
    let (_terminal, plan, show) = terminal(&mut runtime, &root);
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let before = owner.local_face_snapshot().unwrap();
    let prior_receipt = owner.todo_verified_read_receipt().unwrap().clone();
    let mut wrong_token = request(&runtime);
    wrong_token.token[0] = 8;
    let (_, denied) = pending(&mut runtime, &root, wrong_token);
    assert!(matches!(denied, PendingReply::Refused { .. }));
    let req = request(&runtime);
    let (mut peer, reply) = pending(&mut runtime, &root, req);
    let id = session(reply);
    assert!(!is_attached(&runtime));
    let req = request(&runtime);
    let (_, duplicate) = pending(&mut runtime, &root, req);
    assert!(matches!(duplicate, PendingReply::Refused { .. }));
    for (candidate_id, action, token) in [
        ("unknown", ACTION, TOKEN),
        (id.as_str(), "todo.complete.task-1", TOKEN),
        (id.as_str(), ACTION, [8; 32]),
    ] {
        assert!(matches!(
            approve_request(&mut runtime, &plan, &show, candidate_id, action, token),
            Response::Refused { .. }
        ));
    }
    // A caller with the right token and a different claimed route/Show
    // cannot turn a pending private stream into authority.
    let wrong_plan = PlanId::from("plan/other");
    assert!(matches!(
        approve_request(&mut runtime, &wrong_plan, &show, &id, ACTION, TOKEN),
        Response::Refused { .. }
    ));
    let mut wrong_show = show.clone();
    wrong_show.face_revision += 1;
    assert!(matches!(
        approve_request(&mut runtime, &plan, &wrong_show, &id, ACTION, TOKEN),
        Response::Refused { .. }
    ));
    progress(&root, &mut runtime).unwrap();
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    assert_eq!(owner.local_face_snapshot().unwrap(), before);
    assert_eq!(owner.todo_verified_read_receipt().unwrap(), &prior_receipt);
    assert!(runtime.terminal_route.is_some());
    assert!(matches!(
        runtime.mcp_action_selection,
        Some(Selection::Pending(_))
    ));
    // Existing local control dispatch verifies owner token and selected Show.
    assert!(
        matches!(approve_request(&mut runtime,&plan,&show,&id,ACTION,TOKEN),Response::BodyAttachedTerminalMcpGrant{session_id,..} if session_id==id)
    );
    assert!(runtime.terminal_route.is_none());
    assert!(matches!(
        runtime.mcp_action_selection,
        Some(Selection::Granted { .. })
    ));
    let worker = thread::spawn(move || {
        let granted: PendingReply =
            read_frame(&mut peer, MAX_REQUEST, Instant::now() + DEADLINE).unwrap();
        assert!(
            matches!(granted, PendingReply::Granted{protocol:PROTOCOL,session_id} if session_id==id)
        );
        peer.set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        let mut reader = BufReader::new(peer.try_clone().unwrap());
        send(
            &mut peer,
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"owner-proof","version":"1"}}}),
        );
        assert_eq!(
            read(&mut reader)["result"]["capabilities"],
            json!({"tools":{}})
        );
        send(
            &mut peer,
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        );
        send(
            &mut peer,
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        );
        assert_eq!(read(&mut reader)["result"]["tools"][0]["name"], ACTION);
        send(
            &mut peer,
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":ACTION,"arguments":{"text":"Explicit owner grant"}}}),
        );
        read(&mut reader)
    });
    progress(&root, &mut runtime).unwrap();
    let response = worker.join().unwrap();
    assert_eq!(response["result"]["isError"], false);
    let fact: Value =
        serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(fact["stateRevision"], 2);
    assert_eq!(fact["readVerified"], true);
    assert!(fact["terminalSign"].is_string());
    assert!(runtime.mcp_action_selection.is_none());
    assert!(!is_attached(&runtime));
    let HostSource::Body {
        owner,
        running: None,
        ..
    } = &runtime.host
    else {
        unreachable!()
    };
    let after = owner.local_face_snapshot().unwrap();
    assert_eq!(before.basis.body_id, after.basis.body_id);
    assert_eq!(
        after
            .subjects
            .iter()
            .filter(|s| s.name == "Explicit owner grant")
            .count(),
        1
    );
    // Retired prior owner Show cannot approve or replay a second action.
    assert!(matches!(
        approve_request(&mut runtime, &plan, &show, "retired", ACTION, TOKEN),
        Response::Refused { .. }
    ));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn pending_expiry_disconnect_early_input_and_replaced_terminal_retire_without_effect() {
    let (mut runtime, root) = super::super::tests::runtime();
    let (terminal_peer, _plan, _show) = terminal(&mut runtime, &root);
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let before = owner.local_face_snapshot().unwrap();
    let receipt = owner.todo_verified_read_receipt().unwrap().clone();
    for fault in ["disconnect", "expired", "early-input"] {
        let req = request(&runtime);
        let (mut peer, reply) = pending(&mut runtime, &root, req);
        let _id = session(reply);
        match fault {
            "disconnect" => {
                drop(peer);
                progress(&root, &mut runtime).unwrap();
            }
            "expired" => {
                let Some(Selection::Pending(client)) = &mut runtime.mcp_action_selection else {
                    unreachable!()
                };
                client.expires = Instant::now() + Duration::from_millis(10);
                thread::sleep(Duration::from_millis(20));
                progress(&root, &mut runtime).unwrap();
                drop(peer);
            }
            "early-input" => {
                peer.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\"}\n")
                    .unwrap();
                progress(&root, &mut runtime).unwrap();
                drop(peer);
            }
            _ => unreachable!(),
        }
        assert!(runtime.mcp_action_selection.is_none(), "{fault}");
        assert!(runtime.terminal_route.is_some());
        assert!(!is_attached(&runtime));
    }
    let req = request(&runtime);
    let (_peer, reply) = pending(&mut runtime, &root, req);
    let id = session(reply);
    drop(terminal_peer);
    super::super::super::terminal_attach::retire_closed_attachment(&root, &mut runtime).unwrap();
    let (_terminal, new_plan, new_show) = terminal(&mut runtime, &root);
    assert!(matches!(
        approve_request(&mut runtime, &new_plan, &new_show, &id, ACTION, TOKEN),
        Response::Refused { .. }
    ));
    assert!(runtime.mcp_action_selection.is_none());
    assert!(!is_attached(&runtime));
    let HostSource::Body {
        owner,
        running: None,
        ..
    } = &runtime.host
    else {
        unreachable!()
    };
    assert_eq!(owner.local_face_snapshot().unwrap(), before);
    assert_eq!(owner.todo_verified_read_receipt().unwrap(), &receipt);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lost_owner_approval_response_is_unknown_before_any_action_and_never_regrants() {
    use std::os::unix::net::UnixListener;
    let (mut runtime, root) = super::super::tests::runtime();
    let (_terminal, plan, show) = terminal(&mut runtime, &root);
    let req = request(&runtime);
    let (mut peer, reply) = pending(&mut runtime, &root, req);
    let id = session(reply);
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let before = owner.local_face_snapshot().unwrap();
    let receipt = owner.todo_verified_read_receipt().unwrap().clone();

    // Actual existing control client and server dispatcher. The server
    // receives the authentic selected Show request, but its response half
    // is lost. No fabricated response and no second submission.
    let listener = UnixListener::bind(root.join("control.sock")).unwrap();
    listener.set_nonblocking(true).unwrap();
    let request = Request::BodyAttachedTerminalMcpGrant {
        protocol: PROTOCOL,
        token: TOKEN.to_vec(),
        route_plan_id: plan.clone(),
        show: Box::new(show.clone()),
        session_id: id.clone(),
        action_id: ACTION.into(),
    };
    let client_root = root.clone();
    let control = thread::spawn(move || super::super::super::body::call(&client_root, request));
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut service = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(5))
            }
            Err(e) => panic!("approval client failed to connect: {e}"),
        }
    };
    service.shutdown(std::net::Shutdown::Write).unwrap();
    super::super::super::client_frame::serve_client(&root, &mut service, &mut runtime, &TOKEN)
        .unwrap();
    assert_eq!(
        match control.join().unwrap() {
            Err(error) => error,
            Ok(_) => panic!("lost approval response unexpectedly confirmed"),
        },
        super::super::super::CONTROL_OUTCOME_UNKNOWN
    );
    // Approval really happened despite the missing response, but no MCP
    // call or ordinary workload has happened. This is not action success.
    assert!(runtime.terminal_route.is_none());
    assert!(matches!(
        runtime.mcp_action_selection,
        Some(Selection::Granted { .. })
    ));
    let HostSource::Body {
        owner,
        running: None,
        ..
    } = &runtime.host
    else {
        panic!("unexpected action start")
    };
    assert_eq!(owner.local_face_snapshot().unwrap(), before);
    assert_eq!(owner.todo_verified_read_receipt().unwrap(), &receipt);
    // Attempting to reissue the lost approval with its retired owner route
    // cannot create another grant, even before the first selected call.
    assert!(matches!(
        approve_request(&mut runtime, &plan, &show, &id, ACTION, TOKEN),
        Response::Refused { .. }
    ));
    let worker = thread::spawn(move || {
        let granted: PendingReply =
            read_frame(&mut peer, MAX_REQUEST, Instant::now() + DEADLINE).unwrap();
        assert!(
            matches!(granted,PendingReply::Granted{protocol:PROTOCOL,session_id} if session_id==id)
        );
        peer.set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        let mut reader = BufReader::new(peer.try_clone().unwrap());
        send(
            &mut peer,
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"lost-approval-proof","version":"1"}}}),
        );
        assert_eq!(
            read(&mut reader)["result"]["capabilities"],
            json!({"tools":{}})
        );
        send(
            &mut peer,
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        );
        send(
            &mut peer,
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        );
        assert_eq!(read(&mut reader)["result"]["tools"][0]["name"], ACTION);
        send(
            &mut peer,
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":ACTION,"arguments":{"text":"Lost approval response"}}}),
        );
        read(&mut reader)
    });
    progress(&root, &mut runtime).unwrap();
    assert_eq!(worker.join().unwrap()["result"]["isError"], false);
    assert!(runtime.mcp_action_selection.is_none());
    assert!(!is_attached(&runtime));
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
            .filter(|s| s.name == "Lost approval response")
            .count(),
        1
    );
    assert_eq!(
        owner.todo_verified_read_receipt().unwrap()["read_terminal"],
        "Completed"
    );
    fs::remove_dir_all(root).unwrap();
}

fn owner_approval_request(plan: &PlanId, show: &MaskShow, id: &str) -> Request {
    Request::BodyAttachedTerminalMcpGrant {
        protocol: PROTOCOL,
        token: TOKEN.to_vec(),
        route_plan_id: plan.clone(),
        show: Box::new(show.clone()),
        session_id: id.into(),
        action_id: ACTION.into(),
    }
}
fn assert_fenced_control(runtime: &mut DurableHostRuntime, root: &Path) {
    assert!(runtime.require_mcp_action_service_current().is_err());
    let (mut service, mut peer) = UnixStream::pair().unwrap();
    serde_json::to_writer(
        &mut peer,
        &Request::BodyLocalFace {
            protocol: PROTOCOL,
            token: TOKEN.to_vec(),
        },
    )
    .unwrap();
    peer.shutdown(std::net::Shutdown::Write).unwrap();
    let error =
        super::super::super::client_frame::serve_client(root, &mut service, runtime, &TOKEN)
            .unwrap_err();
    assert!(error.contains("MCP action owner service fenced"), "{error}");
}
struct MarkerFault(std::path::PathBuf);
impl MarkerFault {
    fn install(root: &Path) -> Self {
        fs::rename(
            root.join("runtime.json"),
            root.join("runtime-before-mcp-fault.json"),
        )
        .unwrap();
        fs::create_dir(root.join("runtime.json")).unwrap();
        Self(root.to_path_buf())
    }
}
impl Drop for MarkerFault {
    fn drop(&mut self) {
        fs::remove_dir(self.0.join("runtime.json")).unwrap();
        fs::rename(
            self.0.join("runtime-before-mcp-fault.json"),
            self.0.join("runtime.json"),
        )
        .unwrap();
    }
}

#[test]
fn delayed_approval_refuses_actual_terminal_eof_and_buffered_junk_before_grant() {
    let (mut runtime, root) = super::super::tests::runtime();
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let before = owner.local_face_snapshot().unwrap();
    let receipt = owner.todo_verified_read_receipt().unwrap().clone();
    for mode in ["eof", "junk-at-eof"] {
        let (mut terminal_peer, plan, show) = terminal(&mut runtime, &root);
        let req = request(&runtime);
        let (_pending, reply) = pending(&mut runtime, &root, req);
        let id = session(reply);
        let bytes = serde_json::to_vec(&owner_approval_request(&plan, &show, &id)).unwrap();
        let (mut service, mut peer) = UnixStream::pair().unwrap();
        let worker = thread::spawn(move || {
            // The authentic separate control request is arriving, but the
            // actual previously selected terminal provider closes before
            // the rest of the frame is available for owner validation.
            peer.write_all(&bytes[..1]).unwrap();
            if mode == "junk-at-eof" {
                terminal_peer
                    .write_all(b"unexpected terminal bytes")
                    .unwrap();
            }
            drop(terminal_peer);
            peer.write_all(&bytes[1..]).unwrap();
            peer.shutdown(std::net::Shutdown::Write).unwrap();
            let mut response = Vec::new();
            peer.read_to_end(&mut response).unwrap();
            serde_json::from_slice::<Response>(&response).unwrap()
        });
        super::super::super::client_frame::serve_client(&root, &mut service, &mut runtime, &TOKEN)
            .unwrap();
        drop(service);
        assert!(
            matches!(worker.join().unwrap(), Response::Refused { .. }),
            "{mode}"
        );
        assert!(runtime.mcp_action_selection.is_none());
        assert!(runtime.terminal_route.is_none());
        assert!(!is_attached(&runtime));
        assert!(runtime.require_mcp_action_service_current().is_ok());
        let HostSource::Body {
            owner,
            running: None,
            ..
        } = &runtime.host
        else {
            unreachable!()
        };
        assert_eq!(owner.local_face_snapshot().unwrap(), before);
        assert_eq!(owner.todo_verified_read_receipt().unwrap(), &receipt);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn actual_owner_terminal_retirement_marker_failure_fences_service_before_action() {
    let (mut runtime, root) = super::super::tests::runtime();
    let (_terminal, plan, show) = terminal(&mut runtime, &root);
    let req = request(&runtime);
    let (_pending, reply) = pending(&mut runtime, &root, req);
    let id = session(reply);
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let before = owner.local_face_snapshot().unwrap();
    let receipt = owner.todo_verified_read_receipt().unwrap().clone();
    // The real published marker becomes unwritable after actual terminal
    // acknowledgment and pending registration, before mandatory retirement.
    let fault = MarkerFault::install(&root);
    let (mut service, mut peer) = UnixStream::pair().unwrap();
    let request = owner_approval_request(&plan, &show, &id);
    let worker = thread::spawn(move || {
        serde_json::to_writer(&mut peer, &request).unwrap();
        peer.shutdown(std::net::Shutdown::Write).unwrap();
        let mut response = Vec::new();
        peer.read_to_end(&mut response).unwrap();
        serde_json::from_slice::<Response>(&response).unwrap()
    });
    let error =
        super::super::super::client_frame::serve_client(&root, &mut service, &mut runtime, &TOKEN)
            .unwrap_err();
    assert!(
        error.contains("selected owner terminal retirement"),
        "{error}"
    );
    drop(service);
    assert!(matches!(worker.join().unwrap(),
        Response::Refused {code,..} if code=="MCP owner terminal retirement failed before workload"));
    assert!(runtime.mcp_action_selection.is_none());
    assert!(runtime.terminal_route.is_none());
    assert!(!is_attached(&runtime));
    assert_fenced_control(&mut runtime, &root);
    let HostSource::Body {
        owner,
        running: None,
        ..
    } = &runtime.host
    else {
        unreachable!()
    };
    assert_eq!(owner.local_face_snapshot().unwrap(), before);
    assert_eq!(owner.todo_verified_read_receipt().unwrap(), &receipt);
    drop(fault);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn actual_approved_mcp_retirement_marker_failure_fences_service_before_workload() {
    let (mut runtime, root) = super::super::tests::runtime();
    let (_terminal, plan, show) = terminal(&mut runtime, &root);
    let req = request(&runtime);
    let (mut peer, reply) = pending(&mut runtime, &root, req);
    let id = session(reply);
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let before = owner.local_face_snapshot().unwrap();
    let receipt = owner.todo_verified_read_receipt().unwrap().clone();
    assert!(matches!(
        approve_request(&mut runtime, &plan, &show, &id, ACTION, TOKEN),
        Response::BodyAttachedTerminalMcpGrant { .. }
    ));
    let worker_root = root.clone();
    let worker = thread::spawn(move || {
        let granted: PendingReply =
            read_frame(&mut peer, MAX_REQUEST, Instant::now() + DEADLINE).unwrap();
        assert!(
            matches!(granted,PendingReply::Granted{protocol:PROTOCOL,session_id} if session_id==id)
        );
        peer.set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        let mut reader = BufReader::new(peer.try_clone().unwrap());
        send(
            &mut peer,
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"retirement-fault-proof","version":"1"}}}),
        );
        assert_eq!(
            read(&mut reader)["result"]["capabilities"],
            json!({"tools":{}})
        );
        send(
            &mut peer,
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        );
        send(
            &mut peer,
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        );
        assert_eq!(read(&mut reader)["result"]["tools"][0]["name"], ACTION);
        // The actual MCP provider was published before listing. Corrupt the
        // disposable marker only now, before the real typed action returns
        // and mandatory provider retirement changes its offer generation.
        let fault = MarkerFault::install(&worker_root);
        send(
            &mut peer,
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":ACTION,"arguments":{"text":"Must never start"}}}),
        );
        let mut line = String::new();
        assert_eq!(reader.read_line(&mut line).unwrap(), 0);
        fault
    });
    let error = progress(&root, &mut runtime).unwrap_err();
    assert!(
        error.contains("selected MCP provider retirement"),
        "{error}"
    );
    let fault = worker.join().unwrap();
    assert!(runtime.mcp_action_selection.is_none());
    assert!(!is_attached(&runtime));
    assert_fenced_control(&mut runtime, &root);
    let HostSource::Body {
        owner,
        running: None,
        ..
    } = &runtime.host
    else {
        unreachable!()
    };
    assert_eq!(owner.local_face_snapshot().unwrap(), before);
    assert_eq!(owner.todo_verified_read_receipt().unwrap(), &receipt);
    drop(fault);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn pending_action_rejects_each_wrong_basis_without_changing_the_body() {
    let (mut runtime, root) = super::super::tests::runtime();
    let (_terminal, _plan, _show) = terminal(&mut runtime, &root);
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let before = owner.local_face_snapshot().unwrap();
    let receipt = owner.todo_verified_read_receipt().unwrap().clone();
    for fault in ["host", "boot", "revision", "body", "generation"] {
        let mut req = request(&runtime);
        match fault {
            "host" => req.host_id = "host/not-selected".into(),
            "boot" => req.boot_id = "boot/not-selected".into(),
            "revision" => req.face_revision += 1,
            "generation" => req.offer_generation.0 += 1,
            "body" => {
                req.body_id = conduit_body::Body::born(
                    "source/mcp-other".into(),
                    "checked/mcp-other".into(),
                    1,
                    "sign/mcp-other".into(),
                )
                .unwrap()
                .body_id
            }
            _ => unreachable!(),
        }
        let (_, reply) = pending(&mut runtime, &root, req);
        assert!(matches!(reply, PendingReply::Refused { .. }), "{fault}");
        assert!(runtime.mcp_action_selection.is_none());
        assert!(!is_attached(&runtime));
        let HostSource::Body { owner, .. } = &runtime.host else {
            unreachable!()
        };
        assert_eq!(owner.local_face_snapshot().unwrap(), before, "{fault}");
        assert_eq!(
            owner.todo_verified_read_receipt().unwrap(),
            &receipt,
            "{fault}"
        );
    }
    fs::remove_dir_all(root).unwrap();
}
