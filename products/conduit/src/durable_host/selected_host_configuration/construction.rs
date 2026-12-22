//! Installed configuration dispatch and read-only streaming provider construction.
use super::*;
use crate::cli::InstalledModelOptions;
use crate::durable_host::selected_model;
use conduit_host_make::{BaseInitialization, CapabilityIntent, ConfigurationBase, ResourceBudget};
use conduit_std_host::hosted_local_model::{
    resource_bytes, resource_offers, LocalModelKindProfile,
};
use conduit_std_offers::installed_model as model;

pub(in crate::durable_host) fn review(
    path: &Path,
    options: InstalledModelOptions,
    resident_chat: bool,
) -> Result<(), String> {
    if options.model_profiles.as_slice() != [LocalModelKindProfile::StreamGenerateTurns] {
        return Err("review requires exactly --model-profile stream-generate-turns".into());
    }
    let bytes = bounded_read(path, MAXIMUM_SOURCE_BYTES)?;
    let source = std::str::from_utf8(&bytes).map_err(|_| "Host Source must be UTF-8")?;
    let template = check(source)?;
    require_target(&template, running_target_id()?)?;
    let selected_model::Change::Replace(selection) = selected_model::change(options)? else {
        return Err("review requires an explicit local model".into());
    };
    let output = source_for_offer(&template, selection.reviewed_offer(), resident_chat)?;
    print!("{output}");
    Ok(())
}

pub(in crate::durable_host) fn source_for_offer(
    template: &CheckedHostConfiguration,
    offer: &conduit_ai::LocalModelOffer,
    resident_chat: bool,
) -> Result<String, String> {
    offer
        .validate()
        .map_err(|e| format!("invalid model offer: {e:?}"))?;
    if offer.supported_profiles.as_slice() != [LocalModelKindProfile::StreamGenerateTurns] {
        return Err("expected only streaming turn generation".into());
    }
    let mut host = template.configuration().clone();
    if host.bases.iter().any(|b| b.kind == model::BASE) {
        return Err("Host already declares a model Base".into());
    }
    host.bases.push(ConfigurationBase {
        kind: model::BASE.into(),
        implementation: Some(model::LOCAL_MODEL_IMPLEMENTATION.into()),
        implementations: vec![],
        initialization: Some(BaseInitialization {
            values: [(
                model::MODEL_CONTENT_IDENTITY_FIELD.into(),
                serde_json::Value::String(offer.identity.model_content_identity.clone()),
            )]
            .into(),
        }),
    });
    for resource in resource_offers(&offer.limits) {
        if host
            .resources
            .iter()
            .any(|b| b.id == resource.pool_id.as_str() || b.class == resource.class_id.as_str())
        {
            return Err(format!(
                "conflicting model pool {}",
                resource.pool_id.as_str()
            ));
        }
        host.resources.push(ResourceBudget {
            id: resource.pool_id.as_str().into(),
            class: resource.class_id.as_str().into(),
            slots: resource.capacity_units,
            bytes: resource_bytes(&resource),
        });
    }
    let mut pin = |kind: &str, implementation: &str| -> Result<(), String> {
        if host.capabilities.iter().any(|intent| intent.kind == kind) {
            return Err(format!("Host already declares {kind}"));
        }
        host.capabilities.push(CapabilityIntent {
            kind: kind.into(),
            pinned_implementation: Some(implementation.into()),
        });
        Ok(())
    };
    pin(
        model::LLM_STREAM_GENERATE_TURNS_KIND,
        model::LOCAL_MODEL_IMPLEMENTATION,
    )?;
    if resident_chat {
        // Preserve the template's pools for its existing residents. The reviewed
        // Source explicitly budgets the additional projection before installation.
        let face = conduit_std_offers::resident_chat_face_offer();
        let units = face
            .resource_requirements
            .iter()
            .find(|r| r.class_id.as_str() == conduit_core::FACE_RESOURCE_CLASS)
            .ok_or("resident Chat projection lacks a Face requirement")?
            .units;
        const POOL: &str = "std/resident-chat-face";
        if host.resources.iter().any(|pool| pool.id == POOL) {
            return Err(format!("conflicting resident Chat pool {POOL}"));
        }
        host.resources.push(ResourceBudget {
            id: POOL.into(),
            class: conduit_core::FACE_RESOURCE_CLASS.into(),
            slots: units,
            bytes: u64::from(units),
        });
        for capability in conduit_std_offers::resident_chat_processing_offers()
            .into_iter()
            .chain([
                face,
                conduit_std_offers::body_conversation_context_std_offer(),
            ])
        {
            pin(
                capability.kind_id.as_str(),
                capability.implementation.implementation_id.as_str(),
            )?;
        }
    }
    let source = canonical_host_configuration_conduit(&host)
        .map_err(|e| format!("model Host Source: {e:?}"))?;
    Ok(Selection::from_source(&source, running_target_id()?)?.source)
}

