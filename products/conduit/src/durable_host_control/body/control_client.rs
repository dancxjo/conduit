//! One finite local control round trip. A lost reply is an unknown outcome:
//! the owner may already have accepted and applied the request.

use std::{
    io::{Read, Write},
    path::Path,
    time::{Duration, Instant},
};

use socket2::{Domain, SockAddr, Socket, Type};

use super::super::{Request, Response, CONTROL_OUTCOME_UNKNOWN, MAXIMUM_LOCAL_CONTROL_FRAME_BYTES};
use super::{CONTROL_DEADLINE, TODO_ACTION_DEADLINE};

pub(crate) fn call(state_dir: &Path, mut request: Request) -> Result<Response, String> {
    let deadline = match &request {
        #[cfg(target_os = "linux")]
        Request::Notebook { .. } => TODO_ACTION_DEADLINE,
        #[cfg(target_os = "linux")]
        Request::MemberRecordingPublish { maximum_millis, .. } => {
            Duration::from_millis((*maximum_millis).min(60_000)) + CONTROL_DEADLINE
        }
        Request::BodyInteraction { interaction, .. }
        | Request::BodyBrowserInteraction { interaction, .. }
        | Request::BodyNativeGuestInteraction { interaction, .. }
            if interaction.action_id.starts_with("todo.")
                || interaction.action_id.starts_with("notebook.") =>
        {
            TODO_ACTION_DEADLINE
        }
        #[cfg(unix)]
        Request::BodyAttachedTerminalInteraction { interaction, .. }
            if interaction.action_id.starts_with("todo.")
                || interaction.action_id.starts_with("notebook.") =>
        {
            TODO_ACTION_DEADLINE
        }
        // Crib projects the checked inventory and verifies the current Show
        // on every typed edit. Birth also publishes the retained workset.
        Request::BirthWidgetFace { .. } | Request::BirthInteraction { .. } => {
            Duration::from_secs(20)
        }
        // Completion durably commits membership before returning its snapshot.
        // Windows can take longer than the deadline for ordinary control calls.
        #[cfg(windows)]
        Request::BodyBrowserComplete { .. } => Duration::from_secs(10),
        // Member preparation funds and lowers the selected fragment before
        // replying, just as local Body Start does.
        Request::StartupMember { command, .. } => match command.as_ref() {
            // Resume rechecks retained custody and the current offer before
            // replying. The signed challenge still owns its own expiry.
            super::super::startup_member::Command::BeginResume { .. }
            | super::super::startup_member::Command::Resume { .. } => Duration::from_secs(10),
            super::super::startup_member::Command::Prepare { .. } => Duration::from_secs(10),
            // Keep time for the member to lower and fund a larger checked
            // fragment while leaving margin for the 30 s startup carrier.
            super::super::startup_member::Command::PrepareFragments { .. } => {
                Duration::from_secs(25)
            }
            // These startup operations revalidate the selected member before
            // changing or confirming retained preparation.
            super::super::startup_member::Command::ArmFragmentCord { .. }
            | super::super::startup_member::Command::ConfirmFragmentCords { .. }
            | super::super::startup_member::Command::CommitFragments { .. }
            | super::super::startup_member::Command::AbortFragments { .. } => {
                Duration::from_secs(10)
            }
            // Advancing can also perform bounded authenticated line startup.
            super::super::startup_member::Command::AdvanceFragmentCords { .. } => {
                Duration::from_secs(25)
            }
            // The selected TCP connection has its own checked 30 s ceiling.
            // Allow the local reply time after that bounded operation.
            super::super::startup_member::Command::PrepareFragmentCord { .. } => {
                Duration::from_secs(30) + CONTROL_DEADLINE
            }
            _ => CONTROL_DEADLINE,
        },
        // Start prepares the selected workset before acknowledging the request.
        Request::BodyStart { .. }
        | Request::BodyStartRenewing { .. }
        | Request::BodyReturn { .. } => Duration::from_secs(10),
        #[cfg(target_os = "linux")]
        Request::BodyAdoptWorkset { .. } => Duration::from_secs(10),
        _ => CONTROL_DEADLINE,
    };
    let mut bytes = serde_json::to_vec(&request)
        .map_err(|error| format!("encode local control request: {error}"))?;
    clear_token(&mut request);
    if bytes.len() > MAXIMUM_LOCAL_CONTROL_FRAME_BYTES {
        bytes.fill(0);
        return Err("local control request violates its finite bound".into());
    }
    let result = round_trip(&state_dir.join("control.sock"), &bytes, deadline);
    bytes.fill(0);
    result
}

