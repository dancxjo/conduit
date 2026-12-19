//! Headless checked model worker with optional checked speech recognition.
use super::Selection;
use conduit_host_make::{CheckedHostConfiguration, HostImage};
use conduit_std_host::{StdHost, StdHostConfig};
use conduit_std_offers::LOCAL_MODEL_IMAGE_BASE;

pub(super) fn initialize(
    selection: &Selection,
    config: StdHostConfig,
    image: &HostImage,
    checked: &CheckedHostConfiguration,
) -> Result<StdHost, String> {
    if selection.requires_scanout()?
        || checked.configuration().bases.iter().any(|base| {
            base.initialization.is_some()
                && !matches!(
                    base.kind.as_str(),
                    LOCAL_MODEL_IMAGE_BASE | "speech/recognizer"
                )
        })
    {
        return Err("selected model IMAGE requires a headless model/recognition worker".into());
    }
    let recognizer = checked
        .configuration()
        .bases
        .iter()
        .find(|base| base.kind == "speech/recognizer")
        .map(|base| {
            let initialization = base
                .initialization
                .as_ref()
                .ok_or("selected recognizer lacks checked initialization")?;
            super::recognition::initialize(initialization)
        })
        .transpose()?;
    StdHost::from_selected_model_worker_image(
        config,
        image,
        &conduit_workspace_make::catalog(),
        checked,
        recognizer,
    )
}
