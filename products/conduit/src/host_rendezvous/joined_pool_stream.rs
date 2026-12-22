//! Retain one joined pool member and poll its streamed outputs.

use super::{decode_joined, receive_joined, JoinedIngress, RendezvousLine};
use conduit_core::{ActivePlayIdentity, Plan, PoolSelectionEvidence};
use std::{path::Path, time::Duration};

pub(super) struct JoinedPoolStream<'a> {
    state_dir: &'a Path,
    member: Option<PreparedPoolMember>,
    poll_due: bool,
}

struct PreparedPoolMember {
    identity: ActivePlayIdentity,
    streamed: bool,
}

impl<'a> JoinedPoolStream<'a> {
    pub(super) fn new(state_dir: &'a Path) -> Self {
        Self {
            state_dir,
            member: None,
            poll_due: false,
        }
    }

    pub(super) fn prepared(&mut self, streamed: bool, identity: &ActivePlayIdentity) {
        self.member = Some(PreparedPoolMember {
            identity: identity.clone(),
            streamed,
        });
        self.poll_due = false;
    }

    pub(super) fn exchanged(&mut self) {
        self.poll_due = self.member.as_ref().is_some_and(|member| member.streamed);
    }

    pub(super) fn released(&mut self) {
        self.member = None;
        self.poll_due = false;
    }

    pub(super) fn receive(
        &mut self,
        line: &mut impl RendezvousLine,
    ) -> Result<JoinedIngress, String> {
        self.receive_with(line, crate::durable_host_control::poll_pool_stream)
    }

    fn receive_with(
        &mut self,
        line: &mut impl RendezvousLine,
        mut poll: impl FnMut(
            &Path,
            &str,
        )
            -> Result<crate::durable_host_control::DurableRemoteExchange, String>,
    ) -> Result<JoinedIngress, String> {
        // Give inbound credit and cancellation priority even during a burst.
        // A socket timeout must be positive. Back off only on empty polls.
        const BURST: Duration = Duration::from_millis(1);
        const IDLE: Duration = Duration::from_millis(25);
        let mut wait = BURST;
        while self.poll_due {
            if let Some(frame) = line.poll_receive(wait)? {
                return decode_joined(frame);
            }
            let active = self
                .member
                .as_ref()
                .ok_or("pool poll lost its retained remote Play")?;
            let exchange = poll(self.state_dir, active.identity.active_play_id.as_str())?;
            wait = if exchange.responses.is_empty() {
                (wait * 2).min(IDLE)
            } else {
                BURST
            };
            for response in exchange.responses {
                line.send(&response)?;
            }
            self.poll_due = exchange.active;
        }
        receive_joined(line)
    }
}

impl Drop for JoinedPoolStream<'_> {
    fn drop(&mut self) {
        if let Some(member) = self.member.as_ref() {
            if let Err(error) =
                crate::durable_host_control::release_remote(self.state_dir, &member.identity)
            {
                eprintln!("release disconnected pool member: {error}");
            }
        }
    }
}

