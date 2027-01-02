//! Scope checked documents to one synchronous browser workload review.
use super::{review_from_inventory, WorkloadReview};
use crate::creche::{catalog_preparation::CatalogPreparation, initial_plots, pcm_selection};

pub(in crate::creche) fn review(
    source: &str,
    selection: &str,
    host: &str,
    boot: &str,
) -> Result<WorkloadReview, String> {
    let mut catalogs = CatalogPreparation::default();
    let inventory = initial_plots::check_inventory_with_catalogs(source, &mut catalogs)?;
    let offer = initial_plots::reviewed_browser_host_with_inventory(
        &inventory,
        host.into(),
        boot.into(),
        &mut catalogs,
    )?;
    let (selection, authority) = pcm_selection::decode(selection, &offer.host_id, &offer.boot_id)?;
    review_from_inventory(
        &inventory,
        &selection,
        &[offer],
        &crate::installed_browser::local_bases(),
        &mut catalogs,
        authority,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_inventory_preserves_requirements_and_rejects_stale_inputs() {
        let source = "plot clock {\n    tick: time/every(1s)\n}";
        let plot = initial_plots::reviewed_inventory(source)
            .unwrap()
            .plots
            .remove(0);
        let selected = [initial_plots::InitialPlotSelection {
            name: plot.name,
            source_document_id: plot.source_document_id,
            checked_plot_id: plot.checked_plot_id,
        }];
        let selection = serde_json::to_string(&selected).unwrap();
        let host = "host/review";
        let boot = "boot/current";
        let offer = initial_plots::reviewed_browser_host(source, host.into(), boot.into()).unwrap();
        let expected = super::super::review(
            source,
            &selection,
            &[offer],
            &crate::installed_browser::local_bases(),
        )
        .unwrap();
        let actual = review(source, &selection, host, boot).unwrap();
        assert_eq!(actual.review, expected.review);
        assert_eq!(actual.required_resources, expected.required_resources);
        assert_eq!(actual.required_capabilities, expected.required_capabilities);

        let changed = "plot clock {\n    tick: time/every(2s)\n}";
        assert!(review(changed, &selection, host, boot)
            .unwrap_err()
            .contains("stale or substituted"));
        let stale = serde_json::json!({
            "host_id": host, "boot_id": "boot/prior", "scope": "buffered-output",
            "selection": selection
        });
        assert!(review(source, &stale.to_string(), host, boot).is_err());
    }
}