fn round_trip(path: &Path, bytes: &[u8], maximum: Duration) -> Result<Response, String> {
    let deadline = Instant::now() + maximum;
    let mut stream = Socket::new(Domain::UNIX, Type::STREAM, None)
        .map_err(|error| format!("open local control socket: {error}"))?;
    let address =
        SockAddr::unix(path).map_err(|error| format!("address local control socket: {error}"))?;
    stream
        .connect_timeout(&address, remaining(deadline)?)
        .map_err(|_| CONTROL_OUTCOME_UNKNOWN.to_owned())?;
    let mut sent = 0;
    while sent < bytes.len() {
        stream
            .set_write_timeout(Some(remaining(deadline)?))
            .map_err(|_| CONTROL_OUTCOME_UNKNOWN.to_owned())?;
        match stream.write(&bytes[sent..]) {
            Ok(0) => return Err(CONTROL_OUTCOME_UNKNOWN.into()),
            Ok(count) => sent += count,
            Err(_) => return Err(CONTROL_OUTCOME_UNKNOWN.into()),
        }
    }
    stream
        .shutdown(std::net::Shutdown::Write)
        .map_err(|_| CONTROL_OUTCOME_UNKNOWN.to_owned())?;
    read_reply(&mut stream, deadline)
}

fn read_reply(stream: &mut Socket, deadline: Instant) -> Result<Response, String> {
    let mut response = Vec::with_capacity(4096);
    let mut chunk = [0_u8; 4096];
    let mut drain_without_blocking = false;
    loop {
        let timeout = remaining(deadline)?;
        if !drain_without_blocking {
            match stream.set_read_timeout(Some(timeout)) {
                Ok(()) => {}
                Err(error)
                    if cfg!(target_os = "macos")
                        && error.kind() == std::io::ErrorKind::InvalidInput =>
                {
                    // Darwin can reject socket options after both halves close,
                    // even when the owner's reply is still buffered.
                    stream
                        .set_nonblocking(true)
                        .map_err(|_| CONTROL_OUTCOME_UNKNOWN.to_owned())?;
                    drain_without_blocking = true;
                }
                Err(_) => return Err(CONTROL_OUTCOME_UNKNOWN.into()),
            }
        }
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => {
                if response.len().saturating_add(count) > MAXIMUM_LOCAL_CONTROL_FRAME_BYTES {
                    return Err(CONTROL_OUTCOME_UNKNOWN.into());
                }
                response.extend_from_slice(&chunk[..count]);
            }
            Err(_) => return Err(CONTROL_OUTCOME_UNKNOWN.into()),
        }
    }
    serde_json::from_slice(&response).map_err(|_| CONTROL_OUTCOME_UNKNOWN.into())
}

fn remaining(deadline: Instant) -> Result<Duration, String> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|remaining| !remaining.is_zero())
        .ok_or_else(|| CONTROL_OUTCOME_UNKNOWN.into())
}