pub(super) fn requires_stream(
    plan: &Plan,
    selection: &PoolSelectionEvidence,
    line: &impl RendezvousLine,
) -> Result<bool, String> {
    let streamed =
        plan.fragments
            .iter()
            .flat_map(|fragment| &fragment.shared_pools)
            .find(|pool| pool.pool_id == selection.pool_id)
            .is_some_and(|pool| {
                pool.member_front.outputs().iter().any(|port| {
                    port.value_kind.as_str() == conduit_ai::GENERATED_TEXT_CHUNK_VALUE_KIND
                })
            });
    if streamed && !line.supports_interruptible_exchange() {
        return Err("streamed pool requires an interruptible joined Line".into());
    }
    Ok(streamed)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use conduit_core::bind_active_play;
    use std::{
        fs,
        io::{Read, Write},
        os::unix::{fs::DirBuilderExt, net::UnixListener},
        thread,
        time::{Instant, SystemTime, UNIX_EPOCH},
    };

    #[test]
    fn disconnected_single_result_releases_exact_play_over_durable_control() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("conduit-pool-{}-{unique}", std::process::id()));
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory)
            .unwrap();
        let token = [42_u8; 32];
        fs::write(directory.join("control.token"), token).unwrap();
        let listener = UnixListener::bind(directory.join("control.sock")).unwrap();
        listener.set_nonblocking(true).unwrap();
        let identity = bind_active_play(
            &"plan/pool-release".into(),
            &"host/pool-release".into(),
            &"boot/pool-release".into(),
            7,
        );
        let received = thread::scope(|scope| {
            let service = scope.spawn(|| {
                let expires = Instant::now() + Duration::from_secs(2);
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            if Instant::now() >= expires {
                                return None;
                            }
                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(error) => panic!("accept fixture control: {error}"),
                    }
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut request = Vec::new();
                stream.read_to_end(&mut request).unwrap();
                stream
                    .write_all(br#"{"kind":"remote-released","protocol":1}"#)
                    .unwrap();
                Some(serde_json::from_slice::<serde_json::Value>(&request).unwrap())
            });
            {
                let mut line = JoinedPoolStream::new(&directory);
                line.prepared(false, &identity);
                line.exchanged();
                assert!(!line.poll_due);
            }
            service.join().unwrap()
        });
        drop(listener);
        fs::remove_dir_all(directory).unwrap();
        assert_eq!(
            received.unwrap(),
            serde_json::json!({
                "kind": "release-remote",
                "protocol": 1,
                "token": token,
                "identity": identity,
            })
        );
    }

    #[derive(Default)]
    struct ScriptedLine {
        waits: Vec<Duration>,
        sent: Vec<Vec<u8>>,
        inbound: Option<Vec<u8>>,
    }

    impl RendezvousLine for ScriptedLine {
        fn receive(&mut self) -> Result<Vec<u8>, String> {
            Ok(b"CNDSidle".to_vec())
        }
        fn poll_receive(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, String> {
            self.waits.push(wait);
            Ok(self.inbound.take())
        }
        fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
            self.sent.push(bytes.to_vec());
            Ok(())
        }
        fn close(&mut self) -> Result<(), String> {
            unreachable!()
        }
    }

    #[test]
    fn inbound_preempts_poll_and_progress_restores_short_wait_until_terminal() {
        let identity = bind_active_play(
            &"plan/stream".into(),
            &"host/stream".into(),
            &"boot/stream".into(),
            1,
        );
        let mut stream = JoinedPoolStream::new(Path::new("fixture"));
        stream.prepared(true, &identity);
        stream.exchanged();
        let mut line = ScriptedLine {
            inbound: Some(b"CNDScredit".to_vec()),
            ..Default::default()
        };
        let first = stream
            .receive_with(&mut line, |_, _| panic!("inbound first"))
            .unwrap();
        assert!(matches!(first, JoinedIngress::Frame(bytes) if bytes == b"CNDScredit"));
        stream.exchanged();
        let mut count = 0;
        let next = stream
            .receive_with(&mut line, |_, play| {
                assert_eq!(play, identity.active_play_id.as_str());
                count += 1;
                assert!(count <= 9);
                Ok(crate::durable_host_control::DurableRemoteExchange {
                    responses: if count < 7 { vec![] } else { vec![vec![count]] },
                    active: count < 9,
                })
            })
            .unwrap();
        assert!(matches!(next, JoinedIngress::Frame(bytes) if bytes == b"CNDSidle"));
        assert!(!stream.poll_due);
        stream.released();
        assert_eq!(line.sent, [vec![7], vec![8], vec![9]]);
        assert_eq!(
            line.waits,
            [1, 1, 2, 4, 8, 16, 25, 25, 1, 1].map(Duration::from_millis)
        );
    }
}
