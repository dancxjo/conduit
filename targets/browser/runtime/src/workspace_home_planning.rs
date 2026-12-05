//! Select the existing graphical Mask for an admitted local Home producer.
use conduit_body::{BodyFaceSelector, BodyMaskChainPlan, BodyMaskTopology, BodyPlotPlan};
use conduit_core::{BootId, HostAdvertisement, HostId};
use conduit_semantic_catalog::AMBIENT_HOME_FACE_KIND;

pub(super) fn masks_for_wake(
    plots: &[BodyPlotPlan],
    hosts: &[HostAdvertisement],
    host_id: &HostId,
    boot_id: &BootId,
    foreground: Option<&conduit_body::ResidentPlot>,
) -> Result<Vec<BodyMaskTopology>, String> {
    let local = hosts
        .iter()
        .find(|host| &host.host_id == host_id && &host.boot_id == boot_id);
    if let (Some(local), Some(foreground)) = (local, foreground) {
        if let Some(part) = plots.iter().find(|part| &part.plot == foreground) {
            let mut selected = Vec::new();
            append_available_home_mask(&mut selected, core::slice::from_ref(part), local)?;
            if !selected.is_empty() {
                return Ok(selected);
            }
        }
    }
    let mut selected = super::patchbay_planning::masks(plots, hosts, host_id, boot_id)?;
    if let Some(local) = local {
        append_available_home_mask(&mut selected, plots, local)?;
    }
    Ok(selected)
}

pub(crate) fn append_available_home_mask(
    masks: &mut Vec<BodyMaskTopology>,
    plots: &[BodyPlotPlan],
    local: &HostAdvertisement,
) -> Result<(), String> {
    let Some((plot, placement)) = plots.iter().find_map(|part| {
        part.plan
            .fragments
            .iter()
            .filter(|fragment| {
                fragment.host_id == local.host_id && fragment.boot_id == local.boot_id
            })
            .find_map(|fragment| {
                fragment
                    .placements
                    .iter()
                    .find(|placement| {
                        placement.kind_id.as_str() == AMBIENT_HOME_FACE_KIND
                            && crate::installed_browser::ambient_home::funds_sample(
                                fragment,
                                &placement.placement_id,
                            )
                    })
                    .map(|placement| (&part.plot, placement))
            })
    }) else {
        return Ok(());
    };

    let planned = crate::workspace_mask::plan::planned_mask(
        local,
        crate::workspace_mask::plan::MASK_SOURCE,
        "browser-graphical",
    )?;
    let capability = &planned.show_placement().capability_id;
    if masks
        .iter()
        .filter_map(|topology| topology.chains.first())
        .flat_map(|chain| &chain.plan.fragments)
        .filter(|fragment| fragment.host_id == local.host_id && fragment.boot_id == local.boot_id)
        .flat_map(|fragment| &fragment.placements)
        .any(|stage| &stage.capability_id == capability)
    {
        // The current planner can admit only one initial graphical instance.
        return Ok(());
    }
    masks.push(BodyMaskTopology {
        face: BodyFaceSelector {
            plot: Some(plot.clone()),
            source_placement_id: Some(placement.placement_id.clone()),
        },
        chains: vec![BodyMaskChainPlan {
            stage_placement_ids: planned
                .plan
                .fragments
                .iter()
                .flat_map(|fragment| {
                    fragment
                        .placements
                        .iter()
                        .map(|stage| stage.placement_id.clone())
                })
                .collect(),
            plan: planned.plan,
        }],
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_body::{Body, BodyPlan, ResidentPlot};

    #[test]
    fn workspace_home_mask_names_the_exact_resident_and_never_duplicates_an_active_instance() {
        let plan = crate::installed_browser::ambient_home_route_tests::planned_home();
        let fragment = &plan.fragments[0];
        let host = crate::installed_browser::membership_advertisement(
            fragment.host_id.clone(),
            fragment.boot_id.clone(),
        );
        let resident = ResidentPlot::new(
            plan.source_document_id.clone(),
            plan.checked_plot_id.clone(),
        );
        let body = Body::born(
            resident.source_document_id.clone(),
            resident.checked_plot_id.clone(),
            1,
            "sign/born".into(),
        )
        .unwrap();
        let (_, wake) = body.wake(1, "sign/wake".into()).unwrap();
        let expected = fragment
            .placements
            .iter()
            .find(|placement| placement.kind_id.as_str() == AMBIENT_HOME_FACE_KIND)
            .unwrap()
            .placement_id
            .clone();
        let plots = vec![BodyPlotPlan {
            plot: resident.clone(),
            plan,
        }];
        let mut masks = Vec::new();
        append_available_home_mask(&mut masks, &plots, &host).unwrap();
        assert_eq!(masks[0].face.plot.as_ref(), Some(&resident));
        assert_eq!(masks[0].face.source_placement_id.as_ref(), Some(&expected));
        append_available_home_mask(&mut masks, &plots, &host).unwrap();
        assert_eq!(masks.len(), 1);
        let sealed = BodyPlan::seal_with_masks(&wake, plots, masks).unwrap();
        assert!(sealed.validate_for(&wake).is_ok());
    }
}