pub(in crate::durable_host) fn configure(
    options: crate::cli::ConfigureOptions,
) -> Result<(), String> {
    configure_with_residence(
        &options.state_dir,
        options.configuration.as_deref(),
        options.clear,
        options.image.as_deref(),
        options.residence_source.as_deref(),
        options.recording_producer.as_deref(),
    )
}

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
mod tests {
    use super::*;

    const TEMPLATE: &str =
        include_str!("../../../../../targets/std/profiles/linux-ambient.host.conduit");

    fn streaming() -> conduit_ai::LocalModelOffer {
        let mut offer = selected_model::fixture_retained_selection()
            .reviewed_offer()
            .clone();
        offer.supported_profiles = vec![LocalModelKindProfile::StreamGenerateTurns];
        offer
    }

    #[test]
    fn checked_review_preserves_other_equipment_and_prices_each_unit_once() {
        let offer = streaming();
        let source = source_for_offer(&check(TEMPLATE).unwrap(), &offer, false).unwrap();
        assert!(!source.contains("http://127.0.0.1:1"));
        let old = check(TEMPLATE).unwrap();
        let reviewed = check(&source).unwrap();
        let config = reviewed.configuration();
        assert_eq!(old.configuration().limits, config.limits);
        assert_eq!(
            old.configuration().resources.len() + 5,
            config.resources.len()
        );
        for budget in &old.configuration().resources {
            assert!(config.resources.contains(budget));
        }
        let budget = |class: &str| config.resources.iter().find(|b| b.class == class).unwrap();
        assert_eq!(budget(model::LOCAL_MODEL_MEMORY_RESOURCE).bytes, 1_048_576);
        assert_eq!(budget(model::LOCAL_MODEL_QUEUE_KIB_RESOURCE).bytes, 16_384);
        assert_eq!(
            config.capabilities.len(),
            old.configuration().capabilities.len() + 1
        );
        assert!(source.contains(&offer.identity.model_content_identity));
        assert!(source_for_offer(&reviewed, &offer, false)
            .unwrap_err()
            .contains("already declares a model"));
    }

    #[test]
    fn resident_review_preserves_the_ambient_pool_and_budgets_chat_once() {
        let template = check(TEMPLATE).unwrap();
        let source = source_for_offer(&template, &streaming(), true).unwrap();
        let reviewed = check(&source).unwrap();
        let resources = &reviewed.configuration().resources;
        for pool in &template.configuration().resources {
            assert!(resources.contains(pool));
        }
        let chat = resources
            .iter()
            .find(|p| p.id == "std/resident-chat-face")
            .unwrap();
        assert_eq!(chat.class, conduit_core::FACE_RESOURCE_CLASS);
        assert_eq!((chat.slots, chat.bytes), (1, 1));
        let collision = TEMPLATE.replace("timer/main", "std/resident-chat-face");
        assert!(
            source_for_offer(&check(&collision).unwrap(), &streaming(), true)
                .unwrap_err()
                .contains("conflicting resident Chat pool")
        );
    }

    #[test]
    fn reject_wrong_profile_and_pool_collisions() {
        let selection = selected_model::fixture_retained_selection();
        assert!(
            source_for_offer(&check(TEMPLATE).unwrap(), selection.reviewed_offer(), true)
                .unwrap_err()
                .contains("streaming turn")
        );
        let collision = TEMPLATE.replace("timer/main", "std/local-model-memory");
        assert!(
            source_for_offer(&check(&collision).unwrap(), &streaming(), false)
                .unwrap_err()
                .contains("conflicting model pool")
        );
    }
}
