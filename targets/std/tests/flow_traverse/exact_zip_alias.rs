//! Compare checked and hosted exact zip across named and scoped glyph forms.
use super::*;

pub(super) struct ExactZipComparison<'a> {
    pub(super) source: &'a str,
    pub(super) startup: &'a StartupCatalog,
    pub(super) profiles: &'a ProfileCatalog,
    pub(super) offers: &'a [CapabilityOffer],
    pub(super) connection_bytes: u32,
    pub(super) inputs: &'a [ExternalForeInput],
    pub(super) named_plan: &'a Plan,
    pub(super) named_outputs: &'a [conduit_std_host::ExternalForeDelivery],
}

impl ExactZipComparison<'_> {
    pub(super) fn compare_aliases(&self) {
        let mut previous: Option<Plan> = None;
        for glyph in ["⋈", "&>"] {
            let source = format!(
                "sans glyphs\nwith flow/zip/exact as {glyph}\n{}",
                self.source
                    .replace(" zip: flow/zip/exact()\n", "")
                    .replace(
                        " left-elements.values >> zip.left\n right-elements.values >> zip.right\n zip.paired >> paired",
                        &format!(" left-elements.values {glyph} right-elements.values >> paired"),
                    )
            );
            let checked =
                check_syntax_document(&parse_syntax_document(&source), self.startup).unwrap();
            let authored =
                expand_canonical_plot_for_authoring(&checked, "fixture/pairs", self.profiles)
                    .unwrap();
            let (plan, outputs) = common_numeric_fold::run_producer_with_plan(
                &authored,
                self.offers.to_vec(),
                self.connection_bytes,
                self.inputs,
            );
            assert!(verify_plan(&plan));
            assert_eq!(outputs, self.named_outputs);
            let named = zip_placement(self.named_plan);
            let selected = zip_placement(&plan);
            assert_eq!(selected.implementation_id, named.implementation_id);
            assert_eq!(selected.execution_profile_id, named.execution_profile_id);
            assert_eq!(selected.configuration, named.configuration);
            assert_eq!(selected.semantic_contract, named.semantic_contract);
            assert_eq!(selected.limits, named.limits);
            assert_eq!(selected.host_calls, named.host_calls);
            assert_eq!(selected.inputs, named.inputs);
            assert_eq!(selected.outputs, named.outputs);
            if let Some(previous) = previous {
                assert_eq!(plan.checked_plot_id, previous.checked_plot_id);
                assert_eq!(plan.expanded_plot_id, previous.expanded_plot_id);
                assert_ne!(plan.source_document_id, previous.source_document_id);
            }
            previous = Some(plan);

            let malformed = source.replacen(
                "plot fixture/pairs (\n >> left: Vector <= 1024B\n >> right: Vector",
                "plot fixture/pairs (\n >> left: Vector <= 1024B\n >> right: Other",
                1,
            );
            assert_ne!(malformed, source);
            let malformed =
                check_syntax_document(&parse_syntax_document(&malformed), self.startup).unwrap();
            assert!(expand_canonical_plot_for_authoring(
                &malformed,
                "fixture/pairs",
                self.profiles
            )
            .is_err());
        }
    }
}

fn zip_placement(plan: &Plan) -> &PlannedGear {
    plan.fragments[0]
        .placements
        .iter()
        .find(|placement| placement.kind_id.as_str() == "flow/zip/exact")
        .unwrap()
}
