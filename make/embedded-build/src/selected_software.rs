//! Explicit checked software definitions for fabrication, never Ready custody.
//! Provenance: 0cbdcc5426 selected_software.rs; current realization compatibility
//! and independent per-document/aggregate expanded bounds remain explicit.
use crate::{generate_capability_offer_image, CapabilityOfferImageBounds};
use conduit_core as c;
use conduit_plot as p;
pub struct SelectedSoftwareOffer<'a> {
    pub node: u16,
    pub offer: &'a c::CapabilityOffer,
    pub configuration: &'a [c::ConfigurationEntry],
}
#[derive(Debug, Clone, Copy)]
pub struct SelectedSoftwareBounds {
    pub maximum_nodes: usize,
    pub maximum_offers: usize,
    pub maximum_image_bytes: usize,
    pub maximum_expanded_offer_bytes: usize,
    pub maximum_total_image_bytes: usize,
    pub maximum_total_expanded_bytes: usize,
}
pub struct PreparedSoftwareOffer<'a> {
    pub node: u16,
    pub offer: &'a c::CapabilityOffer,
    pub configuration: &'a [c::ConfigurationEntry],
    pub image: Vec<u8>,
    /// Actual expanded JSON length from this generated image, not caller input.
    pub expanded_offer_bytes: usize,
}
/// Check the whole explicit selection before emitting any image. Preserve its
/// order; unselected gears remain the caller's separate responsibility. These
/// artifacts initialize no provider, choose no native role and issue no grant.
pub fn prepare_selected_software<'a>(
    source: &'a p::ExpandedCanonicalPlot,
    selected: &[SelectedSoftwareOffer<'a>],
    bounds: SelectedSoftwareBounds,
) -> Result<Vec<PreparedSoftwareOffer<'a>>, String> {
    if source.gears.len() > bounds.maximum_nodes || selected.len() > bounds.maximum_offers {
        return Err("selected software count bound".into());
    }
    source
        .validate_expansion()
        .map_err(|e| format!("selected software expansion: {e:?}"))?;
    for (index, item) in selected.iter().enumerate() {
        if selected[..index].iter().any(|old| old.node == item.node) {
            return Err("duplicate selected software node".into());
        }
        let gear = source
            .gears
            .get(usize::from(item.node))
            .ok_or("selected software node range")?;
        if !gear.accepts_realization(item.offer) || item.configuration != gear.configuration {
            return Err("selected software differs from checked Source".into());
        }
        item.offer
            .validate_constructed_semantic_contract()
            .map_err(|e| format!("selected software contract: {e:?}"))?;
        item.offer
            .validate_state_retention()
            .map_err(|e| format!("selected software retention: {e:?}"))?;
    }
    let (mut images, mut expanded) = (0usize, 0usize);
    let mut result = Vec::with_capacity(selected.len());
    for item in selected {
        let remaining = bounds
            .maximum_total_expanded_bytes
            .checked_sub(expanded)
            .ok_or("software expanded image overflow")?;
        let remaining_image = bounds
            .maximum_total_image_bytes
            .checked_sub(images)
            .ok_or("software image overflow")?;
        let image = generate_capability_offer_image(
            item.offer,
            CapabilityOfferImageBounds {
                maximum_expanded_bytes: bounds.maximum_expanded_offer_bytes.min(remaining),
                maximum_image_bytes: bounds.maximum_image_bytes.min(remaining_image),
            },
        )
        .map_err(|e| format!("selected software image: {e:?}"))?;
        let document = conduit_wire::DeflatedDocument::parse_image(&image)
            .map_err(|_| "generated software image header")?;
        let expanded_offer_bytes = document.expanded_bytes();
        expanded = expanded
            .checked_add(expanded_offer_bytes)
            .ok_or("software expanded image overflow")?;
        images = images
            .checked_add(image.len())
            .ok_or("software image overflow")?;
        if expanded > bounds.maximum_total_expanded_bytes
            || images > bounds.maximum_total_image_bytes
        {
            return Err("software aggregate image bound".into());
        }
        result.push(PreparedSoftwareOffer {
            node: item.node,
            offer: item.offer,
            configuration: &source.gears[usize::from(item.node)].configuration,
            image,
            expanded_offer_bytes,
        });
    }
    Ok(result)
}
