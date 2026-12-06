//! Funded original recording capture and ordinary quantity Face on one IMAGE.
use super::*;
use crate::{
    environment_recording_history::CapturedSnapshotSelection,
    environment_recording_history::{
        pair_provider_preparation_bytes, prepare_capture, prepare_pair_capture,
        provider_preparation_bytes, CheckedEnvironmentRecordingHistory,
        CheckedEnvironmentRecordingPairHistory,
    },
    kernel_preparation::StagedImageMemory,
    selected_native_source::image_worker::{stage_native_worker, ImageWorkerFactory},
};
use conduit_dht11_observation::ObservationContract;
use conduit_host_make::CheckedHostConfiguration;
use conduit_std_offers::{
    ENVIRONMENT_RECORDING_HISTORY_BASE as BASE,
    ENVIRONMENT_RECORDING_HISTORY_IMPLEMENTATION as IMPLEMENTATION,
    ENVIRONMENT_RECORDING_HISTORY_RESOURCE as RESOURCE,
    ENVIRONMENT_RECORDING_PAIR_HISTORY_BASE as PAIR_BASE,
    ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION as PAIR_IMPLEMENTATION,
};
use sha2::{Digest, Sha256};
use std::time::Duration;

impl StdHost {
    /// Initialize the selected original-recording Source and shared quantity Face.
    /// Reported recording context selects content interpretation, not authority.
    ///
    /// # Safety
    /// Root must retain the actual directory mapping, independently authorize
    /// its exact current read selection and the separate Source-use grant, and
    /// ensure configured directory selectors correspond to held descriptors.
    /// The IMAGE, references and producer metadata establish no IO authority,
    /// durable storage, publication ACK, producer trust or restart continuity.
    pub unsafe fn from_selected_environment_recording_history_image<'a>(
        config: StdHostConfig,
        image: &'a HostImage,
        catalog: &MakeCatalog,
        checked: &'a CheckedHostConfiguration,
        source_grant: AuthorityGrant,
        capture: CapturedSnapshotSelection<'a>,
    ) -> Result<Self, String> {
        bounded_image_preflight(&config, image)?;
        let memory = StagedImageMemory::verified(&config, image, checked, catalog)?;
        let parameters = CheckedEnvironmentRecordingHistory::from_configuration(checked)?;
        let definition = definition(
            &config,
            image,
            checked,
            source_grant,
            [parameters.source_pool, parameters.memory_pool],
            SourceShape::Single,
            &[(&parameters, capture)],
        )?;
        // Known checked schema construction is caller/catalog preparation, never
        // decoding of the original recording. Its retained material is charged
        // with the factory before the closure can perform capture/conversion.
        let contract = ObservationContract::prepare()
            .map_err(|why| format!("environment recording observation contract: {why:?}"))?;
        let preparation_bytes = provider_preparation_bytes(&contract)?
            .checked_add(
                contract
                    .retained_backing_bytes()
                    .ok_or("environment recording contract backing overflow")?,
            )
            .and_then(|bytes| bytes.checked_add(core::mem::size_of::<ObservationContract>()))
            .ok_or("environment recording factory preparation backing overflow")?;
        let factory = ImageWorkerFactory {
            budget: worker_budget(),
            provider_preparation_bytes: preparation_bytes,
            prepare: Box::new(move || {
                Ok(Box::new(prepare_capture(&contract, &parameters, capture)?))
            }),
        };
        let worker = stage_native_worker(image, checked, definition, factory, &memory)?;
        let mut initial = InitialBases {
            worker: Some(worker),
            memory: Some(memory),
            ..InitialBases::default()
        };
        initial.quantity_face = Some(super::reported_generation_face::prepare(
            &config, image, catalog, checked, &initial,
        )?);
        Self::from_selected_initial_bases(config.clone(), image, catalog, initial)
    }

    /// Initialize the exact paired History Source and selected projection Back.
    ///
    /// # Safety
    /// Root must hold both descriptor mappings and independently authorize
    /// each current read, plus the separate paired Source-use grant. Checked
    /// producer metadata and immutable references acquire no authority.
    pub unsafe fn from_selected_environment_recording_pair_history_image<'a>(
        config: StdHostConfig,
        image: &'a HostImage,
        catalog: &MakeCatalog,
        checked: &'a CheckedHostConfiguration,
        source_grant: AuthorityGrant,
        captures: [CapturedSnapshotSelection<'a>; 2],
    ) -> Result<Self, String> {
        bounded_image_preflight(&config, image)?;
        let memory = StagedImageMemory::verified(&config, image, checked, catalog)?;
        let parameters = CheckedEnvironmentRecordingPairHistory::from_configuration(checked)?;
        let [first, second] = parameters.recordings();
        let definition = definition(
            &config,
            image,
            checked,
            source_grant,
            [first.source_pool, first.memory_pool],
            SourceShape::Pair,
            &[(&first, captures[0]), (&second, captures[1])],
        )?;
        let contract = ObservationContract::prepare()
            .map_err(|why| format!("paired recording observation contract: {why:?}"))?;
        let preparation_bytes = pair_provider_preparation_bytes(&contract)?
            .checked_add(
                contract
                    .retained_backing_bytes()
                    .ok_or("paired recording contract backing overflow")?,
            )
            .and_then(|bytes| bytes.checked_add(core::mem::size_of::<ObservationContract>()))
            .and_then(|bytes| bytes.checked_add(parameters.preparation_backing_bytes()?))
            .ok_or("paired recording factory preparation backing overflow")?;
        let factory = ImageWorkerFactory {
            budget: worker_budget(),
            provider_preparation_bytes: preparation_bytes,
            prepare: Box::new(move || {
                let [first, second] = parameters.recordings();
                Ok(Box::new(prepare_pair_capture(
                    &contract,
                    [&first, &second],
                    captures,
                )?))
            }),
        };
        let worker = stage_native_worker(image, checked, definition, factory, &memory)?;
        let mut initial = InitialBases {
            worker: Some(worker),
            memory: Some(memory),
            ..InitialBases::default()
        };
        if image.manifest.implementations.iter().any(|implementation| {
            implementation == conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_IMPLEMENTATION
        }) {
            initial.quantity_face = Some(super::reported_generation_face::prepare_pair(
                &config, image, catalog, checked, &initial,
            )?);
        }
        Self::from_selected_initial_bases(config.clone(), image, catalog, initial)
    }
}
fn worker_budget() -> crate::NativeWorkerBudget {
    crate::NativeWorkerBudget {
        requested_stack_bytes: 2 * 1024 * 1024,
        maximum_stack_mapping_bytes: 2 * 1024 * 1024 + 64 * 1024,
        capture_timeout: Duration::from_secs(3),
        cancellation_timeout: Duration::from_millis(250),
    }
}

