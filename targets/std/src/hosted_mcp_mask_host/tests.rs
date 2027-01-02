use super::*;
use conduit_body::Body;
use conduit_face::{BodyFace, FaceContext, FaceFocus, ManifestationLifecycle};
use std::io::{BufRead, BufReader};

fn body_face() -> (Body, Face) {
    let body = Body::born(
        "source/mcp-disposable".into(),
        "checked/mcp-disposable".into(),
        1,
        "sign/mcp-disposable".into(),
    )
    .unwrap();
    let face = BodyFace::project(
        &body,
        None,
        1,
        FaceContext::Overview,
        FaceFocus::Body,
        vec![],
    )
    .unwrap()
    .face;
    (body, face)
}

fn send(stream: &mut UnixStream, value: Value) {
    serde_json::to_writer(&mut *stream, &value).unwrap();
    stream.write_all(b"\n").unwrap();
    stream.flush().unwrap();
}
fn read(reader: &mut BufReader<UnixStream>) -> Value {
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}
fn client(stream: UnixStream, method: &str, uri: &str, repeat_id: bool) -> Value {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut writer = stream.try_clone().unwrap();
    let mut reader = BufReader::new(stream);
    send(
        &mut writer,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":PROTOCOL,"capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
    );
    let init = read(&mut reader);
    assert_eq!(init["result"]["protocolVersion"], PROTOCOL);
    assert!(init["result"]["capabilities"].get("tools").is_none());
    send(
        &mut writer,
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    );
    send(
        &mut writer,
        json!({"jsonrpc":"2.0","id":2,"method":"resources/list"}),
    );
    let list = read(&mut reader);
    assert_eq!(list["result"]["resources"].as_array().unwrap().len(), 1);
    assert_eq!(list["result"]["resources"][0]["uri"], RESOURCE_URI);
    send(
        &mut writer,
        json!({"jsonrpc":"2.0","id":if repeat_id {2} else {3},"method":method,"params":{"uri":uri}}),
    );
    read(&mut reader)
}

