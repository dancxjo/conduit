//! Source-specific numerical and expression offers precede ordinary local planning.
use super::*;
impl ProductExecutionContext {
    #[cfg(test)]
    pub(crate) fn local_std_for_plot(plot: &ExpandedCanonicalPlot) -> Result<Self, String> {
        Self::local_std_for_plot_with_source(plot, None)
    }

    pub(crate) fn local_std_for_source(
        plot: &ExpandedCanonicalPlot,
        source: &crate::plot_source::CanonicalSource,
    ) -> Result<Self, String> {
        Self::local_std_for_plot_with_source(plot, Some(source))
    }

    fn local_std_for_plot_with_source(
        plot: &ExpandedCanonicalPlot,
        source: Option<&crate::plot_source::CanonicalSource>,
    ) -> Result<Self, String> {
        let mut host = StdHost::new();
        host.prepare_numerical_realizations(plot)?;
        if let Err(why) = host.prepare_expression_realizations(plot) {
            if why != "std/source-expression/native-law-witness-unavailable@1" {
                return Err(why);
            }
            let Some(source) = source else {
                return Err(why);
            };
            let checked = source.check()?;
            host.prepare_source_expression_realizations(plot, &checked, source.startup)?;
        }
        let advertisement = host.advertisement().clone();
        Self::new(
            vec![advertisement],
            vec![ProductRuntime::std(host)],
            vec![BaseImplementationId::from("conduit.base/local@1")],
            Vec::new(),
            Vec::new(),
        )
    }
}
