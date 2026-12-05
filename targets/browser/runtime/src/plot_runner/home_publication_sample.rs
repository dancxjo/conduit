//! The latest completed observation from one exact local Home Face placement.
use super::{engine, placement_in_fragments, PlanFragment};
use conduit_core::PlacementId;
use conduit_semantic_catalog::{AMBIENT_HOME_FACE_KIND, AMBIENT_HOME_OBSERVATION_BYTES};

pub(super) struct HomeSample {
    placement: PlacementId,
    request_sequence: Option<u32>,
    bytes: Vec<u8>,
}

impl HomeSample {
    pub(super) fn prepare(fragments: &[PlanFragment]) -> Result<Option<Box<Self>>, String> {
        let mut placements = fragments
            .iter()
            .flat_map(|fragment| {
                fragment
                    .placements
                    .iter()
                    .map(move |placement| (fragment, placement))
            })
            .filter(|(fragment, placement)| {
                placement.kind_id.as_str() == AMBIENT_HOME_FACE_KIND
                    && crate::installed_browser::ambient_home::funds_sample(
                        fragment,
                        &placement.placement_id,
                    )
            })
            .map(|(_, placement)| placement);
        let Some(placement) = placements.next() else {
            return Ok(None);
        };
        if placements.next().is_some() {
            return Err("browser Body has more than one local Home Face".into());
        }
        Ok(Some(Box::new(Self {
            placement: placement.placement_id.clone(),
            request_sequence: None,
            // This extent is reserved within the Home source's preparation budget.
            bytes: Vec::with_capacity(AMBIENT_HOME_OBSERVATION_BYTES as usize),
        })))
    }

    #[cfg(feature = "creche-surface")]
    pub(super) fn placement(&self) -> &PlacementId {
        &self.placement
    }

    #[cfg(feature = "creche-surface")]
    pub(super) fn completed(&self, request_sequence: u32) -> Option<&[u8]> {
        (self.request_sequence == Some(request_sequence)).then_some(self.bytes.as_slice())
    }

    pub(super) fn verify<'a, 'b>(
        &'a mut self,
        pending: &'b engine::PendingHostEffect,
        fragments: &[PlanFragment],
    ) -> Result<Option<(&'a mut Self, &'b [u8])>, String> {
        let engine::BrowserHostEffect::Manifestation(manifestation) = &pending.effect else {
            return Ok(None);
        };
        if manifestation.kind_id != AMBIENT_HOME_FACE_KIND {
            return Ok(None);
        }
        if !placement_in_fragments(fragments, pending.request.node)
            .is_some_and(|(_, placement)| placement.placement_id == self.placement)
            || self
                .request_sequence
                .is_some_and(|prior| pending.request.request.0 <= prior)
            || manifestation.canonical_value.len() > AMBIENT_HOME_OBSERVATION_BYTES as usize
        {
            return Err("Home sample differs from the current planned presentation".into());
        }
        Ok(Some((self, &manifestation.canonical_value)))
    }

    pub(super) fn record(&mut self, request_sequence: u32, bytes: &[u8]) {
        self.bytes.clear();
        self.bytes.extend_from_slice(bytes);
        self.request_sequence = Some(request_sequence);
    }
}

#[cfg(all(test, feature = "creche-surface"))]
mod tests {
    use super::*;

