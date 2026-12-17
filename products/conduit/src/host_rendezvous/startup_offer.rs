//! Exact startup advertisement commitment, streamed without a second owned catalog.
use conduit_core::HostAdvertisement;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{self, Write};

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StartupOfferCommitment {
    pub(crate) bytes: u64,
    pub(crate) sha256: [u8; 32],
}

impl StartupOfferCommitment {
    pub(crate) fn observe(advertisement: &HostAdvertisement) -> Result<Self, String> {
        let mut output = DigestWriter::default();
        serde_json::to_writer(&mut output, advertisement)
            .map_err(|error| format!("commit exact startup Host advertisement: {error}"))?;
        Ok(Self {
            bytes: output.bytes,
            sha256: output.digest.finalize().into(),
        })
    }

    pub(crate) fn requires_compact_startup(&self) -> bool {
        // Leave space for the ordinary Host envelope around the advertisement.
        self.bytes
            > (conduit_std_host::body_execution::STARTUP_MEMBER_CONTROL_FRAME_BYTES - 4096) as u64
    }
}

#[derive(Default)]
struct DigestWriter {
    bytes: u64,
    digest: Sha256,
}

impl Write for DigestWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.bytes = self
            .bytes
            .checked_add(bytes.len() as u64)
            .ok_or_else(|| io::Error::other("startup advertisement byte count overflow"))?;
        self.digest.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_startup_commitment_covers_the_complete_canonical_offer() {
        let mut advertisement = conduit_std_host::StdHost::new().advertisement().clone();
        let canonical = serde_json::to_vec(&advertisement).unwrap();
        let actual = StartupOfferCommitment::observe(&advertisement).unwrap();
        assert_eq!(actual.bytes, canonical.len() as u64);
        assert_eq!(actual.sha256, <[u8; 32]>::from(Sha256::digest(&canonical)));
        assert!(actual.requires_compact_startup());
        advertisement.offer_generation.0 += 1;
        assert_ne!(
            actual,
            StartupOfferCommitment::observe(&advertisement).unwrap()
        );
    }

    #[test]
    fn only_secure_startup_gets_a_compact_reply_and_cannot_enter_invitation() {
        use super::super::{run_session_with_join, RendezvousLine};
        use crate::durable_host_control::DurableHostTruth;
        use serde_json::json;
        use std::{collections::VecDeque, path::Path};

        struct Line {
            input: VecDeque<Vec<u8>>,
            output: Vec<Vec<u8>>,
            authenticated: bool,
        }
        impl RendezvousLine for Line {
            fn receive(&mut self) -> Result<Vec<u8>, String> {
                self.input.pop_front().ok_or("unexpected receive".into())
            }

            fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
                self.output.push(bytes.to_vec());
                Ok(())
            }

            fn close(&mut self) -> Result<(), String> {
                Ok(())
            }

            fn startup_authentication_binding(&self) -> Option<[u8; 32]> {
                self.authenticated.then_some([1; 32])
            }
        }

        let advertisement = conduit_std_host::StdHost::new().advertisement().clone();
        let expected = StartupOfferCommitment::observe(&advertisement).unwrap();
        let secret = [37; 32];
        for (compact, authenticated) in [(true, true), (true, false), (false, false)] {
            let mut hello = json!({"kind":"hello","protocol":1,"session_secret":secret});
            if compact {
                hello["startup_offer_commitment"] = true.into();
            }
            let mut line = Line {
                input: VecDeque::from([
                    serde_json::to_vec(&hello).unwrap(),
                    br#"{"kind":"close","protocol":1}"#.to_vec(),
                ]),
                output: Vec::new(),
                authenticated,
            };
            let error = run_session_with_join(
                &mut line,
                Path::new("unused-test-host"),
                &secret,
                "conduit-line/authenticated-tls-stream@1",
                DurableHostTruth {
                    target_id: "test-host".into(),
                    image_content_digest: "test-image".into(),
                    advertisement: advertisement.clone(),
                },
                |_, _, _| panic!("startup hello does not authorize invitations"),
            )
            .unwrap_err();
            if compact && !authenticated {
                assert!(line.output.is_empty());
                assert!(error.contains("authenticated TLS carrier"));
            } else {
                let [frame] = line.output.as_slice() else {
                    panic!("expected one initial reply");
                };
                let reply: serde_json::Value = serde_json::from_slice(frame).unwrap();
                if compact {
                    assert!(frame.len() < 1024);
                    assert_eq!(reply["kind"], "startup-host-offer");
                    let actual = serde_json::from_value::<StartupOfferCommitment>(
                        reply["commitment"].clone(),
                    )
                    .unwrap();
                    assert_eq!(actual, expected);
                    assert!(error.contains("requires joined-member control"));
                } else {
                    assert_eq!(reply["kind"], "host");
                    assert_eq!(reply["advertisement"], json!(advertisement));
                    assert!(error.contains("expected one body invitation"));
                }
            }
        }
    }
}
