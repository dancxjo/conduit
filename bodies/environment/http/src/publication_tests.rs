use crate::{
    show_mailbox::*,
    tests::{allocation_probe, basis},
    *,
};
use conduit_core::*;
fn observation() -> alloc::vec::Vec<u8> {
    let quantity = StructuredInfoType::leaf(kind_id(QUANTITY_INFO_ID)).unwrap();
    let ty = StructuredInfoType::record(
        kind_id("fixture/observation"),
        alloc::vec![
            StructuredFieldType::new("temperature", quantity.clone()).unwrap(),
            StructuredFieldType::new("humidity", quantity.clone()).unwrap(),
        ],
    )
    .unwrap();
    let record = StructuredInfoValue::record(
        ty.clone(),
        alloc::vec![
            StructuredFieldValue::new(
                "temperature",
                StructuredInfoValue::leaf(
                    quantity.clone(),
                    Quantity::parse_plot_literal("19°C")
                        .unwrap()
                        .encode()
                        .to_vec()
                )
                .unwrap()
            )
            .unwrap(),
            StructuredFieldValue::new(
                "humidity",
                StructuredInfoValue::leaf(
                    quantity,
                    Quantity::parse_plot_literal("55%")
                        .unwrap()
                        .encode()
                        .to_vec()
                )
                .unwrap()
            )
            .unwrap(),
        ],
    )
    .unwrap();
    let ty = StructuredInfoType::variant(
        kind_id("fixture/result"),
        alloc::vec![StructuredVariantCase::new("observation", ty).unwrap(),],
    )
    .unwrap();
    StructuredInfoValue::variant(ty, "observation", record)
        .unwrap()
        .canonical_bytes()
        .unwrap()
}
fn json(response: &str) -> serde_json::Value {
    serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap()
}
#[test]
fn actual_publisher_freezes_warming_reading_and_stale_revisions_without_recurring_allocations() {
    let mailbox = HttpShowMailbox::new();
    let (mut owner, _) = HttpPublication::prepare(basis(), 2, 30, 200, &mailbox, 0).unwrap();
    let warming = json(&mailbox.response(true, 0, true).unwrap().unwrap());
    assert_eq!(warming["status"], "warming");
    let bytes = observation();
    // Includes actual result decoding, semantic Face sealing, PreparedHttpShow
    // projection, shared publication and ordinary HTTP rendering.
    let ((current, stale), memory) = allocation_probe::observe(|| {
        owner.publish(0, &bytes, 10).unwrap();
        assert_eq!(owner.next_wake_ms(), Some(41));
        let current = mailbox.response(true, 10, true).unwrap().unwrap();
        owner.advance(40).unwrap();
        assert!(mailbox.response(true, 41, true).unwrap().is_none());
        owner.advance(41).unwrap();
        assert_eq!(owner.next_wake_ms(), Some(200));
        let stale = mailbox.response(true, 41, true).unwrap().unwrap();
        owner.advance(100).unwrap();
        assert!(mailbox.response(true, 199, true).unwrap().is_some());
        assert!(mailbox.response(true, 200, true).unwrap().is_none());
        (current, stale)
    });
    assert_eq!(
        (
            memory.allocation_attempts,
            memory.allocations,
            memory.reallocations
        ),
        (0, 0, 0)
    );
    let current = json(&current);
    let stale = json(&stale);
    assert_eq!(current["temperature_f"], 66.2);
    assert_eq!(current["relative_humidity_percent"], 55);
    assert_eq!(current["fresh"], true);
    assert_eq!(stale["fresh"], false);
    assert_ne!(current["face_identity"], stale["face_identity"]);
    assert_ne!(current["face_revision"], stale["face_revision"]);
    for key in [
        "sequence",
        "temperature_f",
        "relative_humidity_percent",
        "sampled_at_boot_ms",
        "observed_at_boot_ms",
        "age_basis",
    ] {
        assert_eq!(current[key], stale[key], "{key}");
    }
    assert!(owner.advance(200).is_err());
}
#[test]
fn kernel_drop_and_independent_service_withdrawal_fence_late_publication() {
    for service_failure in [false, true] {
        let mailbox = HttpShowMailbox::new();
        let (mut owner, control) =
            HttpPublication::prepare(basis(), 2, 30, 200, &mailbox, 0).unwrap();
        owner.publish(1, &[], 1).unwrap();
        if service_failure {
            control.withdraw();
            assert_eq!(
                owner.publish(2, &[], 2),
                Err(HttpPublicationRefusal::Show(HttpShowRefusal::Withdrawn))
            );
        }
        drop(owner);
        assert!(mailbox.response(true, 2, true).unwrap().is_none());
        assert!(matches!(
            mailbox.claim(1, 1),
            Err(HttpShowRefusal::AlreadyClaimed)
        ));
    }
}
#[test]
fn finite_sample_budget_and_clock_refusals_retire_old_show() {
    let mailbox = HttpShowMailbox::new();
    assert!(matches!(
        HttpPublication::prepare(basis(), u32::MAX, 30, 100, &mailbox, 0),
        Err(HttpPublicationRefusal::Budget)
    ));
    assert!(matches!(
        HttpPublication::prepare(basis(), 1, 30, 100, &mailbox, u64::MAX),
        Err(HttpPublicationRefusal::ClockExtent)
    ));
    let (mut owner, _) = HttpPublication::prepare(basis(), 1, 30, 100, &mailbox, 0).unwrap();
    owner.publish(1, &[], 10).unwrap();
    owner.advance(41).unwrap();
    owner.advance(42).unwrap(); // No duplicate revision or publication charge.
    assert_eq!(
        owner.publish(1, &[], 43),
        Err(HttpPublicationRefusal::Face(
            conduit_environment_face::PublicationRefusal::Exhausted
        ))
    );
    assert!(mailbox.response(true, 43, true).unwrap().is_none());
    let mailbox = HttpShowMailbox::new();
    let (mut owner, _) = HttpPublication::prepare(basis(), 1, 30, 100, &mailbox, 0).unwrap();
    owner.publish(1, &[], 10).unwrap();
    assert_eq!(
        owner.advance(9),
        Err(HttpPublicationRefusal::Face(
            conduit_environment_face::PublicationRefusal::ClockReversed
        ))
    );
    assert!(mailbox.response(true, 10, true).unwrap().is_none());
}
