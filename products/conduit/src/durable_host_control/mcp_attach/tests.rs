use super::*;
use conduit_std_host::{hosted_terminal_mask_host::receive_terminal_frame_and_ack, StdHost};
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader},
    path::PathBuf,
    thread,
};

pub(super) fn runtime() -> (DurableHostRuntime, PathBuf) {
    let (owner, root) = crate::durable_host::owner::published_todo_test_fixture();
    let mut runtime = DurableHostRuntime::new("test".into(), "test".into(), StdHost::new());
    runtime.host = HostSource::Body {
        owner: Box::new(owner),
        root: root.clone(),
        running: None,
    };
    let host = runtime.host.advertisement();
    fs::write(
        root.join("runtime.json"),
        serde_json::to_vec(&json!({
            "schema":"conduit.install/durable-host-runtime@1",
            "host_id":host.host_id.as_str(), "boot_id":host.boot_id.as_str(),
            "offer_generation":host.offer_generation.0, "process_id":std::process::id(),
            "release_bundle_sha256":"test", "body_id":null
        }))
        .unwrap(),
    )
    .unwrap();
    (runtime, root)
}
fn request(runtime: &DurableHostRuntime, token: &[u8; 32]) -> AttachRequest {
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let face = owner.selected_mcp_resource_face().unwrap();
    let host = owner.host.advertisement();
    AttachRequest {
        protocol: PROTOCOL,
        token: token.to_vec(),
        body_id: face.basis.body_id.unwrap(),
        host_id: host.host_id.clone(),
        boot_id: host.boot_id.clone(),
        offer_generation: host.offer_generation,
        face_id: face.identity,
        face_revision: face.revision,
    }
}
fn send(stream: &mut UnixStream, frame: Value) {
    serde_json::to_writer(&mut *stream, &frame).unwrap();
    stream.write_all(b"\n").unwrap();
    stream.flush().unwrap();
}
fn read(reader: &mut BufReader<UnixStream>) -> Value {
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}
fn client(
    mut stream: UnixStream,
    request: AttachRequest,
    uri: &str,
) -> (UnixStream, Value, AttachReply) {
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream.write_all(MAGIC).unwrap();
    write_frame(&mut stream, &request, MAX_REQUEST).unwrap();
    assert!(matches!(
        read_frame::<AttachReply>(
            &mut stream,
            super::super::MAXIMUM_LOCAL_CONTROL_FRAME_BYTES,
            Instant::now() + DEADLINE
        )
        .unwrap(),
        AttachReply::Attached { .. }
    ));
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    send(
        &mut stream,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"disposable","version":"1"}}}),
    );
    assert!(read(&mut reader)["result"]["capabilities"]
        .get("tools")
        .is_none());
    send(
        &mut stream,
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    );
    send(
        &mut stream,
        json!({"jsonrpc":"2.0","id":2,"method":"resources/list"}),
    );
    assert_eq!(
        read(&mut reader)["result"]["resources"][0]["uri"],
        "conduit://selected-face/fact"
    );
    send(
        &mut stream,
        json!({"jsonrpc":"2.0","id":3,"method":"resources/read","params":{"uri":uri}}),
    );
    // Read exactly the MCP line; BufReader could otherwise prefetch private
    // binary owner receipt following it, so recover any buffered bytes.
    let response = read(&mut reader);
    let reply = read_frame_buffered(&mut reader);
    (stream, response, reply)
}
fn read_frame_buffered(reader: &mut BufReader<UnixStream>) -> AttachReply {
    let mut len = [0; 4];
    reader.read_exact(&mut len).unwrap();
    let count = u32::from_le_bytes(len) as usize;
    assert!(count <= super::super::MAXIMUM_LOCAL_CONTROL_FRAME_BYTES);
    let mut bytes = vec![0; count];
    reader.read_exact(&mut bytes).unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
fn installed_todo_owner_serves_selected_mcp_fact_and_withdraws_on_loss() {
    let (mut runtime, root) = runtime();
    let token = [7; 32];
    let initial_request = request(&runtime, &token);
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    let before = owner.selected_mcp_resource_face().unwrap();
    let fact = before
        .properties
        .iter()
        .find(|p| p.subject == "todo/list" && p.name == "remaining-count")
        .unwrap();
    let expected = serde_json::to_value(&fact.value).unwrap();
    let (mut service, peer) = UnixStream::pair().unwrap();
    let worker =
        thread::spawn(move || client(peer, initial_request, "conduit://selected-face/fact"));
    super::super::client_frame::serve_client(&root, &mut service, &mut runtime, &token).unwrap();
    let (peer, response, receipt) = worker.join().unwrap();
    let AttachReply::Show {
        route_plan_id,
        show,
        ..
    } = receipt
    else {
        panic!("{receipt:?}")
    };
    let returned: Value =
        serde_json::from_str(response["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(returned["value"], expected);
    assert_eq!(returned["body"], json!(before.basis.body_id));
    assert_eq!(returned["face"], json!(before.identity));
    assert_eq!(show.face_id, before.identity);
    assert_eq!(show.show.target_subject, "mcp/resource");
    assert!(!route_plan_id.as_str().is_empty());
    assert!(runtime.mcp_route.is_none());
    assert!(!is_attached(&runtime));
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    assert_eq!(owner.selected_mcp_resource_face().unwrap(), before);
    // Even an authenticated local caller cannot use the read-only MCP Show
    // as a typed action return. The ordinary Face still describes the action.
    let action = before
        .actions
        .iter()
        .find(|a| a.identity == "todo.complete.task-1")
        .unwrap();
    let interaction = conduit_face::FaceInteraction::new(
        &before,
        &show,
        &action.identity,
        &action.target,
        vec![],
        1,
    )
    .unwrap();
    assert_eq!(
        runtime
            .owned_body_local_interaction(&show, &interaction)
            .unwrap_err(),
        "mcp-resource-route-read-only"
    );
    drop(peer);
    retire_closed_attachment(&root, &mut runtime).unwrap();
    assert!(runtime.mcp_route.is_none());
    assert!(!is_attached(&runtime));
    assert_eq!(
        runtime
            .owned_body_local_interaction(&show, &interaction)
            .unwrap_err(),
        "mcp-resource-route-read-only"
    );
    let HostSource::Body { owner, .. } = &runtime.host else {
        unreachable!()
    };
    assert_eq!(owner.selected_mcp_resource_face().unwrap(), before);
    // Real terminal attachment through the same authenticated listener, not
    // reusing a terminal Show for MCP. Both expose the same Body Face.
    let request = request(&runtime, &token);
    let (mut service, mut terminal) = UnixStream::pair().unwrap();
    let worker = thread::spawn(move || {
        terminal.write_all(b"CDTERM01").unwrap();
        write_frame(&mut terminal, &request, MAX_REQUEST).unwrap();
        let ack: Value = read_frame(
            &mut terminal,
            super::super::MAXIMUM_LOCAL_CONTROL_FRAME_BYTES,
            Instant::now() + DEADLINE,
        )
        .unwrap();
        assert_eq!(ack["outcome"], "attached");
        let mut output = Vec::new();
        receive_terminal_frame_and_ack(&mut terminal, &mut output).unwrap();
        let reply: Value = read_frame(
            &mut terminal,
            super::super::MAXIMUM_LOCAL_CONTROL_FRAME_BYTES,
            Instant::now() + DEADLINE,
        )
        .unwrap();
        (terminal, reply, output)
    });
    super::super::client_frame::serve_client(&root, &mut service, &mut runtime, &token).unwrap();
    let (peer, reply, output) = worker.join().unwrap();
    assert!(!output.is_empty());
    let terminal_show: MaskShow = serde_json::from_value(reply["show"].clone()).unwrap();
    assert_eq!(terminal_show.face_id, show.face_id);
    assert_eq!(terminal_show.face_revision, show.face_revision);
    assert_ne!(terminal_show.show_id, show.show_id);
    assert_ne!(terminal_show.show.target_subject, show.show.target_subject);
    drop(peer);
    super::super::terminal_attach::retire_closed_attachment(&root, &mut runtime).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn installed_mcp_refuses_wrong_token_basis_replay_and_unexposed_resource() {
    let (mut runtime, root) = runtime();
    let token = [7; 32];
    for fault in ["token", "host", "boot", "revision", "body", "generation"] {
        let mut req = request(&runtime, &token);
        match fault {
            "token" => req.token[0] = 8,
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
        let (mut service, mut peer) = UnixStream::pair().unwrap();
        let worker = thread::spawn(move || {
            peer.write_all(MAGIC).unwrap();
            write_frame(&mut peer, &req, MAX_REQUEST).unwrap();
            read_frame::<AttachReply>(
                &mut peer,
                super::super::MAXIMUM_LOCAL_CONTROL_FRAME_BYTES,
                Instant::now() + DEADLINE,
            )
            .unwrap()
        });
        let before = runtime.host.advertisement().clone();
        super::super::client_frame::serve_client(&root, &mut service, &mut runtime, &token)
            .unwrap();
        assert!(matches!(
            worker.join().unwrap(),
            AttachReply::Refused { .. }
        ));
        assert_eq!(runtime.host.advertisement(), &before);
        assert!(runtime.mcp_route.is_none());
    }
    let req = request(&runtime, &token);
    let old_generation = req.offer_generation;
    let (mut service, peer) = UnixStream::pair().unwrap();
    let worker = thread::spawn(move || client(peer, req, "conduit://unexposed"));
    super::super::client_frame::serve_client(&root, &mut service, &mut runtime, &token).unwrap();
    let (_, response, receipt) = worker.join().unwrap();
    assert!(response["error"].is_object());
    assert!(matches!(receipt, AttachReply::Refused { .. }));
    assert!(runtime.mcp_route.is_none());
    assert!(!is_attached(&runtime));
    let mut replay = request(&runtime, &token);
    replay.offer_generation = old_generation;
    let (mut service, mut peer) = UnixStream::pair().unwrap();
    let worker = thread::spawn(move || {
        peer.write_all(MAGIC).unwrap();
        write_frame(&mut peer, &replay, MAX_REQUEST).unwrap();
        read_frame::<AttachReply>(
            &mut peer,
            super::super::MAXIMUM_LOCAL_CONTROL_FRAME_BYTES,
            Instant::now() + DEADLINE,
        )
        .unwrap()
    });
    super::super::client_frame::serve_client(&root, &mut service, &mut runtime, &token).unwrap();
    assert!(matches!(
        worker.join().unwrap(),
        AttachReply::Refused { .. }
    ));
    assert!(runtime.mcp_route.is_none());
    fs::remove_dir_all(root).unwrap();
}

/// Exercise the actual installed command, not the Rust bridge in-process.
/// The exact separately built product binary is required; normal unit runs do
/// not implicitly launch arbitrary binaries. Run explicitly with --ignored.
#[test]
#[ignore = "requires CONDUIT_MCP_STDIO_TEST_BIN naming the separately built exact product binary"]
fn actual_stdio_child_serves_one_selected_resource_and_retires_on_exit() {
    use std::{
        os::unix::{fs::PermissionsExt, net::UnixListener},
        process::{Command, Stdio},
    };
    let executable = std::env::var_os("CONDUIT_MCP_STDIO_TEST_BIN")
        .expect("exact installed product binary required");
    let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"stdio-proof","version":"1"}}});
    let ready = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    let list = json!({"jsonrpc":"2.0","id":2,"method":"resources/list"});
    let read_request = json!({"jsonrpc":"2.0","id":3,"method":"resources/read","params":{"uri":"conduit://selected-face/fact"}});
    let mut cases = Vec::new();
    for outcome in [
        "ok",
        "unexposed",
        "replay",
        "tools",
        "malformed",
        "truncated",
        "timeout",
        "eof",
    ] {
        let mut script = Vec::new();
        if outcome == "malformed" {
            script.extend_from_slice(b"{bad\n");
        } else if matches!(outcome, "truncated" | "timeout") {
            script.extend_from_slice(b"{\"jsonrpc\":\"2.0\"");
        } else if outcome != "eof" {
            let mut request = read_request.clone();
            match outcome {
                "unexposed" => request["params"]["uri"] = json!("conduit://unexposed"),
                "replay" => request["id"] = json!(2),
                "tools" => request["method"] = json!("tools/call"),
                _ => {}
            }
            for frame in [&init, &ready, &list, &request] {
                serde_json::to_writer(&mut script, frame).unwrap();
                script.push(b'\n');
            }
        }
        cases.push((outcome, script));
    }
    for (outcome, script) in cases {
        let (mut runtime, root) = runtime();
        let token = [7; 32];
        let control_token = root.join("control.token");
        fs::write(&control_token, token).unwrap();
        fs::set_permissions(&control_token, fs::Permissions::from_mode(0o600)).unwrap();
        let listener = UnixListener::bind(root.join("control.sock")).unwrap();
        listener.set_nonblocking(true).unwrap();
        let HostSource::Body { owner, .. } = &runtime.host else {
            unreachable!()
        };
        let before = owner.selected_mcp_resource_face().unwrap();
        let mut child = Command::new(&executable)
            .args(["body", "mcp", "--state-dir"])
            .arg(&root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(&script).unwrap();
        // For timeout, retain an open pipe with a partial line until the
        // bounded child refuses rather than allowing EOF to end the wait.
        let held_stdin = if outcome == "timeout" {
            Some(stdin)
        } else {
            drop(stdin);
            None
        };
        for _ in 0..2 {
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(error) => {
                        let _ = child.kill();
                        let _ = child.wait();
                        panic!("MCP child did not connect: {error}");
                    }
                }
            };
            super::super::client_frame::serve_client(&root, &mut stream, &mut runtime, &token)
                .unwrap();
        }
        // Child must exit; a stuck protocol bridge is a failed proof.
        let deadline = Instant::now() + Duration::from_secs(10);
        while child.try_wait().unwrap().is_none() {
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("MCP stdio child did not exit");
            }
            thread::sleep(Duration::from_millis(5));
        }
        drop(held_stdin);
        let output = child.wait_with_output().unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        let frames: Vec<Value> = stdout
            .lines()
            .map(|line| {
                serde_json::from_str(line).expect("stdout must contain only JSON-RPC frames")
            })
            .collect();
        assert!(frames.iter().all(|frame| frame["jsonrpc"] == "2.0"
            && frame
                .as_object()
                .unwrap()
                .keys()
                .all(|key| matches!(key.as_str(), "jsonrpc" | "id" | "result" | "error"))));
        if outcome == "ok" {
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(frames.len(), 3);
            assert!(frames[0]["result"]["capabilities"].get("tools").is_none());
            let resource: Value =
                serde_json::from_str(frames[2]["result"]["contents"][0]["text"].as_str().unwrap())
                    .unwrap();
            let fact = before
                .properties
                .iter()
                .find(|p| p.subject == "todo/list" && p.name == "remaining-count")
                .unwrap();
            assert_eq!(resource["value"], json!(fact.value));
            assert_eq!(resource["face"], json!(before.identity));
            assert!(runtime.mcp_route.is_none());
            assert!(!is_attached(&runtime));
        } else {
            assert!(!output.status.success());
            assert!(frames
                .iter()
                .all(|frame| frame["result"]["contents"].is_null()));
            if !matches!(outcome, "eof" | "truncated" | "timeout") {
                assert!(
                    frames.last().is_some_and(|last| last["error"].is_object()),
                    "{outcome}: {stdout}"
                );
            }
        }
        retire_closed_attachment(&root, &mut runtime).unwrap();
        assert!(!is_attached(&runtime));
        assert!(runtime.mcp_route.is_none());
        let HostSource::Body { owner, .. } = &runtime.host else {
            unreachable!()
        };
        assert_eq!(owner.selected_mcp_resource_face().unwrap(), before);
        drop(listener);
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn selected_mcp_provider_refuses_owner_start_before_detach() {
    let (mut runtime, root) = runtime();
    let (provider, _peer) = UnixStream::pair().unwrap();
    let HostSource::Body { owner, .. } = &mut runtime.host else {
        unreachable!()
    };
    let before = owner.selected_mcp_resource_face().unwrap();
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
    assert_eq!(
        runtime.start_owned_body(5000, None).unwrap_err(),
        "mcp-attachment-must-detach-before-start"
    );
    let HostSource::Body { owner, .. } = &mut runtime.host else {
        unreachable!()
    };
    assert_eq!(owner.selected_mcp_resource_face().unwrap(), before);
    owner.host.current_mut().detach_mcp_resource_mask().unwrap();
    fs::remove_dir_all(root).unwrap();
}

/// A real service loop, not a manual call to the retirement helper. The
/// finite one-shot provider must withdraw even when a peer pipelines data
/// that will never be read or the child cannot write its inherited stdout.
#[test]
#[ignore = "requires CONDUIT_MCP_STDIO_TEST_BIN naming the separately built exact product binary"]
fn actual_stdio_stalled_output_and_raw_pipelining_release_service() {
    use std::{
        fs::File,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::fs::PermissionsExt,
        },
        process::{Command, Stdio},
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
    };

    fn full_pipe(writer: &mut File) {
        // SAFETY: the live owned descriptor is the pipe write end.
        let fd = writer.as_raw_fd();
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        assert!(flags >= 0);
        assert_eq!(
            unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) },
            0
        );
        while writer.write(&[b'x'; 4096]).is_ok() {}
        while writer.write(&[b'x']).is_ok() {}
        assert_eq!(unsafe { libc::fcntl(fd, libc::F_SETFL, flags) }, 0);
    }
    let executable = std::env::var_os("CONDUIT_MCP_STDIO_TEST_BIN").unwrap();
    let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"stdio-pressure","version":"1"}}});
    let ready = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    let list = json!({"jsonrpc":"2.0","id":2,"method":"resources/list"});
    let read_request = json!({"jsonrpc":"2.0","id":3,"method":"resources/read","params":{"uri":"conduit://selected-face/fact"}});
    fn write_json(output: &mut impl Write, value: &Value) {
        serde_json::to_writer(&mut *output, value).unwrap();
        output.write_all(b"\n").unwrap();
        output.flush().unwrap();
    }

    for case in ["blocked-init", "blocked-final", "raw-pipeline"] {
        let (runtime, root) = runtime();
        let token = [7; 32];
        fs::write(root.join("control.token"), token).unwrap();
        fs::set_permissions(
            root.join("control.token"),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        let initial = request(&runtime, &token);
        let generation = runtime.host.advertisement().offer_generation;
        let HostSource::Body { owner, .. } = &runtime.host else {
            unreachable!()
        };
        let before = owner.selected_mcp_resource_face().unwrap();
        let retired = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let worker_retired = retired.clone();
        let worker_done = done.clone();
        let worker_root = root.clone();
        let (init, ready, list, read_request) = (
            init.clone(),
            ready.clone(),
            list.clone(),
            read_request.clone(),
        );
        let executable = executable.clone();
        let worker = thread::spawn(move || {
            // Actual service creates and owns the socket.
            let deadline = Instant::now() + Duration::from_secs(10);
            while !worker_root.join("control.sock").exists() {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(5));
            }
            if case == "raw-pipeline" {
                let mut peer = UnixStream::connect(worker_root.join("control.sock")).unwrap();
                peer.set_read_timeout(Some(Duration::from_secs(10)))
                    .unwrap();
                peer.write_all(MAGIC).unwrap();
                write_frame(&mut peer, &initial, MAX_REQUEST).unwrap();
                let ack: AttachReply = read_frame(
                    &mut peer,
                    super::super::MAXIMUM_LOCAL_CONTROL_FRAME_BYTES,
                    Instant::now() + DEADLINE,
                )
                .unwrap();
                assert!(matches!(ack, AttachReply::Attached { .. }));
                // All five frames arrive before any protocol response is read.
                for frame in [
                    &init,
                    &ready,
                    &list,
                    &read_request,
                    &json!({"jsonrpc":"2.0","id":4,"method":"resources/read","params":{"uri":"conduit://selected-face/fact"}}),
                ] {
                    send(&mut peer, frame.clone());
                }
                let mut reader = BufReader::new(peer);
                assert_eq!(read(&mut reader)["id"], 1);
                assert_eq!(read(&mut reader)["id"], 2);
                assert_eq!(read(&mut reader)["id"], 3);
                assert!(matches!(
                    read_frame_buffered(&mut reader),
                    AttachReply::Show { .. }
                ));
                // Keep the socket open with the unread fifth frame while the
                // actual service loop observes withdrawal, then drop it.
                while !worker_retired.load(Ordering::Acquire) {
                    assert!(Instant::now() < deadline);
                    thread::sleep(Duration::from_millis(5));
                }
                drop(reader);
            } else {
                let mut descriptors = [-1; 2];
                // SAFETY: pipe initializes two independent descriptors on success.
                assert_eq!(unsafe { libc::pipe(descriptors.as_mut_ptr()) }, 0);
                let (reader, mut writer) = unsafe {
                    (
                        File::from_raw_fd(descriptors[0]),
                        File::from_raw_fd(descriptors[1]),
                    )
                };
                if case == "blocked-init" {
                    full_pipe(&mut writer);
                }
                let mut child = Command::new(executable)
                    .args(["body", "mcp", "--state-dir"])
                    .arg(&worker_root)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::from(writer.try_clone().unwrap()))
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap();
                let mut stdin = child.stdin.take().unwrap();
                let mut reader = BufReader::new(reader);
                write_json(&mut stdin, &init);
                if case == "blocked-final" {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["id"], 1);
                    write_json(&mut stdin, &ready);
                    write_json(&mut stdin, &list);
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["id"], 2);
                    full_pipe(&mut writer);
                    write_json(&mut stdin, &read_request);
                }
                // Hold the full pipe and stdin; neither EOF nor draining can
                // rescue the child. The real service must nevertheless retire.
                while !worker_retired.load(Ordering::Acquire) || child.try_wait().unwrap().is_none()
                {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        panic!("{case}: child or selected route did not retire on deadline");
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                assert!(!child.wait().unwrap().success());
                drop(reader);
                drop(writer);
                drop(stdin);
            }
            worker_done.store(true, Ordering::Release);
        });
        let deadline = Instant::now() + Duration::from_secs(12);
        let result =
            super::super::service::serve_with_test_foreground(&root, runtime, &mut |runtime| {
                if !is_attached(runtime)
                    && runtime.mcp_route.is_none()
                    && runtime.host.advertisement().offer_generation.0 >= generation.0 + 2
                {
                    retired.store(true, Ordering::Release);
                    let HostSource::Body { owner, .. } = &runtime.host else {
                        unreachable!()
                    };
                    assert_eq!(owner.selected_mcp_resource_face().unwrap(), before);
                }
                if done.load(Ordering::Acquire) {
                    return Err("pressure-proof-complete".into());
                }
                if Instant::now() >= deadline {
                    return Err("pressure-proof-timeout".into());
                }
                Ok(())
            });
        assert_eq!(result.unwrap_err(), "pressure-proof-complete", "{case}");
        worker.join().unwrap();
        assert!(retired.load(Ordering::Acquire));
        fs::remove_dir_all(root).unwrap();
    }
}

