//! Private IMAGE preparation through the actual bounded compiler process.
use super::{
    definition::{derive_image_definition, SourceCheckProviderIdentity},
    SelectedSourceCheckScope,
};
use conduit_core::{AuthorityGrant, ResourceGenerationId, ResourcePoolId};
use conduit_host_make::{CheckedHostConfiguration, HostImage};
use conduit_plot::{SourceCheckLimits, SourceCheckNativeSchema, SourceCheckRequest};
use conduit_std_host::{
    source_check::{
        process::SourceCheckProcessInput, PreparedSourceChecker, SourceCheckPreparationBounds,
    },
    source_file::CapturedSourceFile,
    ImmediateNativeSource, ImmediateSourcePreparationBudget, NativeSourceDefinition, RunControl,
    StdHostConfig,
};
use conduit_std_offers::*;
use sha2::{Digest, Sha256};

type PreparedProviderResult = Result<Box<dyn ImmediateNativeSource>, String>;

/// The authenticated local Source scope grants one immutable input to this
/// fresh Boot. The factory must run after the parent admits its IMAGE budget.
/// It does no Source acquisition, catalogue build or process work before then.
pub fn prepare_provider<'a>(
    config: &StdHostConfig,
    image: &HostImage,
    checked: &'a CheckedHostConfiguration,
    scope: SelectedSourceCheckScope,
) -> Result<
    (
        NativeSourceDefinition,
        ImmediateSourcePreparationBudget,
        ResourcePoolId,
        impl FnOnce() -> PreparedProviderResult + 'a,
    ),
    String,
> {
    if config.host_id != scope.host_id || checked.configuration_id() != scope.configuration_id {
        return Err("compiler scope differs from private Host and configuration".into());
    }
    let selected =
        conduit_workspace_make::CheckedSourceCheckInitialization::from_configuration(checked)?;
    let budget = ImmediateSourcePreparationBudget {
        preparation_bytes: selected
            .preparation_bytes
            .try_into()
            .map_err(|_| "compiler preparation overflows usize")?,
        retained_bytes: selected
            .retained_bytes
            .try_into()
            .map_err(|_| "compiler retention overflows usize")?,
    };
    let capture_bytes = u64::try_from(scope.capture_preparation_bytes)
        .map_err(|_| "capture preparation overflows u64")?;
    let required = [
        selected.address_space_bytes,
        selected.maximum_startup_bytes,
        selected.retained_bytes,
        selected.reply_bytes,
        4096,
        capture_bytes,
    ]
    .into_iter()
    .try_fold(0u64, u64::checked_add)
    .ok_or("compiler preparation backing overflows u64")?;
    if required > selected.preparation_bytes {
        return Err("selected compiler preparation omits Source capture or process backing".into());
    }
    let identity = format!(
        "{}/{}/{}",
        config.host_id.as_str(),
        config.boot_id.as_str(),
        scope.snapshot.sha256
    );
    let grant = AuthorityGrant {
        grant_id: format!("{identity}/read-selected-source").into(),
        contract_id: SOURCE_CHECK_AUTHORITY.into(),
        host_call_contract_id: SOURCE_CHECK_CALL.into(),
        subject_kind: SOURCE_CHECK_KIND.into(),
        host_id: config.host_id.clone(),
        boot_id: config.boot_id.clone(),
        capability_id: SOURCE_CHECK_IMPLEMENTATION.into(),
    };
    let provider = SourceCheckProviderIdentity {
        instance: format!("{identity}/compiler").into(),
        generation: config.offer_generation.0,
        resource_generation: ResourceGenerationId(format!("{identity}/prepared-report")),
    };
    let schema =
        SourceCheckNativeSchema::prepare().map_err(|e| format!("Source-check schema: {e:?}"))?;
    let (definition, preparation_pool) = derive_image_definition(
        config,
        image,
        checked,
        &conduit_workspace_make::catalog(),
        &schema,
        grant,
        provider,
    )?;
    let bounds = SourceCheckPreparationBounds {
        request_bytes: definition.input_bytes,
        report_bytes: definition.output_bytes,
        retained_bytes: budget.retained_bytes,
    };
    Ok((definition, budget, preparation_pool, move || {
        let source = CapturedSourceFile::from_file(scope.file, scope.maximum_source_bytes)
            .map_err(|e| format!("selected Source capture: {e:?}"))?
            .into_source();
        if format!("{:x}", Sha256::digest(source.as_bytes())) != scope.snapshot.sha256
            || conduit_plot::canonical_source_document_id(&source).as_str()
                != scope.snapshot.source_document_id
        {
            return Err("selected Source capture differs from the local policy snapshot".into());
        }
        let input = SourceCheckProcessInput {
            source,
            owner: scope.snapshot.owner.clone(),
            generation: scope.snapshot.generation,
            request: SourceCheckRequest {
                snapshot: scope.snapshot,
                context: super::context_revision(),
                entry: scope.entry,
                limits: SourceCheckLimits::default(),
            },
        };
        let control = RunControl::default();
        let result = super::from_configuration(checked)?
            .prepare(&input, &control)
            .map_err(|e| format!("selected Source compiler: {e:?}"))?;
        let provider =
            PreparedSourceChecker::from_process_outputs(&schema, &[result], bounds, &control)?
                .into_provider();
        Ok(Box::new(provider) as Box<dyn ImmediateNativeSource>)
    }))
}