enum SourceShape {
    Single,
    Pair,
}

fn definition(
    config: &StdHostConfig,
    image: &HostImage,
    checked: &CheckedHostConfiguration,
    grant: AuthorityGrant,
    pools: [&str; 2],
    shape: SourceShape,
    captures: &[(
        &CheckedEnvironmentRecordingHistory<'_>,
        CapturedSnapshotSelection<'_>,
    )],
) -> Result<crate::NativeSourceDefinition, String> {
    for (parameters, capture) in captures {
        crate::environment_recording_history::validate_capture_selection(capture)?;
        if capture.selected.host != &config.host_id || capture.selected.boot != &config.boot_id {
            return Err("environment recording requires an independently held current Host/Boot read selection".into());
        }
        if parameters
            .reference
            .as_ref()
            .is_some_and(|reference| reference != capture.reference)
        {
            return Err(
                "environment recording reference differs from checked Host Source selection".into(),
            );
        }
    }
    let (base, implementation, instance, generation_domain, kind, offer) = match shape {
        SourceShape::Single => (
            BASE,
            IMPLEMENTATION,
            "environment-recording-history",
            "conduit/environment-recording-history-generation@1",
            conduit_semantic_catalog::environment_recording_history_kind()?,
            conduit_std_offers::environment_recording_history_offer()?,
        ),
        SourceShape::Pair => (
            PAIR_BASE,
            PAIR_IMPLEMENTATION,
            "environment-recording-pair-history",
            "conduit/environment-recording-pair-history-generation@1",
            conduit_semantic_catalog::environment_recording_pair_history_kind()?,
            conduit_std_offers::environment_recording_pair_history_offer()?,
        ),
    };
    let mut selections = image
        .manifest
        .base_selections
        .iter()
        .filter(|selected| selected.kind == base && selected.driver == implementation);
    let selected = selections
        .next()
        .ok_or("environment recording Source absent from IMAGE")?;
    if selections.next().is_some() {
        return Err("environment recording Source IMAGE selection is ambiguous".into());
    }
    let pool = |id: &str, class: &str| {
        image
            .manifest
            .resource_budgets
            .iter()
            .find(|pool| pool.id == id && pool.class == class)
            .map(|pool| resource_offer(&pool.id, &pool.class, pool.slots))
            .ok_or_else(|| format!("environment recording lacks checked {id} pool"))
    };
    // Exact initialized generation identity, never a content/commit receipt.
    // The complete checked configuration binds interpretation parameters while
    // current Root scope and original reference bind actual capture selection.
    let mut digest = Sha256::new();
    digest.update(generation_domain.as_bytes());
    let mut append = |part: &[u8]| {
        digest.update((part.len() as u64).to_le_bytes());
        digest.update(part);
    };
    for part in [
        checked.configuration_id(),
        config.host_id.as_str(),
        config.boot_id.as_str(),
    ] {
        append(part.as_bytes());
    }
    for (_, capture) in captures {
        let reference = capture
            .reference
            .encode()
            .map_err(|why| format!("environment recording reference: {why:?}"))?;
        append(&reference);
    }
    let generation = format!("sha256:{:x}", digest.finalize());
    let maximum = kind.limits.max_queue_bytes;
    Ok(crate::NativeSourceDefinition {
        kind,
        base: BaseProviderEntry {
            base_id: selected.id.as_str().into(),
            provider_instance_id: format!(
                "{}/{}/{instance}",
                config.host_id.as_str(),
                config.boot_id.as_str()
            )
            .into(),
            provider_generation: config.offer_generation.0,
            implementation_id: implementation.into(),
            mechanism_family: base.into(),
            enforcement_class: BaseEnforcementClass::Cooperative,
            lifecycle: BaseLifecycle::Ready,
            capabilities: vec![offer],
            resources: vec![
                pool(pools[0], RESOURCE)?,
                pool(pools[1], RUNTIME_MEMORY_RESOURCE_CLASS)?,
            ],
        },
        grant,
        resource_generation: ResourceGenerationId(generation),
        configuration: vec![],
        input_bytes: conduit_time::TICK_ENCODED_LEN,
        output_bytes: maximum,
        resource_bytes: u64::from(maximum),
    })
}
