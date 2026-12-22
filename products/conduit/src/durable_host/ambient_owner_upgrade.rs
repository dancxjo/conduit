//! Privately initialize the checked replacement before changing owner State.
use super::*;
use conduit_core::OfferGeneration;
use conduit_std_host::{hosted_local_model::LocalModelKindProfile, StdHostConfig};

pub(super) fn migrate(
    directory: &Path,
    expected_body: &str,
    expected_workload_revision: u64,
    prepare_only: bool,
    add_patchbay: bool,
) -> Result<(), String> {
    upgrade(
        directory,
        expected_body,
        expected_workload_revision,
        Upgrade::Ambient {
            prepare_only,
            add_patchbay,
        },
    )
}

pub(super) enum Upgrade {
    Ambient {
        prepare_only: bool,
        add_patchbay: bool,
    },
    Chat,
}

pub(super) fn upgrade(
    directory: &Path,
    expected_body: &str,
    expected_workload_revision: u64,
    action: Upgrade,
) -> Result<(), String> {
    let (prepare_only, add_patchbay) = match action {
        Upgrade::Ambient {
            prepare_only,
            add_patchbay,
        } => (prepare_only, add_patchbay),
        Upgrade::Chat => (false, false),
    };
    let root = directory
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let _host = owner_lock::acquire(&root)?;
    let _body = owner_lock::body(&root)?;
    owner::recover_retained_state(&root)?;
    owner::verify_ambient_preparation_basis(
        &root,
        expected_body,
        expected_workload_revision,
        !prepare_only,
    )?;
    let installation = read_installation(&root.join("installation.json"))?;
    if installation
        .body_state
        .as_ref()
        .is_none_or(|binding| binding.body_id != expected_body)
        || installation.joined_body_state.is_some()
        // A private Boot can check the independently retained model. The
        // legacy migration has no authority to migrate a model-equipped owner.
        || matches!(action, Upgrade::Ambient { prepare_only: false, .. }) && installation.selected_model.is_some()
        || installation.selected_speech.is_some()
        || installation.selected_todo_checkpoint.is_some()
    {
        return Err(
            "Ambient migration requires the exact retained owner and checked IMAGE equipment"
                .into(),
        );
    }
    if matches!(action, Upgrade::Chat)
        && installation
            .selected_model
            .as_ref()
            .is_none_or(|selection| {
                selection.reviewed_offer().supported_profiles.as_slice()
                    != [LocalModelKindProfile::StreamGenerateTurns]
            })
    {
        return Err("resident Chat requires the reviewed stream-generate-turns selection".into());
    }
    let selected = installation
        .selected_host_configuration
        .as_ref()
        .ok_or("Ambient migration requires installed replacement construction")?;
    if selected.requires_scanout()? || selected.has_residence_source() {
        return Err("Ambient migration requires the headless owner IMAGE".into());
    }
    if installation.selected_model.is_some() && !selected.is_ambient_owner()? {
        return Err("model preparation requires the Ambient owner IMAGE".into());
    }
    let config = StdHostConfig {
        host_id: installation.host_id.as_str().into(),
        boot_id: fresh_identity("boot/ambient-workset-migration", &installation.host_id)
            .as_str()
            .into(),
        offer_generation: OfferGeneration(1),
    };
    let initialized = selected.initialize_image(
        config,
        Some((&root, &installation)),
        #[cfg(feature = "native-display")]
        None,
        #[cfg(feature = "native-display")]
        None,
    )?;
    if prepare_only {
        let advertisement = initialized.advertisement();
        let image = initialized
            .image_identity()
            .ok_or("private Ambient owner has no current IMAGE")?;
        use serde_json::json;
        println!(
            "{}",
            json!({
                "body_id": expected_body,
                "boot_id": advertisement.boot_id,
                "image_id": image.image_id,
                "advertisement": advertisement,
                "bases": advertisement.bases,
                "implementations": advertisement.capabilities.iter().map(|offer| &offer.implementation.implementation_id).collect::<Vec<_>>(),
            })
        );
        return Ok(());
    }
    if matches!(action, Upgrade::Chat) {
        let receipt = owner::install_stopped_resident_chat(
            &root,
            initialized,
            expected_body,
            expected_workload_revision,
        )?;
        println!("{receipt}");
        return Ok(());
    }
    let result = owner::migrate_stopped_ambient_workset(
        &root,
        initialized,
        expected_body,
        expected_workload_revision,
        add_patchbay,
    )?;
    println!(
        "{}",
        serde_json::to_string(&result).map_err(|error| error.to_string())?
    );
    Ok(())
}
