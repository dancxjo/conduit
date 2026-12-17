//! Explicit one-Wake grants for initialized local equipment.
use conduit_core::AuthorityGrant;
use conduit_semantic_catalog::{MICROPHONE_PCM_SOURCE_KIND, STARTUP_CHIME_KIND};
use conduit_std_host::StdHost;

pub(super) fn prepare(
    host: &StdHost,
    sources: &[(
        &crate::plot_source::CanonicalSource,
        &conduit_plot::ExpandedAuthoringPlot,
    )],
    authorize_startup_chime: bool,
    authorize_microphone_capture: bool,
) -> Result<Vec<(&'static str, AuthorityGrant)>, String> {
    let mut grants = Vec::with_capacity(2);
    let has_kind = |kind| {
        sources.iter().any(|(_, plot)| {
            plot.expanded
                .gears
                .iter()
                .any(|gear| gear.kind_id.as_str() == kind)
        })
    };
    if authorize_startup_chime {
        if !has_kind(STARTUP_CHIME_KIND) {
            return Err("Body has no retained Startup Chime".into());
        }
        grants.push((
            STARTUP_CHIME_KIND,
            host.startup_chime_authority_grant(&grant_id("startup-chime")?)?,
        ));
    }
    if authorize_microphone_capture {
        if !has_kind(MICROPHONE_PCM_SOURCE_KIND) {
            return Err("Body has no retained finite microphone capture".into());
        }
        grants.push((
            MICROPHONE_PCM_SOURCE_KIND,
            host.finite_microphone_authority_grant(&grant_id("microphone-capture")?)?,
        ));
    }
    Ok(grants)
}

fn grant_id(effect: &str) -> Result<String, String> {
    let mut nonce = [0_u8; 16];
    getrandom::fill(&mut nonce).map_err(|_| format!("{effect} grant entropy unavailable"))?;
    Ok(format!("wake/{effect}/{:032x}", u128::from_be_bytes(nonce)))
}