    #[test]
    fn body_retains_only_the_exact_successfully_completed_home_manifestation() {
        use super::super::{
            body_start::{self, BodyStartRequest},
            TourHostEffect, TourProgress,
        };
        use conduit_body::{Body, BodyPlan, BodyPlotPlan, ResidentPlot};
        use conduit_core::{ResourceHealth, ResourceObservation};

        let plan = crate::installed_browser::ambient_home_route_tests::planned_home();
        let local = &plan.fragments[0];
        let host_id = local.host_id.clone();
        let boot_id = local.boot_id.clone();
        let source = local
            .placements
            .iter()
            .find(|placement| {
                placement.kind_id.as_str() == conduit_semantic_catalog::AMBIENT_HOME_OBSERVE_KIND
            })
            .unwrap();
        let wallpaper = serde_json::from_value(serde_json::json!({
            "placement_id": source.placement_id,
            "observation": r#"{"reason":"provider-rate-limited"}"#
        }))
        .unwrap();
        crate::membership_abi::ambient_home::select_for_body_test(&host_id, &boot_id);
        let host =
            crate::installed_browser::membership_advertisement(host_id.clone(), boot_id.clone());
        let observations = host
            .resources
            .iter()
            .enumerate()
            .map(|(index, pool)| ResourceObservation {
                host_id: host_id.clone(),
                boot_id: boot_id.clone(),
                offer_generation: host.offer_generation,
                pool_id: pool.pool_id.clone(),
                class_id: pool.class_id.clone(),
                health: ResourceHealth::Ready,
                unreserved_units: pool.capacity_units,
                utilized_units: 0,
                sign_id: format!("sign/home-observation-{index}").into(),
            })
            .collect();
        let checked = plan.checked_plot_id.clone();
        let body = Body::born(
            plan.source_document_id.clone(),
            checked.clone(),
            1,
            "sign/home-born".into(),
        )
        .unwrap();
        let mut evidence = conduit_body::BodyBiographyEvidence::born(
            body.clone(),
            conduit_body::BodyMembership::new(body.body_id.clone()).unwrap(),
            "Home".into(),
        )
        .unwrap();
        let (body, wake) = body.wake(1, "sign/home-wake".into()).unwrap();
        evidence.append_wake(body, wake.clone(), 2).unwrap();
        let plot = ResidentPlot::new(plan.source_document_id.clone(), checked.clone());
        let parts = vec![BodyPlotPlan { plot, plan }];
        let mut masks = Vec::new();
        crate::workspace_runtime::home_planning::append_available_home_mask(
            &mut masks, &parts, &host,
        )
        .unwrap();
        let plan = BodyPlan::seal_with_masks(&wake, parts, masks).unwrap();
        let (mut session, started) = body_start::prepare(BodyStartRequest {
            wake,
            plan,
            play_sequence: 1,
            local_host_id: host_id,
            local_boot_id: boot_id,
            externally_managed_plan_ids: vec![],
            wallpaper: Some(wallpaper),
            observations,
            body_evidence: Some(evidence),
            owner_face_revision: None,
            foreground_checked_plot_id: checked.as_str().into(),
            source: include_str!("../../../../../plots/ambient-home/main.conduit").into(),
        })
        .unwrap();
        let mut civil = [0; crate::browser_civil_clock::CIVIL_CLOCK_REPLY_BYTES];
        civil[..8].copy_from_slice(&1_793_523_600_876_u64.to_le_bytes());
        civil[8..10].copy_from_slice(&(-480_i16).to_le_bytes());
        civil[10..].copy_from_slice(b"2026-11-0101:00:00");
        let mut progress = started.progress;
        let mut presentations = 0;
        for _ in 0..12 {
            let TourProgress::Effect(effect) = progress else {
                panic!("Home stopped before its manifestation");
            };
            progress = match *effect {
                TourHostEffect::Timer(timer) => session
                    .complete_effect(
                        &timer.active_play_id,
                        &timer.placement_id,
                        timer.request_sequence,
                        None,
                    )
                    .unwrap(),
                TourHostEffect::CivilClockObservation(clock) => session
                    .complete_effect(
                        &clock.active_play_id,
                        &clock.placement_id,
                        clock.request_sequence,
                        Some(&civil),
                    )
                    .unwrap(),
                TourHostEffect::Manifestation(face) => {
                    let previous = session.home_sample.as_ref().unwrap().request_sequence;
                    if presentations == 1 {
                        assert!(previous.is_some());
                        let _terminal = session.refuse_effect(
                            &face.active_play_id,
                            &face.placement_id,
                            face.observation_sequence,
                            false,
                            1,
                        );
                        let outcomes =
                            serde_json::to_value(session.host_outcomes.evidence()).unwrap();
                        assert!(outcomes["records"].as_array().unwrap().iter().any(
                            |record| record["request"] == face.observation_sequence
                                && record["disposition"] == "failed"
                                && record["failure_detail"] == 1
                        ));
                        assert_eq!(
                            session.home_sample.as_ref().unwrap().request_sequence,
                            previous
                        );
                        return;
                    }
                    assert_eq!(previous, None);
                    assert!(session
                        .complete_effect(
                            "stale-play",
                            &face.placement_id,
                            face.observation_sequence,
                            None
                        )
                        .is_err());
                    assert!(session.home_sample.as_ref().unwrap().bytes.is_empty());
                    let next = session
                        .complete_effect(
                            &face.active_play_id,
                            &face.placement_id,
                            face.observation_sequence,
                            None,
                        )
                        .unwrap();
                    let completed = session.home_sample.as_ref().unwrap();
                    assert_eq!(completed.request_sequence, Some(face.observation_sequence));
                    let (_, clock, _) =
                        crate::installed_browser::ambient_home::decode(&completed.bytes).unwrap();
                    assert!(clock.contains("01:00:00"));
                    let request = |context: Option<&str>, prior_show_id: Option<&str>| {
                        serde_json::from_value(serde_json::json!({
                            "active_play_id": face.active_play_id,
                            "observation_sequence": face.observation_sequence,
                            "context": context,
                            "prior_show_id": prior_show_id,
                        }))
                        .unwrap()
                    };
                    let ack = |publication: &serde_json::Value| {
                        let effect = &publication["effect"];
                        crate::workspace_mask::BrowserMaskAcknowledgement {
                            show_id: effect["show_id"].as_str().unwrap().into(),
                            manifestation_id: effect["manifestation_id"].as_str().unwrap().into(),
                            mask_plan_id: effect["mask_plan_id"].as_str().unwrap().into(),
                            active_play_id: effect["mask_play"]["active_play_id"]
                                .as_str()
                                .unwrap()
                                .into(),
                            placement_id: effect["placement_id"].as_str().unwrap().into(),
                            face_id: effect["face_id"].as_str().unwrap().into(),
                            face_revision: effect["face_revision"].as_u64().unwrap(),
                        }
                    };
                    let workspace = session.home_face_prepare(request(None, None)).unwrap();
                    let workspace_ack = ack(&workspace);
                    assert!(session
                        .home_face_prepare(request(Some("room"), Some(&workspace_ack.show_id)))
                        .is_err());
                    assert!(session.home_face_acknowledge(workspace_ack.clone()).is_ok());
                    let room = session
                        .home_face_prepare(request(Some("room"), Some(&workspace_ack.show_id)))
                        .unwrap();
                    let room_ack = ack(&room);
                    assert_ne!(room_ack.face_id, workspace_ack.face_id);
                    assert!(session.home_face_acknowledge(room_ack.clone()).is_ok());
                    let inspection = session
                        .home_face_prepare(request(Some("inspection"), Some(&room_ack.show_id)))
                        .unwrap();
                    assert_ne!(inspection["effect"]["face_id"], room["effect"]["face_id"]);
                    assert!(session
                        .home_face_prepare(request(Some("workspace"), Some(&workspace_ack.show_id)))
                        .is_err());
                    assert!(session.home_face_acknowledge(room_ack).is_err());
                    let acknowledged = session.home_face_acknowledge(ack(&inspection)).unwrap();
                    assert_eq!(
                        acknowledged["mask_show"]["show"]["lifecycle"],
                        serde_json::to_value(conduit_face::ManifestationLifecycle::Available)
                            .unwrap()
                    );

                    presentations += 1;
                    next
                }
                _ => panic!("unexpected Home host effect"),
            };
        }
        panic!("Home did not present two observations");
    }

    #[test]
    fn completed_home_sample_storage_requires_the_exact_source_cord_and_reservation() {
        let plan = crate::installed_browser::ambient_home_route_tests::planned_home();
        let mut fragments = plan.fragments;
        let mut sample = HomeSample::prepare(&fragments).unwrap().unwrap();
        let capacity = sample.bytes.capacity();
        sample.record(1, &[7; AMBIENT_HOME_OBSERVATION_BYTES as usize]);
        sample.record(2, &[8]);
        assert_eq!(sample.bytes, [8]);
        assert_eq!(sample.bytes.capacity(), capacity);
        assert_eq!(sample.request_sequence, Some(2));

        let source = fragments[0]
            .placements
            .iter_mut()
            .find(|placement| {
                placement.kind_id.as_str() == conduit_semantic_catalog::AMBIENT_HOME_OBSERVE_KIND
            })
            .unwrap();
        source.resources.clear();
        assert!(HomeSample::prepare(&fragments).unwrap().is_none());
    }
}
