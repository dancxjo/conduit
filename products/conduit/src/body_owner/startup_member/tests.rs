//! Real owner admission and complete-workset planning, without opening a carrier.
use super::*;
use conduit_body::{
    MembershipCredential, PortableSpawnAdmissionRequest, RendezvousAuthentication,
    RendezvousCandidate, RendezvousLineFamily, SpawnInvitationSecret,
    SPAWN_ADMISSION_REQUEST_SCHEMA,
};
use conduit_core::OfferGeneration;
use conduit_std_host::{StdHost, StdHostConfig};

pub(super) fn selected(owner: &mut Owner, root: &Path) -> StartupMemberSelection {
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
    use super::fragment_planning::FragmentPlotSelection;
    let (root, mut owner) = super::super::service_workset_tests::fixture();
    let first = selected(&mut owner, &root);
    let second = selected_named(&mut owner, &root, "second-startup-member");
    let members = [&first, &second];
    let expected = owner.session.evidence().body.workset.clone();
    let sources = super::super::super::retained_source::workset(&root)
        .unwrap()
        .unwrap();
    let choices: Vec<_> = sources
        .iter()
        .zip(members)
        .map(|(source, member)| {
            conduit_planner::default_expanded_placements(
                &source.plot.expanded,
                std::slice::from_ref(&member.member.host_advertisement),
            )
            .unwrap()
        })
        .collect();
    let connection_bases = BTreeMap::new();
    let line_candidates = BTreeMap::new();
    let fore_limits = BTreeMap::new();
    let connection_limits = BTreeMap::new();
    let bases = ["conduit.base/local@1".into()];
    let plots: Vec<_> = sources
        .iter()
        .zip(&choices)
        .map(|(source, placements)| FragmentPlotSelection {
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
            realizations: &[],
            resource_observations: &[],
            connection_limits: &connection_limits,
        })
        .collect();
    assert!(owner
        .plan_fragment_workset(&members, &plots[..1], None, 1000)
        .is_err());
    assert!(owner
        .plan_fragment_workset(&[&first, &first], &plots, None, 1000)
        .is_err());
    assert!(owner.session.realization().is_none());
    let requirement = conduit_core::BodyTimeRequirement::new(
        owner.session.evidence().body.body_id.as_str().to_owned(),
        conduit_core::BodyTimeTolerance::new(10, conduit_core::TemporalScale::Milliseconds),
        conduit_core::MonotonicDuration::new(1, conduit_core::TemporalScale::Milliseconds),
    )
    .unwrap();
    owner
        .plan_fragment_workset(&members, &plots, Some(requirement.clone()), 1000)
        .unwrap();
    let proposed = owner.session.realization().unwrap();
    assert_eq!(proposed.plan.workset, expected);
    assert_eq!(proposed.plan.body_time_requirement, Some(requirement));
    assert!(proposed.play.is_none());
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
    assert_eq!(
        owner
            .prepare_fragment_member_cohort(&[&first, &first], 1000, &[])
            .err()
            .as_deref(),
        Some("fragment cohort repeats a selected Host")
    );
    assert_eq!(
        owner
            .prepare_fragment_member_cohort(&members, 0, &[])
            .err()
            .as_deref(),
        Some("fragment cohort requires a finite service deadline")
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn paired_planning_requires_the_original_owner_and_the_selected_member() {
    use super::fragment_planning::FragmentPlotSelection;
    let (root, mut owner) = super::super::service_workset_tests::fixture();
    let member = selected(&mut owner, &root);
    let local = owner.host.advertisement().clone();
    let remote = &member.member.host_advertisement;
    let members = [&member];
    let expected = owner.session.evidence().body.workset.clone();
    let sources = super::super::super::retained_source::workset(&root)
        .unwrap()
        .unwrap();
    let choices: Vec<_> = sources
        .iter()
        .zip([&local, remote])
        .map(|(source, host)| {
            conduit_planner::default_expanded_placements(
                &source.plot.expanded,
                std::slice::from_ref(host),
            )
            .unwrap()
        })
        .collect();
    let connection_bases = BTreeMap::new();
    let line_candidates = BTreeMap::new();
    let fore_limits = BTreeMap::new();
    let limits = conduit_planner::ConnectionQueueLimits {
        item_capacity: 1,
        byte_capacity: conduit_core::DEFAULT_CONNECTION_BYTE_CAPACITY,
    };
    let connection_limits: Vec<BTreeMap<_, _>> = sources
        .iter()
        .map(|source| {
            source
                .plot
                .expanded
                .connections
                .iter()
                .map(|connection| {
                    (
                        (
                            connection.source_gear_id.clone(),
                            connection.source_port_id.clone(),
                            connection.sink_gear_id.clone(),
                            connection.sink_port_id.clone(),
                        ),
                        limits,
                    )
                })
                .collect()
        })
        .collect();
    assert!(connection_limits.iter().any(|limits| !limits.is_empty()));
    let bases = ["conduit.base/local@1".into()];
    let plots: Vec<_> = sources
        .iter()
        .zip(&choices)
        .zip(&connection_limits)
        .map(
            |((source, placements), connection_limits)| FragmentPlotSelection {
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
                realizations: &[],
                resource_observations: &[],
                connection_limits,
            },
        )
        .collect();
    assert!(owner
        .plan_fragment_workset(&members, &plots[..1], None, 1000)
        .is_err());
    assert!(owner
        .plan_fragment_workset(&[&member, &member], &plots, None, 1000)
        .is_err());
    assert!(owner.session.realization().is_none());
    owner
        .plan_fragment_workset(&members, &plots, None, 1000)
        .unwrap();
    let proposed = owner.session.realization().unwrap();
    assert_eq!(proposed.plan.workset, expected);
    assert!(proposed.play.is_none());
    let planned_cords: Vec<_> = proposed
        .plan
        .plots
        .iter()
        .flat_map(|plot| &plot.plan.fragments)
        .flat_map(|fragment| &fragment.connections)
        .collect();
    assert!(!planned_cords.is_empty());
    assert!(planned_cords.iter().all(|cord| {
        cord.item_capacity == limits.item_capacity && cord.byte_capacity == limits.byte_capacity
    }));
    let assigned: std::collections::BTreeSet<_> = proposed
        .plan
        .plots
        .iter()
        .flat_map(|plot| &plot.plan.fragments)
        .map(|fragment| {
            (
                &fragment.host_id,
                &fragment.boot_id,
                fragment.offer_generation,
            )
        })
        .collect();
    assert_eq!(
        assigned,
        [&local, remote]
            .map(|ad| (&ad.host_id, &ad.boot_id, ad.offer_generation))
            .into()
    );

    #[cfg(unix)]
    {
        use crate::durable_host_control::startup_member::drive_member_turn;
        use conduit_std_host::{body_execution::CommittedBodyStartup, RunControl, ThreadTimer};

        let plan = proposed.plan.clone();
        let wake = proposed.wake.clone();
        let mut remote_host = StdHost::new_with_config(StdHostConfig {
            host_id: remote.host_id.clone(),
            boot_id: remote.boot_id.clone(),
            offer_generation: remote.offer_generation,
        });
        assert_eq!(remote_host.advertisement(), remote);
        let mut local_ticket = owner
            .host
            .prepare_owner_fragments(&wake, &plan, &mut ThreadTimer)
            .unwrap();
        let play = local_ticket.receipt().global_play.clone();
        let mut remote_ticket = remote_host
            .prepare_member_fragments(&wake, &plan, &play, None, &mut ThreadTimer)
            .unwrap();
        let local_receipt = local_ticket.receipt().clone();
        let remote_receipt = remote_ticket.receipt().clone();
        let (started, started_wake) = owner
            .host
            .acknowledge_member_fragment_preparations(
                &wake,
                &plan,
                &[(&local, &local_receipt), (remote, &remote_receipt)],
            )
            .unwrap();
        assert_eq!(started, play);
        super::super::continuing::startup::retain_acknowledgment(
            &mut owner,
            &root,
            started,
            started_wake,
        )
        .unwrap();
        let startup =
            CommittedBodyStartup::from_retained(owner.session.evidence(), &plan, &play).unwrap();
        let mut local_active = owner
            .host
            .commit_member_fragment_preparation(&mut local_ticket, &plan, &startup)
            .unwrap();
        let mut remote_active = remote_host
            .commit_member_fragment_preparation(&mut remote_ticket, &plan, &startup)
            .unwrap();
        let stop = RunControl::default();
        let expiry = crate::durable_host::current_time_millis().unwrap() + 5000;
        for (active, host, receipt) in [
            (&mut local_active, &mut *owner.host, &local_receipt),
            (&mut remote_active, &mut remote_host, &remote_receipt),
        ] {
            let result = drive_member_turn(active, host, receipt, &stop, expiry).unwrap();
            assert!(result.progressed);
            assert!(!result.kernels_drained);
        }
        stop.request_stop(conduit_std_host::RunControlRequestId::new("paired-proof-stop").unwrap())
            .unwrap();
        for (active, host, receipt) in [
            (&mut local_active, &mut *owner.host, &local_receipt),
            (&mut remote_active, &mut remote_host, &remote_receipt),
        ] {
            assert_eq!(
                drive_member_turn(active, host, receipt, &stop, expiry)
                    .err()
                    .as_deref(),
                Some("committed member kernel was cancelled"),
            );
            host.release_committed_member_fragments(active).unwrap();
            assert!(active.is_empty());
        }
    }
    std::fs::remove_dir_all(root).unwrap();
}
