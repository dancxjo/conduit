//! Real admission custody with bounded payload attribution; no transport/effect proof.
use super::*;
use crate::{current_member_payload_transcript, IssuedCurrentMemberPayload};

fn issue(f: &Admitted, receiver: &FederationPeer) -> IssuedCurrentMemberPayload {
    IssuedCurrentMemberPayload::issue(
        &witness(f),
        receiver,
        "environment/recording-chunk@1",
        4096,
        [8; 32],
        [9; 32],
        [12; 32],
        10,
        100,
    )
    .unwrap()
}
fn sign(slot: &IssuedCurrentMemberPayload, bytes: &[u8]) -> [u8; 64] {
    SigningKey::from_bytes(&[1; 32])
        .sign(&current_member_payload_transcript(slot.challenge(), bytes).unwrap())
        .to_bytes()
}
#[test]
fn exact_member_and_payload_are_attributed_without_effect_authority() {
    let f = admitted();
    let receiver = peer("b", &SigningKey::from_bytes(&[2; 32]), 1);
    let slot = issue(&f, &receiver);
    let signature = sign(&slot, b"one recording");
    let attributed = slot
        .authenticate(
            &witness(&f),
            &receiver,
            &[8; 32],
            b"one recording",
            &signature,
            20,
        )
        .unwrap();
    assert_eq!(attributed.payload(), b"one recording");
    assert_eq!(attributed.challenge().body_id, f.membership.body_id);
    assert_eq!(attributed.challenge().part_id, f.part);
}
#[test]
fn changed_bytes_key_recipient_or_time_refuse() {
    let f = admitted();
    let receiver = peer("b", &SigningKey::from_bytes(&[2; 32]), 1);
    let slot = issue(&f, &receiver);
    let sig = sign(&slot, b"one recording");
    assert!(slot
        .authenticate(
            &witness(&f),
            &receiver,
            &[8; 32],
            b"two recording",
            &sig,
            20
        )
        .is_err());
    let slot = issue(&f, &receiver);
    let sig = SigningKey::from_bytes(&[3; 32])
        .sign(&current_member_payload_transcript(slot.challenge(), b"one recording").unwrap())
        .to_bytes();
    assert!(slot
        .authenticate(
            &witness(&f),
            &receiver,
            &[8; 32],
            b"one recording",
            &sig,
            20
        )
        .is_err());
    let slot = issue(&f, &receiver);
    let sig = sign(&slot, b"one recording");
    let other = peer("b", &SigningKey::from_bytes(&[2; 32]), 2);
    assert!(slot
        .authenticate(&witness(&f), &other, &[8; 32], b"one recording", &sig, 20)
        .is_err());
    let slot = issue(&f, &receiver);
    let sig = sign(&slot, b"one recording");
    assert!(slot
        .authenticate(
            &witness(&f),
            &receiver,
            &[7; 32],
            b"one recording",
            &sig,
            20
        )
        .is_err());
    for now in [9, 110] {
        let slot = issue(&f, &receiver);
        let sig = sign(&slot, b"one recording");
        assert!(slot
            .authenticate(
                &witness(&f),
                &receiver,
                &[8; 32],
                b"one recording",
                &sig,
                now
            )
            .is_err());
    }
}
#[test]
fn transcript_binds_scope_and_refuses_empty_or_oversized_payload() {
    let f = admitted();
    let receiver = peer("b", &SigningKey::from_bytes(&[2; 32]), 1);
    let slot = issue(&f, &receiver);
    let c = slot.challenge();
    let expected = current_member_payload_transcript(c, b"chunk").unwrap();
    assert!(current_member_payload_transcript(c, b"").is_err());
    assert!(current_member_payload_transcript(c, &[0; 4097]).is_err());
    let mut changed = c.clone();
    changed.body_id = crate::BodyId::bound("other/body".into());
    assert_ne!(
        expected,
        current_member_payload_transcript(&changed, b"chunk").unwrap()
    );
    changed = c.clone();
    changed.part_id = PartId::bound("other/part".into());
    assert_ne!(
        expected,
        current_member_payload_transcript(&changed, b"chunk").unwrap()
    );
    changed = c.clone();
    changed.payload_contract = "other/contract@1".into();
    assert_ne!(
        expected,
        current_member_payload_transcript(&changed, b"chunk").unwrap()
    );
    changed = c.clone();
    changed.member.offer_generation.0 += 1;
    assert_ne!(
        expected,
        current_member_payload_transcript(&changed, b"chunk").unwrap()
    );
    changed = c.clone();
    changed.receiver.verifying_key = [4; 32];
    assert_ne!(
        expected,
        current_member_payload_transcript(&changed, b"chunk").unwrap()
    );
}
#[test]
fn invalid_issuance_has_no_slot() {
    let f = admitted();
    let receiver = peer("b", &SigningKey::from_bytes(&[2; 32]), 1);
    assert!(IssuedCurrentMemberPayload::issue(
        &witness(&f),
        &receiver,
        "chunk",
        0,
        [8; 32],
        [9; 32],
        [12; 32],
        10,
        1
    )
    .is_err());
    assert!(IssuedCurrentMemberPayload::issue(
        &witness(&f),
        &receiver,
        "chunk",
        1,
        [8; 32],
        [0; 32],
        [12; 32],
        10,
        1
    )
    .is_err());
    assert!(IssuedCurrentMemberPayload::issue(
        &witness(&f),
        &receiver,
        "chunk",
        1,
        [0; 32],
        [9; 32],
        [12; 32],
        10,
        1
    )
    .is_err());
    assert!(IssuedCurrentMemberPayload::issue(
        &witness(&f),
        &receiver,
        "chunk",
        1,
        [8; 32],
        [9; 32],
        [0; 32],
        10,
        1
    )
    .is_err());
    assert!(IssuedCurrentMemberPayload::issue(
        &witness(&f),
        &receiver,
        "chunk",
        1,
        [8; 32],
        [9; 32],
        [12; 32],
        u64::MAX,
        1
    )
    .is_err());
}

