//! Narrow explicit stopped publish-to-readonly adoption policy.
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
    let (Some(old_text), Some(new_text)) = (&prior.residence_source, &next.residence_source) else {
        return Ok(false);
    };
    let old = residence_workset::prepare(&prior.source, old_text, prior.host_image.as_ref())?;
    let new = residence_workset::prepare(&next.source, new_text, next.host_image.as_ref())?;
    if old.source.expanded.source_document_id == new.source.expanded.source_document_id
        && old.source.expanded.checked_plot_id == new.source.expanded.checked_plot_id
    {
        return Ok(false);
    }
    policy(&old, &new)?;
    let expected = super::super::owner::residence_transition_basis(root, &old.source)?;
    let installation = super::super::read_installation(&root.join("installation.json"))?;
    let boot = super::super::fresh_identity("boot/residence-preparation", &installation.host_id);
    let (host, selection) = body_residence::initialize(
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
