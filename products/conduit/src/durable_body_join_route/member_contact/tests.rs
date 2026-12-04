//! Resolver metadata never substitutes for the existing member authentication.
use super::*;
use conduit_body::FederationPeer;
use conduit_core::OfferGeneration;
use std::collections::VecDeque;

fn id<T: serde::de::DeserializeOwned>(value: &str) -> T {
    serde_json::from_value(serde_json::Value::String(value.into())).unwrap()
}
fn fixture() -> (MemberContact, MembershipCredential) {
    let credential = MembershipCredential {
        credential_id: id("fixture/member-credential"),
        body_id: id("fixture/member-body"),
        part_id: id("fixture/member-part"),
        host_id: "host/member-contact".into(),
        boot_id: "boot/member-contact".into(),
        issued_at_millis: 1,
    };
    let contact = MemberContact {
        schema: "conduit.body/member-contact@1".into(),
        body_id: credential.body_id.clone(),
        part_id: credential.part_id.clone(),
        host_id: credential.host_id.clone(),
        owner: FederationPeer {
            host_id: "host/contact-owner".into(),
            boot_id: "boot/contact-owner".into(),
            offer_generation: OfferGeneration(1),
            verifying_key: [3; 32],
        },
        reachability: "wss://192.0.2.3:443".into(),
        authentication: RendezvousAuthentication {
            server_identity: "192.0.2.3".into(),
            transport_binding_sha256: [9; 32],
        },
        reconnect_after_millis: 1_000,
        attempt_timeout_millis: 3_000,
        maximum_attempts: 2,
    };
    (contact, credential)
}
fn request(credential: &MembershipCredential) -> MemberReturnFrame {
    MemberReturnFrame::ResolveContact {
        schema: MEMBER_CONTACT_RESOLUTION_SCHEMA.into(),
        body_id: credential.body_id.clone(),
        part_id: credential.part_id.clone(),
        host_id: credential.host_id.clone(),
    }
}
fn resume(credential: &MembershipCredential) -> MemberReturnFrame {
    MemberReturnFrame::Resume {
        schema: "conduit.body/member-carrier@1".into(),
        credential: credential.clone(),
        advertisement: Box::new(conduit_core::HostAdvertisement {
            declared_name: None,
            protocol_version: conduit_core::PROTOCOL_VERSION,
            host_id: credential.host_id.clone(),
            boot_id: credential.boot_id.clone(),
            offer_generation: OfferGeneration(1),
            profile: "fixture/contact".into(),
            bases: vec![],
            resources: vec![],
            capabilities: vec![],
            planner_capabilities: vec![],
        }),
    }
}
#[derive(Default)]
struct Line {
    input: VecDeque<Vec<u8>>,
    output: Vec<Vec<u8>>,
}
impl Line {
    fn frames(frames: &[MemberReturnFrame]) -> Self {
        Self {
            input: frames
                .iter()
                .map(|f| serde_json::to_vec(f).unwrap())
                .collect(),
            output: vec![],
        }
    }
}
impl BinaryRoute for Line {
    fn send_binary(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.output.push(bytes.to_vec());
        Ok(())
    }
    fn receive_binary(&mut self, output: &mut [u8]) -> Result<usize, String> {
        let bytes = self.input.pop_front().ok_or("fixture disconnected")?;
        let target = output.get_mut(..bytes.len()).ok_or("fixture frame bound")?;
        target.copy_from_slice(&bytes);
        Ok(bytes.len())
    }
}
#[test]
fn resolution_and_resume_use_one_exact_fresh_encounter_on_the_same_line() {
    let (contact, credential) = fixture();
    let mut line = Line::frames(&[request(&credential), resume(&credential)]);
    let mut cutoff = 0;
    let (encounter, frame) = resolve_on_line(
        &contact,
        &credential,
        30,
        || Ok(1_000),
        &mut line,
        |_, encounter| {
            cutoff = encounter.candidate.expires_at_millis;
            Ok(())
        },
    )
    .unwrap();
    assert!(matches!(frame, MemberReturnFrame::Resume { .. }));
    assert_eq!(cutoff, 31_000);
    assert_eq!(encounter.candidate.expires_at_millis, cutoff);
    assert_eq!(encounter.body_id, credential.body_id);
    assert_eq!(
        encounter.candidate.authentication.transport_binding_sha256,
        [9; 32]
    );
    assert_eq!(encounter.candidate.reachability, contact.reachability);
    assert_eq!(line.output.len(), 1);
    let value: serde_json::Value = serde_json::from_slice(&line.output[0]).unwrap();
    assert_eq!(value["kind"], "ContactResolved");
    assert_eq!(value["encounter"]["candidate"]["expires_at_millis"], cutoff);
    assert!(value.get("credential").is_none());
    assert!(value.get("grant").is_none());
    assert!(line.input.is_empty());
}
#[test]
fn wrong_selected_scope_or_schema_does_not_publish_metadata() {
    let (contact, credential) = fixture();
    for field in ["schema", "body_id", "part_id", "host_id"] {
        let mut value = serde_json::to_value(request(&credential)).unwrap();
        value[field] = "foreign/scope".into();
        let mut line = Line {
            input: [serde_json::to_vec(&value).unwrap()].into(),
            output: vec![],
        };
        assert!(resolve_on_line(
            &contact,
            &credential,
            30,
            || Ok(1),
            &mut line,
            |_, _| Ok(())
        )
        .is_err());
        assert!(line.output.is_empty());
    }
}
#[test]
fn resolution_alone_does_not_admit_or_create_a_reusable_session() {
    let (contact, credential) = fixture();
    let mut line = Line::frames(&[request(&credential)]);
    assert!(resolve_on_line(
        &contact,
        &credential,
        30,
        || Ok(1),
        &mut line,
        |_, _| Ok(())
    )
    .is_err());
    assert_eq!(
        line.output.len(),
        1,
        "only public encounter metadata was emitted"
    );
    let mut another = Line::frames(&[resume(&credential)]);
    assert!(resolve_on_line(
        &contact,
        &credential,
        30,
        || Ok(2),
        &mut another,
        |_, _| Ok(())
    )
    .is_err());
    assert!(
        another.output.is_empty(),
        "a fresh connection must resolve independently"
    );
}
#[test]
fn bounds_and_retained_transport_pin_are_not_relaxed_by_resolution() {
    let (contact, credential) = fixture();
    for ttl in [0, 601] {
        assert!(resolve(&contact, &credential, ttl, 1, request(&credential)).is_err());
    }
    assert!(resolve(&contact, &credential, 1, u64::MAX, request(&credential)).is_err());
    for change in 0..5 {
        let mut changed = contact.clone();
        match change {
            0 => changed.maximum_attempts = 3,
            1 => changed.attempt_timeout_millis = 3_001,
            2 => changed.authentication.transport_binding_sha256 = [0; 32],
            3 => changed.authentication.server_identity = "foreign.example".into(),
            _ => changed.reachability = "wss://127.0.0.1:443".into(),
        }
        assert!(resolve(&changed, &credential, 30, 1, request(&credential)).is_err());
    }
}
