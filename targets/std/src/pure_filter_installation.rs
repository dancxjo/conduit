//! Install exact pure expression and filter offers derived from checked source.
use crate::StdHost;
impl StdHost {
    pub fn install_pure_filter(
        &mut self,
        program: &conduit_plot::PortableExpressionProgram,
        temporal: conduit_core::PortTemporal,
    ) -> Result<(), String> {
        let offer = conduit_std_offers::pure_filter_std_offer(program, temporal)
            .map_err(|error| format!("pure filter contract: {error:?}"))?;
        self.install_checked_pure_offer(offer)
    }

    pub fn install_pure_expression(
        &mut self,
        program: &conduit_plot::PortableExpressionProgram,
        temporal: conduit_core::PortTemporal,
    ) -> Result<(), String> {
        let offer = conduit_std_offers::pure_expression_std_offer(program, temporal)
            .map_err(|error| format!("pure expression contract: {error:?}"))?;
        self.install_checked_pure_offer(offer)
    }

    fn install_checked_pure_offer(
        &mut self,
        offer: conduit_core::CapabilityOffer,
    ) -> Result<(), String> {
        self.kernel_resources.require_reference_reconfiguration()?;
        let mut advertisement = self.advertisement.clone();
        advertisement.capabilities.push(offer);
        crate::normalize_capability_offers(&mut advertisement.capabilities)?;
        let resources = self.kernel_resources.replacement_for(&advertisement)?;
        self.advertisement = advertisement;
        self.kernel_resources = resources;
        Ok(())
    }
}
