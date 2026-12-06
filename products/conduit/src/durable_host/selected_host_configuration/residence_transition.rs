//! Checked stopped residence adoption policy.
//! Call only while both existing Host/Body locks are held by configure.
use super::*;
use conduit_core::{OfferGeneration, STATE_VALUE_KIND};
use conduit_std_host::StdHostConfig;

/// Return true only after the whole replacement has committed via Owner WAL.
/// Matching Source continues through the ordinary unchanged configure path.
pub(super) fn commit_if_changed(
    root: &Path,
    prior: Option<&Selection>,
    next: &Selection,
) -> Result<bool, String> {
    let Some(prior) = prior else { return Ok(false) };
    let (Some(_), Some(new_text)) = (&prior.residence_source, &next.residence_source) else {
        return Ok(false);
    };
    let (old, original_producer) = prior.prepare_residence()?;
    let (new, producer) = next.prepare_residence()?;
    if old.source.expanded.source_document_id == new.source.expanded.source_document_id
        && old.source.expanded.checked_plot_id == new.source.expanded.checked_plot_id
    {
        if prior.recording_producer != next.recording_producer {
            return Err(
                "Recorder producer changes require a new checked recording reference".into(),
            );
        }
        return Ok(false);
    }
    if original_producer.is_some() && producer.is_some() {
        let original = recording_rotation(&old, &new)?;
        super::super::owner::require_committed_recording_rotation(root, &original)?;
    } else {
        policy(&old, &new)?;
    }
    let expected = super::super::owner::residence_transition_basis(root, &old.source)?;
    let installation = super::super::read_installation(&root.join("installation.json"))?;
    let boot = super::super::fresh_identity("boot/residence-preparation", &installation.host_id);
    let (host, selection) = body_residence::initialize_selected(
        StdHostConfig {
            host_id: installation.host_id.into(),
            boot_id: boot.into(),
            offer_generation: OfferGeneration(1),
        },
        &new.image,
        &new.catalog,
        &new.checked,
        &new.source,
        &new.software,
        producer,
    )?;
    super::super::owner::Owner::commit_stopped_residence_recovery(
        root,
        host,
        selection,
        expected,
        new_text,
        &new.source,
        prior,
        next,
    )?;
    Ok(true)
}
/// Only the immutable Recorder reference may change in the checked workset
/// and equipment. Each preparation already matches that reference to its
/// explicit operator selection and to its independently configured producer.
fn recording_rotation(
    old: &residence_workset::Prepared,
    new: &residence_workset::Prepared,
) -> Result<conduit_core::BoundedResourceRef, String> {
    let mut old_gears = old.source.expanded.gears.clone();
    let mut new_gears = new.source.expanded.gears.clone();
    fn remove_reference(
        gears: &mut [conduit_plot::CheckedGear],
    ) -> Result<conduit_core::BoundedResourceRef, String> {
        let mut recordings = gears.iter_mut().filter(|gear| {
            gear.kind_id.as_str() == conduit_semantic_catalog::ENVIRONMENT_RECORDING_PUBLISH_KIND
        });
        let gear = recordings
            .next()
            .ok_or("Recorder rotation requires a recording Back")?;
        if recordings.next().is_some() {
            return Err("Recorder rotation requires one recording Back".into());
        }
        let [config] = gear.configuration.as_slice() else {
            return Err("Recorder rotation requires the exact reference configuration".into());
        };
        let conduit_core::ConfigurationValue::Text(encoded) = &config.value else {
            return Err("Recorder rotation requires its reference as Text".into());
        };
        if config.key != "reference" {
            return Err("Recorder rotation reference key differs".into());
        }
        let reference = body_residence::reference(encoded)?;
        gear.configuration.clear();
        Ok(reference)
    }

    let original = remove_reference(&mut old_gears)?;
    let replacement = remove_reference(&mut new_gears)?;
    let left = &old.source.expanded;
    let right = &new.source.expanded;
    if (original.identity, original.lifetime.version)
        == (replacement.identity, replacement.lifetime.version)
        || left.name != right.name
        || left.completion != right.completion
        || old_gears != new_gears
        || left.connections != right.connections
        || left.shared_pools != right.shared_pools
        || left.realization_backs != right.realization_backs
        || !left.activations.is_empty()
        || !right.activations.is_empty()
        || old.source.input_bindings != new.source.input_bindings
        || old.source.output_bindings != new.source.output_bindings
    {
        return Err(
            "Recorder rotation changed more than the selected original in the retained workset"
                .into(),
        );
    }
    fn normalized(
        checked: &conduit_host_make::CheckedHostConfiguration,
    ) -> conduit_host_make::HostConfiguration {
        let mut configuration = checked.configuration().clone();
        for base in configuration
            .bases
            .iter_mut()
            .filter(|base| base.kind == conduit_std_offers::JSON_SNAPSHOT_BASE)
        {
            if let Some(initialization) = &mut base.initialization {
                initialization.values.remove("reference");
            }
        }
        configuration
    }
    if normalized(&old.checked) != normalized(&new.checked) {
        return Err("Recorder rotation changed retained Host equipment or resource budgets".into());
    }
    Ok(original)
}

fn policy(
    old: &residence_workset::Prepared,
    new: &residence_workset::Prepared,
) -> Result<(), String> {
    let state = |plot: &conduit_plot::ExpandedAuthoringPlot| {
        plot.expanded
            .gears
            .iter()
            .find(|g| g.kind_id.as_str() == STATE_VALUE_KIND)
            .cloned()
            .ok_or("residence State absent")
    };
    // Each expansion independently validates its authored Cord provenance.
    // Removing publication changes source Cord ordinals, not the State Fore.
    let outputs = |plot: &conduit_plot::ExpandedAuthoringPlot| {
        plot.output_bindings
            .iter()
            .map(|b| {
                (
                    b.front_port_id.clone(),
                    b.gear_id.clone(),
                    b.gear_port_id.clone(),
                    b.track,
                )
            })
            .collect::<Vec<_>>()
    };
    if old.source.expanded.gears.len() != 3
        || new.source.expanded.gears.len() != 1
        || old.source.input_bindings.len() != 1
        || !new.source.input_bindings.is_empty()
        || old.source.expanded.name != new.source.expanded.name
        || state(&old.source)? != state(&new.source)?
        || outputs(&old.source) != outputs(&new.source)
    {
        return Err(
            "only unchanged State publish-to-readonly residence adoption is authorized".into(),
        );
    }
    let bases = |checked: &conduit_host_make::CheckedHostConfiguration| {
        checked
            .configuration()
            .bases
            .iter()
            .filter(|b| b.kind != conduit_std_offers::JSON_SNAPSHOT_BASE)
            .cloned()
            .collect::<Vec<_>>()
    };
    if bases(&old.checked) != bases(&new.checked)
        || !old
            .checked
            .configuration()
            .bases
            .iter()
            .any(|b| b.kind == conduit_std_offers::JSON_SNAPSHOT_BASE)
        || new
            .checked
            .configuration()
            .bases
            .iter()
            .any(|b| b.kind == conduit_std_offers::JSON_SNAPSHOT_BASE)
    {
        return Err(
            "readonly adoption changed retained State/timer equipment or kept JSON authority"
                .into(),
        );
    }
    Ok(())
}
