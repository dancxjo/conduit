use conduit_face::{
    FaceInteraction, FaceInteractionDisposition, FaceInteractionLedger, FaceInteractionRefusal,
};

fn interaction(sequence: u64) -> FaceInteraction {
    serde_json::from_value(serde_json::json!({
        "identity": format!("fixture/interaction/{sequence}"),
        "face_id": "fixture/face", "face_revision": 1,
        "show_id": "fixture/show", "action_id": "chat/send", "target": "chat/message",
        "arguments": [{"name": "message", "value_kind": "value/text", "value": [97]}],
        "sequence": sequence,
    }))
    .unwrap()
}

#[test]
fn prepared_ledger_reserves_receipts_and_reuses_their_argument_slots() {
    let mut ledger = FaceInteractionLedger::new_with_prepared_evidence(2, 1, 1).unwrap();
    let first = interaction(1);
    let second = interaction(2);
    let mut excessive = interaction(3);
    excessive.arguments.push(excessive.arguments[0].clone());
    assert_eq!(
        ledger.admit(excessive),
        Err(FaceInteractionRefusal::UnknownArgument)
    );
    ledger.admit(first.clone()).unwrap();
    assert_eq!(
        ledger.check_admit(&second),
        Err(FaceInteractionRefusal::EvidenceExhausted)
    );
    let first_evidence = ledger
        .finish_front(FaceInteractionDisposition::Accepted {
            operation_request_id: "fixture/request/1".into(),
        })
        .unwrap();
    let slot = first_evidence.arguments.as_ptr();
    let first_identity = first_evidence.interaction_id.clone();
    assert_eq!(first_evidence.arguments[0].value_bytes, 1);
    ledger
        .acknowledge_persisted_evidence_prefix(&[first_identity])
        .unwrap();
    assert_eq!(
        ledger.admit(first),
        Err(FaceInteractionRefusal::DuplicateDelivery)
    );
    ledger.admit(second).unwrap();
    let second_evidence = ledger
        .finish_front(FaceInteractionDisposition::Accepted {
            operation_request_id: "fixture/request/2".into(),
        })
        .unwrap();
    assert_eq!(second_evidence.arguments.as_ptr(), slot);
    assert_eq!(second_evidence.arguments[0].value_bytes, 1);
}