/// Two separately launched real product commands and the ordinary installed
/// service: the waiting MCP process exposes no tools until the selected owner
/// terminal explicitly grants its session. Lost final stdout is unknown.
#[test]
#[ignore = "requires CONDUIT_MCP_STDIO_TEST_BIN naming the separately built exact product binary"]
fn actual_stdio_action_waits_for_explicit_owner_terminal_selection() {
    use std::{
        os::{fd::AsRawFd, unix::fs::PermissionsExt},
        process::{Command, Stdio},
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
    };
    fn write_json(output: &mut impl Write, value: &Value) {
        serde_json::to_writer(&mut *output, value).unwrap();
        output.write_all(b"\n").unwrap();
        output.flush().unwrap();
    }
    fn read_line(reader: &mut impl BufRead) -> String {
        let mut line = String::new();
        assert!(
            reader.read_line(&mut line).unwrap() != 0,
            "child closed unexpected output"
        );
        line
    }
    fn read_json(reader: &mut impl BufRead) -> Value {
        serde_json::from_str(&read_line(reader)).unwrap()
    }
    let executable = std::env::var_os("CONDUIT_MCP_STDIO_TEST_BIN").unwrap();
    for outcome in ["success", "lost-output"] {
        let (runtime, root) = runtime();
        let token = [7; 32];
        fs::write(root.join("control.token"), token).unwrap();
        fs::set_permissions(
            root.join("control.token"),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        let HostSource::Body { owner, .. } = &runtime.host else {
            unreachable!()
        };
        let before = owner.local_face_snapshot().unwrap();
        let done = Arc::new(AtomicBool::new(false));
        let worker_done = done.clone();
        let worker_root = root.clone();
        let executable = executable.clone();
        let worker = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(40);
            while !worker_root.join("control.sock").exists() {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(5));
            }
            let mut terminal = Command::new(&executable)
                .args(["body", "terminal", "--owner-show", "--state-dir"])
                .arg(&worker_root)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let mut terminal_in = terminal.stdin.take().unwrap();
            let mut terminal_out = BufReader::new(terminal.stdout.take().unwrap());
            loop {
                if read_line(&mut terminal_out).contains("Owner Body wardrobe:") {
                    break;
                }
                assert!(Instant::now() < deadline);
            }
            let mut mcp = Command::new(&executable)
                .args(["body", "mcp-action", "--state-dir"])
                .arg(&worker_root)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let mut mcp_in = mcp.stdin.take().unwrap();
            let mut mcp_out = BufReader::new(mcp.stdout.take().unwrap());
            let mut mcp_err = BufReader::new(mcp.stderr.take().unwrap());
            let pending = read_line(&mut mcp_err);
            let selection = pending
                .trim()
                .strip_prefix("Waiting for explicit owner terminal selection: ")
                .expect("pending selection affordance");
            assert!(selection.starts_with("mcp grant mcp-action/"));
            assert!(selection.ends_with(" todo.add"));
            // Standard MCP input is already waiting locally; the bridge
            // must not forward it or expose any output before owner grant.
            write_json(
                &mut mcp_in,
                &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"owner-stdio-proof","version":"1"}}}),
            );
            let mut poll = libc::pollfd {
                fd: mcp_out.get_ref().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            assert_eq!(unsafe { libc::poll(&mut poll, 1, 100) }, 0);
            // Actual idle service still responds to the real terminal user.
            terminal_in.write_all(b"actions\n").unwrap();
            terminal_in.flush().unwrap();
            loop {
                if read_line(&mut terminal_out).contains("action todo.add <text>") {
                    break;
                }
                assert!(Instant::now() < deadline);
            }
            terminal_in
                .write_all(format!("{selection}\n").as_bytes())
                .unwrap();
            terminal_in.flush().unwrap();
            drop(terminal_in);
            let mut rest = String::new();
            terminal_out.read_to_string(&mut rest).unwrap();
            assert!(
                terminal.wait().unwrap().success(),
                "terminal failed: {rest}"
            );
            assert!(
                rest.contains("Selected one MCP client for todo.add"),
                "{rest}"
            );

            let initialized = read_json(&mut mcp_out);
            assert_eq!(initialized["id"], 1);
            assert_eq!(initialized["result"]["capabilities"], json!({"tools":{}}));
            write_json(
                &mut mcp_in,
                &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            );
            write_json(
                &mut mcp_in,
                &json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
            );
            let listed = read_json(&mut mcp_out);
            assert_eq!(listed["result"]["tools"].as_array().unwrap().len(), 1);
            assert_eq!(listed["result"]["tools"][0]["name"], "todo.add");
            if outcome == "lost-output" {
                // Close inherited stdout before the tool request; the
                // ordinary owner still commits once, bridge cannot report it.
                drop(mcp_out);
                write_json(
                    &mut mcp_in,
                    &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"todo.add","arguments":{"text":"Owner selected process"}}}),
                );
                drop(mcp_in);
                assert!(!mcp.wait().unwrap().success());
                let mut diagnostic = String::new();
                mcp_err.read_to_string(&mut diagnostic).unwrap();
                assert!(
                    diagnostic.contains(super::super::CONTROL_OUTCOME_UNKNOWN),
                    "{diagnostic}"
                );
            } else {
                write_json(
                    &mut mcp_in,
                    &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"todo.add","arguments":{"text":"Owner selected process"}}}),
                );
                drop(mcp_in);
                let result = read_json(&mut mcp_out);
                assert_eq!(result["id"], 3);
                assert_eq!(result["result"]["isError"], false);
                let fact: Value =
                    serde_json::from_str(result["result"]["content"][0]["text"].as_str().unwrap())
                        .unwrap();
                assert_eq!(fact["stateRevision"], 2);
                assert_eq!(fact["readVerified"], true);
                assert!(fact["terminalSign"].is_string());
                let mut extra = String::new();
                assert_eq!(mcp_out.read_to_string(&mut extra).unwrap(), 0);
                assert!(mcp.wait().unwrap().success());
            }
            worker_done.store(true, Ordering::Release);
        });
        let deadline = Instant::now() + Duration::from_secs(45);
        let mut observed_waiting = false;
        let result =
            super::super::service::serve_with_test_foreground(&root, runtime, &mut |runtime| {
                if matches!(
                    runtime.mcp_action_selection,
                    Some(pending::Selection::Pending(_))
                ) {
                    let HostSource::Body { owner, .. } = &runtime.host else {
                        unreachable!()
                    };
                    assert_eq!(owner.local_face_snapshot().unwrap(), before);
                    assert!(runtime.terminal_route.is_some());
                    assert!(!is_attached(runtime));
                    observed_waiting = true;
                }
                if done.load(Ordering::Acquire) {
                    let HostSource::Body {
                        owner,
                        running: None,
                        ..
                    } = &runtime.host
                    else {
                        panic!("unexpected live workload")
                    };
                    let after = owner.local_face_snapshot().unwrap();
                    assert_eq!(after.basis.body_id, before.basis.body_id);
                    assert_eq!(
                        after
                            .subjects
                            .iter()
                            .filter(|s| s.name == "Owner selected process")
                            .count(),
                        1
                    );
                    assert_eq!(
                        owner.todo_verified_read_receipt().unwrap()["read_terminal"],
                        "Completed"
                    );
                    assert!(runtime.mcp_action_selection.is_none());
                    assert!(!is_attached(runtime));
                    assert!(runtime.terminal_route.is_none());
                    return Err("owner-selection-proof-complete".into());
                }
                if Instant::now() >= deadline {
                    return Err("owner-selection-proof-timeout".into());
                }
                Ok(())
            });
        assert_eq!(
            result.unwrap_err(),
            "owner-selection-proof-complete",
            "{outcome}"
        );
        worker.join().unwrap();
        assert!(observed_waiting);
        fs::remove_dir_all(root).unwrap();
    }
}
