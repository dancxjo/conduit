//! Real owner admission and complete-workset planning, without opening a carrier.
use super::*;
use conduit_body::{
    MembershipCredential, PortableSpawnAdmissionRequest, RendezvousAuthentication,
    RendezvousCandidate, RendezvousLineFamily, SpawnInvitationSecret,
    SPAWN_ADMISSION_REQUEST_SCHEMA,
};
use conduit_core::OfferGeneration;
use conduit_std_host::{StdHost, StdHostConfig};

fn selected(owner: &mut Owner, root: &Path) -> StartupMemberSelection {
    selected_named(owner, root, "startup-member")
}

fn selected_named(owner: &mut Owner, root: &Path, name: &str) -> StartupMemberSelection {
    let invitation = owner.issue_invitation(root, 60, None).unwrap();
    let host = StdHost::new_with_config(StdHostConfig {
        host_id: format!("host/{name}").into(),
        boot_id: format!("boot/{name}").into(),
        offer_generation: OfferGeneration(1),
    });
    let advertisement = host.advertisement().clone();
    let key = SpawnInvitationSecret::from_csprng_bytes(invitation.secret).unwrap();
    let request = PortableSpawnAdmissionRequest {
        schema: SPAWN_ADMISSION_REQUEST_SCHEMA.into(),
        invitation_id: invitation.claim.invitation_id.clone(),
        body_id: invitation.claim.body_id.clone(),
        host_advertisement: advertisement.clone(),
        nonce: invitation.claim.nonce,
        signature: key
            .sign(&invitation.claim.signing_transcript(
                &advertisement.host_id,
                &advertisement.boot_id,
                advertisement.offer_generation,
            ))
            .to_vec(),
        membership_admitted: false,
        plan_created: false,
        play_created: false,
    };
    let credential: MembershipCredential = owner
        .admit_invited(root, request, advertisement.host_id.as_str())
        .unwrap()
        .credential;
    StartupMemberSelection {
        speaker: None,
        member: MemberPresentationBasis::new(credential, advertisement).unwrap(),
        rendezvous: RunningHostRendezvousDescriptor::new(
            vec![RendezvousCandidate {
                candidate_id: "candidate/startup-test".into(),
                line_family: RendezvousLineFamily::AuthenticatedTlsStream,
                reachability: "wss://member.example:443/startup".into(),
                authentication: RendezvousAuthentication {
                    server_identity: "member.example".into(),
                    transport_binding_sha256: [17; 32],
                },
                expires_at_millis: 10_000,
                maximum_attempts: 1,
                attempt_timeout_millis: 1000,
            }],
            [19; 32],
            1000,
        )
        .unwrap(),
        candidate_id: "candidate/startup-test".into(),
        authority_grants: vec![],
        protected_resource_grants: vec![],
    }
}