#[test]
fn current_witness_rejects_prior_member_boot_and_generation() {
    for change_boot in [true, false] {
        let mut f = admitted();
        let receiver = peer("b", &SigningKey::from_bytes(&[2; 32]), 1);
        let slot = issue(&f, &receiver);
        let sig = sign(&slot, b"chunk");
        let current = f.membership.parts[0].current.as_mut().unwrap();
        if change_boot {
            f.advertisement.boot_id = "boot/new".into();
            current.boot_id = f.advertisement.boot_id.clone();
        } else {
            f.advertisement.offer_generation = OfferGeneration(2);
            current.offer_generation = f.advertisement.offer_generation;
        }
        assert!(slot
            .authenticate(&witness(&f), &receiver, &[8; 32], b"chunk", &sig, 20)
            .is_err());
    }
}

#[test]
fn signature_from_altered_context_cannot_authenticate_original_issuance() {
    let f = admitted();
    let receiver = peer("b", &SigningKey::from_bytes(&[2; 32]), 1);
    for change in 0..16 {
        let slot = issue(&f, &receiver);
        let mut challenge = slot.challenge().clone();
        match change {
            0 => challenge.body_id = crate::BodyId::bound("other/body".into()),
            1 => challenge.part_id = PartId::bound("other/part".into()),
            2 => challenge.member.host_id = "host/other".into(),
            3 => challenge.member.boot_id = "boot/other".into(),
            4 => challenge.member.offer_generation.0 += 1,
            5 => challenge.member.verifying_key = [4; 32],
            6 => challenge.receiver.host_id = "host/other".into(),
            7 => challenge.receiver.boot_id = "boot/other".into(),
            8 => challenge.receiver.offer_generation.0 += 1,
            9 => challenge.receiver.verifying_key = [5; 32],
            10 => challenge.payload_contract = "other/contract@1".into(),
            11 => challenge.maximum_payload_bytes -= 1,
            12 => challenge.selected_scope = [7; 32],
            13 => challenge.nonce = [10; 32],
            14 => challenge.producer_nonce = [13; 32],
            _ => challenge.expires_at_millis -= 1,
        }
        let altered = current_member_payload_transcript(&challenge, b"chunk").unwrap();
        let sig = SigningKey::from_bytes(&[1; 32]).sign(&altered).to_bytes();
        assert!(
            slot.authenticate(&witness(&f), &receiver, &[8; 32], b"chunk", &sig, 20)
                .is_err(),
            "change {change}"
        );
    }
}

#[test]
fn owner_challenge_requires_the_independent_key_and_exact_issued_scope() {
    let f = admitted();
    let owner_key = SigningKey::from_bytes(&[2; 32]);
    let receiver = peer("b", &owner_key, 1);
    let slot = issue(&f, &receiver);
    let signature = owner_key
        .sign(&crate::current_member_payload_challenge_transcript(
            slot.challenge(),
        ))
        .to_bytes();
    assert!(crate::verify_current_member_payload_challenge(
        slot.challenge(),
        &receiver,
        &signature
    )
    .is_ok());
    let mut changed = slot.challenge().clone();
    changed.nonce = [10; 32];
    assert!(
        crate::verify_current_member_payload_challenge(&changed, &receiver, &signature).is_err()
    );
    assert!(
        crate::verify_current_member_payload_challenge(slot.challenge(), &receiver, &[0; 64])
            .is_err()
    );
    let foreign = peer("b", &SigningKey::from_bytes(&[3; 32]), 1);
    assert!(
        crate::verify_current_member_payload_challenge(slot.challenge(), &foreign, &signature)
            .is_err()
    );
}

#[test]
fn acceptance_requires_receiver_signature_for_the_exact_payload_attempt_and_play() {
    use crate::{
        current_member_payload_acceptance_transcript, verify_current_member_payload_acceptance,
    };
    let f = admitted();
    let key = SigningKey::from_bytes(&[2; 32]);
    let receiver = peer("b", &key, 1);
    let slot = issue(&f, &receiver);
    let challenge = slot.challenge();
    let play = conduit_core::ActivePlayId::from("play/recorder");
    let payload = b"one recording";
    let transcript =
        current_member_payload_acceptance_transcript(challenge, payload, &play).unwrap();
    let accepted = key.sign(&transcript).to_bytes();
    let verify = |challenge, payload, play, signature: &[u8]| {
        verify_current_member_payload_acceptance(challenge, &receiver, payload, play, signature)
    };
    assert!(verify(challenge, payload, &play, &accepted).is_ok());
    assert!(verify(challenge, b"two recording", &play, &accepted).is_err());
    let other_play = "play/other".into();
    assert!(verify(challenge, payload, &other_play, &accepted).is_err());
    let mut other_attempt = challenge.clone();
    other_attempt.producer_nonce = [13; 32];
    assert!(verify(&other_attempt, payload, &play, &accepted).is_err());
    assert!(verify(challenge, payload, &play, &sign(&slot, payload)).is_err());
}
