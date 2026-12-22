//! Installed configuration dispatch and read-only streaming provider construction.
use super::*;
use crate::cli::InstalledModelOptions;
use crate::durable_host::selected_model;
use conduit_host_make::{BaseInitialization, CapabilityIntent, ConfigurationBase, ResourceBudget};
use conduit_std_host::hosted_local_model::{
    resource_bytes, resource_offers, LocalModelKindProfile,
};
use conduit_std_offers::installed_model as model;

impl Selection {
    pub(in crate::durable_host) fn is_ambient_owner(&self) -> Result<bool, String> {
        Ok(ambient::selected(&self.checked()?))
    }
}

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
        // The resident projection Base admits a single shared Face pool.
        // Price both projections while preserving any already funded capacity.
        let face = conduit_std_offers::resident_chat_face_offer();
        let ambient = template
            .configuration()
            .capabilities
            .iter()
            .filter_map(|intent| intent.pinned_implementation.as_deref())
            .filter_map(conduit_std_offers::AmbientFaceProjection::for_implementation)
            .map(|projection| projection.offer())
            .collect::<Result<Vec<_>, _>>()?;
        let units = ambient
            .iter()
            .chain([&face])
            .flat_map(|offer| &offer.resource_requirements)
            .filter(|r| r.class_id.as_str() == conduit_core::FACE_RESOURCE_CLASS)
            .try_fold(0u32, |sum, r| sum.checked_add(r.units))
            .ok_or("resident Face demand overflow")?;
        let mut pools = host
            .resources
            .iter_mut()
            .filter(|p| p.class == conduit_core::FACE_RESOURCE_CLASS);
        let pool = pools.next().ok_or("missing resident Face pool")?;
        if pools.next().is_some() {
            return Err("ambiguous resident Face pool".into());
        }
        pool.slots = pool.slots.max(units);
        pool.bytes = pool.bytes.max(u64::from(units));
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
    fn resident_review_prices_both_projections_in_one_pool() {
        for slots in [1, 2, 4] {
            let source = TEMPLATE.replace(
                "slots: 1, bytes: 1}",
                &format!("slots: {slots}, bytes: {slots}}}"),
            );
            let template = check(&source).unwrap();
            let output = source_for_offer(&template, &streaming(), true).unwrap();
            let reviewed = check(&output).unwrap();
            let resources = &reviewed.configuration().resources;
            for mut pool in template.configuration().resources.clone() {
                if pool.class == conduit_core::FACE_RESOURCE_CLASS {
                    pool.slots = slots.max(2);
                    pool.bytes = u64::from(pool.slots);
                }
                assert!(resources.contains(&pool));
            }
        }
        let face = TEMPLATE
            .lines()
            .find(|line| line.contains(conduit_core::FACE_RESOURCE_CLASS))
            .unwrap();
        let collision = TEMPLATE.replace(
            face,
            &format!("{face}\n{}", face.replace("ambient/face", "second/face")),
        );
        assert!(
            source_for_offer(&check(&collision).unwrap(), &streaming(), true)
                .unwrap_err()
                .contains("ambiguous resident Face pool")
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

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
#[path = "resident_preparation_tests.rs"]
mod resident_preparation_tests;