#[test]
fn selected_mcp_resource_uses_real_flush_and_distinct_read_only_show() {
    let (body, face) = body_face();
    let fact = face
        .properties
        .first()
        .expect("Body has a semantic property")
        .clone();
    let before = format!("{body:?}");
    let linear = conduit_face::render_linear_face(&face).unwrap();
    assert_eq!(linear.face_id, face.identity);
    assert!(linear.lines.iter().any(|line| line.starts_with(&format!(
        "PROPERTY subject={:?} name={:?}",
        fact.subject, fact.name
    ))));
    let mut host = StdHost::new();
    let initial = host.advertisement().clone();
    let (service, peer) = UnixStream::pair().unwrap();
    host.attach_mcp_resource_mask(service, &face, fact.subject.clone(), fact.name.clone())
        .unwrap();
    let selected = host.advertisement().clone();
    assert_ne!(initial.offer_generation, selected.offer_generation);
    assert!(selected
        .capabilities
        .iter()
        .any(|offer| offer.capability_id.as_str() == "mcp/render"));
    assert!(selected
        .capabilities
        .iter()
        .filter(|offer| offer.capability_id.as_str() == "mcp/closed-input")
        .all(|offer| offer.host_calls.is_empty() && offer.resource_requirements.is_empty()));
    let (terminal, _other) = UnixStream::pair().unwrap();
    assert!(host.attach_terminal_mask(terminal).is_err());
    let (release, wait) = std::sync::mpsc::sync_channel::<()>(1);
    let reader = std::thread::spawn(move || {
        let response = client(
            peer.try_clone().unwrap(),
            "resources/read",
            RESOURCE_URI,
            false,
        );
        wait.recv().unwrap();
        response
    });
    let show = host.present_attached_mcp_resource(&face).unwrap();
    release.send(()).unwrap();
    let response = reader.join().unwrap();
    assert_eq!(response["id"], 3);
    let selected_fact: Value =
        serde_json::from_str(response["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        selected_fact,
        json!({"body":body.body_id,"face":face.identity,"revision":face.revision,"subject":fact.subject,"name":fact.name,"value":fact.value})
    );
    assert_eq!(show.face_id, face.identity);
    assert_eq!(show.show.lifecycle, ManifestationLifecycle::Available);
    assert_eq!(
        show.show.presenter_implementation_id.as_str(),
        "face/renderer-mcp-resource@1"
    );
    assert_eq!(show.show.target_subject, "mcp/resource");
    assert_eq!(show.show.host_id, selected.host_id);
    assert_eq!(show.show.boot_id, selected.boot_id);
    assert_eq!(show.show.offer_generation, selected.offer_generation);
    assert_eq!(
        show.show.signs.last().unwrap().sign_id.as_str(),
        "std/mcp/available/0"
    );
    assert!(host.present_attached_mcp_resource(&face).is_err());
    assert!(!host
        .advertisement()
        .capabilities
        .iter()
        .any(|offer| offer.capability_id.as_str() == "mcp/render"));
    assert_ne!(
        host.advertisement().offer_generation,
        selected.offer_generation
    );
    // Independently present the same immutable Face with an actual terminal
    // provider; the canonical meaning is shared, its Show and carrier are not.
    let (service, mut foreground) = UnixStream::pair().unwrap();
    host.attach_terminal_mask(service).unwrap();
    let (release, wait) = std::sync::mpsc::sync_channel::<()>(1);
    let terminal = std::thread::spawn(move || {
        let mut output = Vec::new();
        let receipt = crate::hosted_terminal_mask_host::receive_terminal_frame_and_ack(
            &mut foreground,
            &mut output,
        )
        .unwrap();
        wait.recv().unwrap();
        (receipt, output)
    });
    let terminal_show = host.present_attached_terminal_face(&face).unwrap();
    release.send(()).unwrap();
    let (_, output) = terminal.join().unwrap();
    assert!(!output.is_empty());
    assert_eq!(terminal_show.face_id, show.face_id);
    assert_eq!(terminal_show.face_revision, show.face_revision);
    assert_ne!(terminal_show.show_id, show.show_id);
    assert_ne!(terminal_show.show.target_subject, show.show.target_subject);
    host.detach_terminal_mask().unwrap();
    assert_eq!(format!("{body:?}"), before);
}

#[test]
fn selected_mcp_refuses_wrong_body_unexposed_uri_and_repeated_id_without_show() {
    let (_body, face) = body_face();
    let fact = face.properties.first().unwrap();
    let mut host = StdHost::new();
    let (service, _peer) = UnixStream::pair().unwrap();
    let other = Body::born(
        "source/not-selected".into(),
        "checked/not-selected".into(),
        1,
        "sign/not-selected".into(),
    )
    .unwrap();
    let other_face = BodyFace::project(
        &other,
        None,
        1,
        FaceContext::Overview,
        FaceFocus::Body,
        vec![],
    )
    .unwrap()
    .face;
    let other_fact = other_face.properties.first().unwrap();
    host.attach_mcp_resource_mask(
        service,
        &other_face,
        other_fact.subject.clone(),
        other_fact.name.clone(),
    )
    .unwrap();
    assert!(host.present_attached_mcp_resource(&face).is_err());
    assert!(!host.mcp_resource_attachment_is_live().unwrap());
    for (method, uri, repeat) in [
        ("resources/read", "conduit://unexposed", false),
        ("resources/read", RESOURCE_URI, true),
        ("tools/call", RESOURCE_URI, false),
    ] {
        let (service, peer) = UnixStream::pair().unwrap();
        host.attach_mcp_resource_mask(service, &face, fact.subject.clone(), fact.name.clone())
            .unwrap();
        let thread = std::thread::spawn(move || client(peer, method, uri, repeat));
        assert!(host.present_attached_mcp_resource(&face).is_err());
        assert!(thread.join().unwrap()["error"].is_object());
        assert!(!host.mcp_resource_attachment_is_live().unwrap());
        assert!(!host
            .advertisement()
            .resources
            .iter()
            .any(|r| r.pool_id.as_str() == "mcp/output"));
    }
    let (service, peer) = UnixStream::pair().unwrap();
    host.attach_mcp_resource_mask(service, &face, fact.subject.clone(), fact.name.clone())
        .unwrap();
    drop(peer);
    assert!(host.present_attached_mcp_resource(&face).is_err());
    assert!(!host.mcp_resource_attachment_is_live().unwrap());
}

#[test]
fn selected_mcp_refuses_replaced_host_offer_and_stale_face() {
    let (body, face) = body_face();
    let fact = face.properties.first().unwrap();
    let mut host = StdHost::new();
    let (service, _peer) = UnixStream::pair().unwrap();
    host.attach_mcp_resource_mask(service, &face, fact.subject.clone(), fact.name.clone())
        .unwrap();
    let selected = host.advertisement().clone();
    let mut execution = mcp::HostedMcpMaskExecution::new_attached(&selected).unwrap();
    let mut other_boot = selected.clone();
    other_boot.boot_id = "boot/mcp-other".into();
    assert!(execution.begin(&other_boot, &face).is_err());
    let newer = BodyFace::project(
        &body,
        None,
        2,
        FaceContext::Overview,
        FaceFocus::Body,
        vec![],
    )
    .unwrap()
    .face;
    assert!(host.present_attached_mcp_resource(&newer).is_err());
    assert!(!host.mcp_resource_attachment_is_live().unwrap());
    let mut execution = mcp::HostedMcpMaskExecution::new_attached(&selected).unwrap();
    assert!(execution.begin(host.advertisement(), &face).is_err());
}

#[test]
fn selected_mcp_validates_proposals_before_negotiating() {
    let init = json!({"capabilities":{},"clientInfo":{"name":"client","version":"1"}});
    assert!(!valid_resource_initialize(&init));
    let mut params = init;
    for bad in [
        json!(null),
        json!(42),
        json!(""),
        json!("2025-02-29"),
        json!("2025-11-25x"),
        json!("2025/11/25"),
        json!("2025-13-01"),
    ] {
        params["protocolVersion"] = bad;
        assert!(!valid_resource_initialize(&params));
    }
    for valid in [PROTOCOL, "2025-11-25", "2024-02-29"] {
        params["protocolVersion"] = json!(valid);
        assert!(valid_resource_initialize(&params));
    }
    for field in ["capabilities", "clientInfo"] {
        let mut bad = params.clone();
        bad[field] = Value::Null;
        assert!(!valid_resource_initialize(&bad));
    }
}
