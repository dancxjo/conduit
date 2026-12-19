use super::ReadingEndpoint;
use conduit_body::BodyPlayIdentity;
use conduit_core::{OfferGeneration, bind_active_play};
use conduit_std_host::{FragmentPreparationReceipt, MemberFragmentPreparationReceipt};

#[test]
fn speaker_endpoint_requires_the_exact_prepared_fragment() {
    let endpoint = ReadingEndpoint {
        fragment: "fragment/speaker".into(),
        plan: "plan/reading".into(),
        host: "host/speaker".into(),
        boot: "boot/speaker".into(),
        generation: OfferGeneration(2),
    };
    let play = bind_active_play(&endpoint.plan, &endpoint.host, &endpoint.boot, 1);
    let body = conduit_body::Body::born(
        "source/reading-speaker".into(),
        "checked/reading-speaker".into(),
        1,
        "sign/reading-speaker-born".into(),
    )
    .unwrap();
    let (_, wake) = body.wake(1, "sign/reading-speaker-wake".into()).unwrap();
    let mut receipt = MemberFragmentPreparationReceipt {
        global_play: BodyPlayIdentity {
            active_play_id: "play/whole-body".into(),
            body_id: body.body_id,
            wake_id: wake.wake_id,
            plan_id: "plan/whole-body".into(),
            play_sequence: 1,
        },
        host_id: endpoint.host.clone(),
        boot_id: endpoint.boot.clone(),
        offer_generation: endpoint.generation,
        fragments: vec![FragmentPreparationReceipt {
            fragment_id: endpoint.fragment.clone(),
            play: play.clone(),
        }],
    };
    assert_eq!(endpoint.prepared(&receipt).unwrap(), (0, &play));

    receipt.offer_generation = OfferGeneration(1);
    assert!(endpoint.prepared(&receipt).is_err());
    receipt.offer_generation = endpoint.generation;
    receipt.fragments[0].play.active_play_id = "foreign-play".into();
    assert!(endpoint.prepared(&receipt).is_err());
    receipt.fragments[0].play = play;
    receipt.fragments.push(receipt.fragments[0].clone());
    assert!(endpoint.prepared(&receipt).is_err());
}