#[test]
fn member_planning_covers_both_retained_plots_and_keeps_the_original_body() {
    let (root, mut owner) = super::super::service_workset_tests::fixture();
    let selection = selected(&mut owner, &root);
    let body = owner.session.evidence().body_id.clone();
    let workset = owner.session.evidence().body.workset.clone();
    let sources = super::super::super::retained_source::workset(&root)
        .unwrap()
        .unwrap();
    let borrowed: Vec<_> = sources.iter().map(|s| (&s.source, &s.plot)).collect();
    owner
        .plan_startup_member_workset(
            &borrowed,
            &selection,
            &selection.member.host_advertisement,
            1000,
        )
        .unwrap();
    let proposed = owner.session.realization().unwrap();
    assert_eq!(proposed.plan.body_id, body);
    assert_eq!(proposed.plan.workset, workset);
    assert_eq!(proposed.plan.plots.len(), 2);
    assert!(proposed.play.is_none());
    assert!(proposed.plan.plots.iter().all(|plot| {
        plot.plan.fragments.len() == 1
            && plot.plan.fragments[0].host_id == selection.member.host_advertisement.host_id
    }));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn missing_retained_plot_or_changed_member_truth_cannot_publish_a_proposal() {
    let (root, mut owner) = super::super::service_workset_tests::fixture();
    let selection = selected(&mut owner, &root);
    let before = owner.session.evidence().clone();
    let sources = super::super::super::retained_source::workset(&root)
        .unwrap()
        .unwrap();
    let borrowed: Vec<_> = sources.iter().map(|s| (&s.source, &s.plot)).collect();
    assert!(owner
        .plan_startup_member_workset(
            &borrowed[..1],
            &selection,
            &selection.member.host_advertisement,
            1000,
        )
        .is_err());
    let mut changed = selection.member.host_advertisement.clone();
    changed.offer_generation = OfferGeneration(2);
    assert!(owner
        .plan_startup_member_workset(&borrowed, &selection, &changed, 1000)
        .is_err());
    assert!(owner.session.realization().is_none());
    assert_eq!(owner.session.evidence(), &before);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn expired_candidate_and_foreign_authority_refuse_before_planning() {
    let (root, mut owner) = super::super::service_workset_tests::fixture();
    let mut selection = selected(&mut owner, &root);
    let actual = selection.member.host_advertisement.clone();
    assert!(selection.validate(&actual, 10_001).is_err());
    selection.authority_grants.push(AuthorityGrant {
        grant_id: "grant/foreign".into(),
        contract_id: "authority/audio".into(),
        host_call_contract_id: "audio/output".into(),
        subject_kind: "sound".into(),
        host_id: "host/foreign".into(),
        boot_id: actual.boot_id.clone(),
        capability_id: "startup-chime".into(),
    });
    assert!(selection.validate(&actual, 1000).is_err());
    assert!(owner.session.realization().is_none());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn fragment_member_planning_preserves_the_retained_workset_across_two_current_hosts() {
    check_fragment_member_plan(false);
}

#[test]
fn shared_workset_preflight_binds_the_exact_coordinating_host() {
    check_fragment_member_plan(true);
}

fn check_fragment_member_plan(include_owner: bool) {
    use super::fragment_planning::{propose_cohort_plan, FragmentPlotSelection};
    let (root, mut owner) = super::super::service_workset_tests::fixture();
    let first = selected(&mut owner, &root);
    let second = selected_named(&mut owner, &root, "second-startup-member");
    let remotes = [&first, &second];
    let members = if include_owner {
        &remotes[..1]
    } else {
        &remotes[..]
    };
    let destinations = [
        &first.member.host_advertisement,
        if include_owner {
            owner.host.advertisement()
        } else {
            &second.member.host_advertisement
        },
    ];
    let expected = owner.session.evidence().body.workset.clone();
    let sources = super::super::super::retained_source::workset(&root)
        .unwrap()
        .unwrap();
    let choices: Vec<_> = sources
        .iter()
        .zip(destinations)
        .map(|(source, advertisement)| {
            conduit_planner::default_expanded_placements(
                &source.plot.expanded,
                std::slice::from_ref(advertisement),
            )
            .unwrap()
        })
        .collect();
    let connection_bases = BTreeMap::new();
    let line_candidates = BTreeMap::new();
    let fore_limits = BTreeMap::new();
    let bases = ["conduit.base/local@1".into()];
    let cord_limits: Vec<_> = sources
        .iter()
        .map(|source| {
            let [cord] = source.plot.expanded.connections.as_slice() else {
                panic!("fixture must expose one exact Cord");
            };
            BTreeMap::from([(
                (
                    cord.source_gear_id.clone(),
                    cord.source_port_id.clone(),
                    cord.sink_gear_id.clone(),
                    cord.sink_port_id.clone(),
                ),
                conduit_planner::ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: conduit_text::MAX_TEXT_BYTES,
                },
            )])
        })
        .collect();
    let plots: Vec<_> = sources
        .iter()
        .zip(&choices)
        .zip(&cord_limits)
        .map(
            |((source, placements), cord_limits)| FragmentPlotSelection {
                mask: false,
                source: &source.source,
                checked: &source.plot,
                placements,
                bases: &bases,
                options: conduit_planner::PlanningOptions {
                    connection_bases: &connection_bases,
                    line_candidates: &line_candidates,
                    connection_item_capacity: conduit_core::DEFAULT_CONNECTION_ITEM_CAPACITY,
                    connection_byte_capacity: conduit_core::DEFAULT_CONNECTION_BYTE_CAPACITY,
                    authority_grants: &[],
                    protected_resource_grants: &[],
                    line_offers: &[],
                },
                fore_limits: &fore_limits,
                cord_limits,
            },
        )
        .collect();
    assert!(owner
        .plan_fragment_member_workset(members, &plots[..1], None, 1000)
        .is_err());
    assert!(owner
        .plan_fragment_member_workset(&[&first, &first], &plots, None, 1000)
        .is_err());
    assert!(owner.session.realization().is_none());
    let requirement = conduit_core::BodyTimeRequirement::new(
        owner.session.evidence().body.body_id.as_str().to_owned(),
        conduit_core::BodyTimeTolerance::new(10, conduit_core::TemporalScale::Milliseconds),
        conduit_core::MonotonicDuration::new(1, conduit_core::TemporalScale::Milliseconds),
    )
    .unwrap();
    let retained = owner.session.evidence().clone();
    let mut staged = owner.session.clone();
    let partitions = owner
        .prepare_fragment_member_workset(&expected, members, &plots, 1000)
        .unwrap();
    propose_cohort_plan(
        &mut staged,
        owner.host.advertisement(),
        partitions,
        (!include_owner).then_some(requirement.clone()),
    )
    .unwrap();
    assert!(owner.session.realization().is_none());
    assert_eq!(owner.session.evidence(), &retained);
    if include_owner {
        let coordinator = owner.host.advertisement();
        let selected: Vec<_> = staged
            .realization()
            .unwrap()
            .plan
            .plots
            .iter()
            .flat_map(|part| &part.plan.fragments)
            .filter(|fragment| fragment.host_id == coordinator.host_id)
            .collect();
        let [fragment] = selected.as_slice() else {
            panic!("preflight must include the one selected coordinator placement");
        };
        assert_eq!(fragment.boot_id, coordinator.boot_id);
        assert_eq!(fragment.offer_generation, coordinator.offer_generation);
        std::fs::remove_dir_all(root).unwrap();
        return;
    }

    owner
        .plan_fragment_member_workset(members, &plots, Some(requirement.clone()), 1000)
        .unwrap();
    let proposed = owner.session.realization().unwrap().clone();
    assert_eq!(proposed.plan, staged.realization().unwrap().plan);
    assert_eq!(proposed.plan.workset, expected);
    assert_eq!(proposed.plan.body_time_requirement, Some(requirement));
    assert!(proposed.play.is_none());
    for fragment in proposed
        .plan
        .plots
        .iter()
        .flat_map(|plot| &plot.plan.fragments)
    {
        let [cord] = fragment.connections.as_slice() else {
            panic!("fixture must retain one exact Cord");
        };
        assert_eq!(cord.item_capacity, 1);
        assert_eq!(cord.byte_capacity, conduit_text::MAX_TEXT_BYTES);
    }
    assert_eq!(
        owner
            .prepare_fragment_member_cohort(
                &[&first, &first],
                1000,
                &conduit_std_host::RunControl::default(),
                Vec::new(),
                &[],
            )
            .err()
            .as_deref(),
        Some("fragment cohort repeats a selected Host")
    );
    assert_eq!(
        owner
            .prepare_fragment_member_cohort(
                members,
                0,
                &conduit_std_host::RunControl::default(),
                Vec::new(),
                &[],
            )
            .err()
            .as_deref(),
        Some("fragment cohort requires a finite service deadline")
    );
    let assigned: std::collections::BTreeSet<_> = proposed
        .plan
        .plots
        .iter()
        .flat_map(|plot| &plot.plan.fragments)
        .map(|fragment| &fragment.host_id)
        .collect();
    assert_eq!(
        assigned,
        members
            .iter()
            .map(|member| &member.member.host_advertisement.host_id)
            .collect()
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn prepared_renewal_requires_distinct_routes_with_full_lease_coverage() {
    let (root, mut owner) = super::super::service_workset_tests::fixture();
    let now = crate::durable_host::current_time_millis().unwrap();
    let mut a = selected_named(&mut owner, &root, "renewal-a");
    let mut b = selected_named(&mut owner, &root, "renewal-b");
    let make_route = |member: &StartupMemberSelection, nonce, expires_at_millis| {
        let mut candidate = member.rendezvous.candidates[0].clone();
        candidate.expires_at_millis = expires_at_millis;
        RunningHostRendezvousDescriptor::new(vec![candidate], [nonce; 32], now).unwrap()
    };
    a.rendezvous = make_route(&a, 1, now + 60_000);
    b.rendezvous = make_route(&b, 2, now + 60_000);
    let next_a = make_route(&a, 3, now + 60_000);
    let next_b = make_route(&b, 4, now + 60_000);
    let expired_early = make_route(&b, 4, now + 11_000);
    let repeated_session = make_route(&b, 1, now + 61_000);
    let selection = |row: Vec<RunningHostRendezvousDescriptor>| {
        serde_json::from_value::<StartupSelection>(serde_json::json!({
            "schema": "conduit.body/startup-member-cohort@1",
            "members": [&a, &b],
            "plots": [{"checked_plot_id":"plot/checked","placements":[],"lines":[],
                "queue_items":1,"queue_bytes":8}],
            "renewal_rendezvous": [row],
        }))
        .unwrap()
    };
    let mut prepared = selection(vec![next_a.clone(), next_b]);
    prepared.validate_renewals(1, 10_000).unwrap();
    prepared.select_renewal_routes().unwrap();
    prepared.validate_renewals(0, 10_000).unwrap();
    assert!(prepared.select_renewal_routes().is_err());
    assert!(selection(vec![next_a.clone(), expired_early])
        .validate_renewals(1, 10_000)
        .is_err());
    assert!(selection(vec![next_a.clone(), repeated_session])
        .validate_renewals(1, 10_000)
        .is_err());
    assert!(selection(vec![next_a])
        .validate_renewals(1, 10_000)
        .is_err());
    std::fs::remove_dir_all(root).unwrap();
}
