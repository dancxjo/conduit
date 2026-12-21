//! Match the installed owner selections with the checked IMAGE before offering equipment.
use conduit_host_make::{CheckedHostConfiguration, HostImage};
use conduit_std_host::hosted_local_model::HostedLocalModelAdapter;
use std::path::Path;

pub(super) fn prepare_model(
    checked: &CheckedHostConfiguration,
    installed: Option<(&Path, &crate::durable_host::Installation)>,
) -> Result<Option<Box<dyn HostedLocalModelAdapter>>, String> {
    let retained_model =
        installed.and_then(|(_, installation)| installation.selected_model.as_ref());
    let image_model = checked.configuration().bases.iter().any(|base| {
        base.kind == conduit_std_offers::installed_model::BASE && base.initialization.is_some()
    });
    if image_model != retained_model.is_some() {
        return Err(
            "selected IMAGE and retained Ollama equipment must both select the model".into(),
        );
    }
    let local_model: Option<
        Box<dyn conduit_std_host::hosted_local_model::HostedLocalModelAdapter>,
    > = retained_model
        .map(|selection| selection.initialize().map(|adapter| Box::new(adapter) as _))
        .transpose()?;
    Ok(local_model)
}

pub(super) fn context_body(
    image: &HostImage,
    installed: Option<(&Path, &crate::durable_host::Installation)>,
) -> Result<Option<conduit_body::BodyId>, String> {
    let context_body = if image.manifest.implementations.iter().any(|implementation| {
        implementation == conduit_std_offers::BODY_CONVERSATION_CONTEXT_STD_IMPLEMENTATION
    }) {
        let binding = installed
            .and_then(|(_, installation)| installation.body_state.as_ref())
            .ok_or("checked Body conversation context requires the retained owner Body")?;
        Some(crate::durable_host::installation_read::checked_biography(binding)?.body_id)
    } else {
        None
    };
    Ok(context_body)
}