fn clear_token(request: &mut Request) {
    match request {
        #[cfg(target_os = "linux")]
        Request::BodyAdoptWorkset { token, .. } => token.fill(0),

        #[cfg(all(test, feature = "member-return-prototype"))]
        Request::BodyMemberImageReturn { token, .. } => token.fill(0),
        #[cfg(target_os = "linux")]
        Request::Notebook { token, .. }
        | Request::MemberRecordingBegin { token, .. }
        | Request::MemberRecordingPublish { token, .. }
        | Request::MemberRecordingRecover { token, .. } => token.fill(0),
        Request::BodyInspect { token, .. }
        | Request::BodyInvite { token, .. }
        | Request::BodyPrepareInvitationRoute { token, .. }
        | Request::BodyAdmit { token, .. }
        | Request::BodyBrowserStart { token, .. }
        | Request::BodyBrowserBegin { token, .. }
        | Request::BodyBrowserComplete { token, .. }
        | Request::BodyBrowserOffer { token, .. }
        | Request::BodyBrowserMaskRoute { token, .. }
        | Request::BodyBrowserShow { token, .. }
        | Request::BodyBrowserWardrobe { token, .. }
        | Request::BodyBrowserComponentMask { token, .. }
        | Request::BodyBrowserAbort { token, .. }
        | Request::BodyBrowserCancel { token, .. }
        | Request::BodyBrowserLeave { token, .. }
        | Request::BodyMemberCarrierBegin { token, .. }
        | Request::BodyMemberCarrierComplete { token, .. }
        | Request::BodyMemberCarrierRetire { token, .. }
        | Request::BodyMemberLeave { token, .. }
        | Request::BodyReturn { token, .. }
        | Request::BodyMemberReturnBegin { token, .. }
        | Request::BodyMemberReturnComplete { token, .. }
        | Request::Face { token, .. }
        | Request::BodyLocalFace { token, .. }
        | Request::BodyClaimAlarm { token, .. }
        | Request::BodySettleAlarm { token, .. }
        | Request::BodyLocalWardrobe { token, .. }
        | Request::BodyNativeMaskRoute { token, .. }
        | Request::BodyNativeComponentMask { token, .. }
        | Request::BodyNativeMaskShow { token, .. }
        | Request::BirthWidgetFace { token, .. }
        | Request::BirthInteraction { token, .. }
        | Request::BodyInteraction { token, .. }
        | Request::BodyBrowserInteraction { token, .. }
        | Request::BodyNativeGuestInteraction { token, .. }
        | Request::BodyStart { token, .. }
        | Request::BodyStartRenewing { token, .. }
        | Request::StartupMember { token, .. }
        | Request::BodyMemberCarrierReceiver { token, .. }
        | Request::BodyLull { token, .. }
        | Request::BodyMaintenanceLull { token, .. }
        | Request::InspectWorkerText { token, .. }
        | Request::CompleteWorkerText { token, .. }
        | Request::Status { token, .. } => token.fill(0),
        #[cfg(unix)]
        Request::BodyAttachedTerminalInteraction { token, .. }
        | Request::BodyAttachedTerminalWardrobe { token, .. }
        | Request::BodyAttachedTerminalRefreshShow { token, .. } => token.fill(0),
        Request::Join { .. }
        | Request::InstallBodyContext { .. }
        | Request::ObserveLocalModelPool { .. }
        | Request::PrepareRemote { .. }
        | Request::PreparePoolMember { .. }
        | Request::PollPoolStream { .. }
        | Request::ExchangeRemote { .. }
        | Request::ReleaseRemote { .. } => {
            unreachable!("Body control client only sends Body and Birth requests")
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::durable_host_control::PROTOCOL;
    use std::{
        fs,
        os::{
            fd::OwnedFd,
            unix::net::{UnixListener, UnixStream},
        },
        sync::mpsc,
        thread,
        time::{SystemTime, UNIX_EPOCH},
    };

    #[test]
    fn startup_control_and_explicit_identity_setup_scrub_original_tokens() {
        let mut requests = [
            Request::Status {
                protocol: 1,
                token: vec![9; 32],
            },
            Request::StartupMember {
                protocol: 1,
                token: vec![9; 32],
                command: Box::new(crate::durable_host_control::startup_member::Command::Poll {
                    session_id: [1; 32],
                    preparation_id: "prep/test".into(),
                }),
            },
            Request::BodyMemberCarrierReceiver {
                protocol: 1,
                token: vec![9; 32],
            },
        ];
        for request in &mut requests {
            clear_token(request);
            match request {
                Request::Status { token, .. }
                | Request::StartupMember { token, .. }
                | Request::BodyMemberCarrierReceiver { token, .. } => assert_eq!(token, &[0; 32]),
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn accepted_request_with_no_reply_has_an_unknown_outcome() {
        let directory = std::env::temp_dir().join(format!(
            "conduit-control-timeout-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("control.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let (finished, release) = mpsc::channel();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            stream.read_to_end(&mut request).unwrap();
            assert_eq!(request, b"{}");
            release.recv_timeout(Duration::from_secs(3)).unwrap();
        });
        assert!(
            matches!(round_trip(&path, b"{}", CONTROL_DEADLINE), Err(code) if code == CONTROL_OUTCOME_UNKNOWN)
        );
        finished.send(()).unwrap();
        server.join().unwrap();
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn local_control_request_uses_the_servers_finite_bound() {
        // Transport fixture: application identity validation belongs to the owner.
        let request = |size| Request::BodyBrowserStart {
            protocol: 1,
            token: vec![7; 32],
            expected_host_id: "x".repeat(size),
            new_host_verifying_key: None,
            maximum_millis: 10,
        };
        let directory = std::env::temp_dir().join(format!(
            "conduit-control-request-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        let listener = UnixListener::bind(directory.join("control.sock")).unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).unwrap();
            assert!(bytes.len() > 512 * 1024 && bytes.len() < MAXIMUM_LOCAL_CONTROL_FRAME_BYTES);
            let decoded: Request = serde_json::from_slice(&bytes).unwrap();
            assert!(
                matches!(decoded, Request::BodyBrowserStart { expected_host_id, .. }
                if expected_host_id.len() == 600 * 1024)
            );
            let response = Response::BodyTruth {
                protocol: 1,
                truth: serde_json::json!({}),
            };
            stream
                .write_all(&serde_json::to_vec(&response).unwrap())
                .unwrap();
        });
        assert!(matches!(
            call(&directory, request(600 * 1024)).unwrap(),
            Response::BodyTruth { .. }
        ));
        server.join().unwrap();
        assert!(
            matches!(call(&directory, request(MAXIMUM_LOCAL_CONTROL_FRAME_BYTES)),
            Err(code) if code == "local control request violates its finite bound")
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn local_control_reads_the_buffered_reply_after_both_halves_close() {
        let (client, mut owner) = UnixStream::pair().unwrap();
        let mut client = Socket::from(OwnedFd::from(client));
        client.shutdown(std::net::Shutdown::Write).unwrap();
        let truth = serde_json::json!({"state": "retained"});
        let response = Response::BodyTruth {
            protocol: PROTOCOL,
            truth: truth.clone(),
        };
        owner
            .write_all(&serde_json::to_vec(&response).unwrap())
            .unwrap();
        drop(owner);

        assert!(matches!(
            read_reply(&mut client, Instant::now() + CONTROL_DEADLINE),
            Ok(Response::BodyTruth { protocol: PROTOCOL, truth: received }) if received == truth
        ));
    }

    #[test]
    fn local_control_reply_uses_its_distinct_finite_response_bound() {
        fn reply(payload_bytes: usize) -> Result<Response, String> {
            let directory = std::env::temp_dir().join(format!(
                "conduit-control-reply-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
            ));
            fs::create_dir(&directory).unwrap();
            let path = directory.join("control.sock");
            let listener = UnixListener::bind(&path).unwrap();
            let server = thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_write_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut request = Vec::new();
                stream.read_to_end(&mut request).unwrap();
                assert_eq!(request, b"{}");
                let response = serde_json::to_vec(&Response::BodyTruth {
                    protocol: 1,
                    truth: serde_json::json!({"payload":"x".repeat(payload_bytes)}),
                })
                .unwrap();
                // Refusing an oversized reply closes the peer mid-write.
                let _ = stream.write_all(&response);
            });
            let result = round_trip(&path, b"{}", Duration::from_secs(3));
            server.join().unwrap();
            fs::remove_dir_all(directory).unwrap();
            result
        }

        assert_eq!(super::super::super::MAXIMUM_CONTROL_FRAME_BYTES, 512 * 1024);
        assert_eq!(MAXIMUM_LOCAL_CONTROL_FRAME_BYTES, 2 * 1024 * 1024);
        match reply(600 * 1024).unwrap() {
            Response::BodyTruth { protocol, truth } => {
                assert_eq!(protocol, 1);
                assert_eq!(truth["payload"].as_str().unwrap().len(), 600 * 1024);
            }
            _ => panic!("the finite local Body response must survive the round trip"),
        }
        assert!(matches!(reply(MAXIMUM_LOCAL_CONTROL_FRAME_BYTES + 1),
            Err(code) if code == CONTROL_OUTCOME_UNKNOWN));
    }
}
