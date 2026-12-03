//! Narrow original evaluator preparation for the funded Some(ResourceRef) profile.
use super::*;
use conduit_plot::QualifiedExpressionProgramStorage;
impl PreparedLocalExpressionBack {
    pub(crate) fn qualified_program_storage(
        placement: &PlannedGear,
    ) -> Result<QualifiedExpressionProgramStorage, String> {
        if placement.implementation_id.as_str()
            != conduit_std_offers::PURE_EXPRESSION_LOCAL_IMPLEMENTATION
        {
            return Err("Body residence expression has another implementation".into());
        }
        QualifiedExpressionProgramStorage::resource_reference_some_hex(encoded(placement)?)
            .map_err(|error| format!("Body residence program storage: {error:?}"))
    }
    pub(crate) fn qualified_retained_backing_bytes(&self) -> Option<usize> {
        self.0.qualified_retained_backing_bytes().ok()
    }
}
fn encoded(placement: &PlannedGear) -> Result<&str, String> {
    let [entry] = placement.configuration.as_slice() else {
        return Err("Body residence expression requires one original program".into());
    };
    match (&entry.value, entry.key.as_str()) {
        (ConfigurationValue::Text(value), "program") => Ok(value),
        _ => Err("Body residence expression program is not canonical Text".into()),
    }
}

impl PreparedLocalExpressionBack {
    /// The initialized owner establishes this exact Source/recipe witness once;
    /// each Play compares it without rebuilding a semantic offer or schema.
    #[cfg(target_os = "linux")]
    pub(crate) fn prepare_qualified_against(
        placement: &PlannedGear,
        expected: &conduit_core::CapabilityOffer,
        configuration: &[conduit_core::ConfigurationEntry],
    ) -> Result<Self, String> {
        if placement.configuration != configuration
            || placement.kind_id != expected.kind_id
            || placement.kind_contract_revision != expected.kind_contract_revision
            || placement.capability_id != expected.capability_id
            || placement.execution_profile_id != expected.implementation.execution_profile_id
            || placement.implementation_id != expected.implementation.implementation_id
            || placement.artifact_id != expected.implementation.artifact_id
            || placement.inputs != expected.inputs
            || placement.outputs != expected.outputs
            || placement.semantic_contract != expected.semantic_contract
            || placement.limits != expected.limits
            || placement.host_calls != expected.host_calls
            || placement.base.is_some()
            || !placement.resources.is_empty()
            || !placement.authority.is_empty()
            || !placement.pool_references.is_empty()
            || !placement.realization_properties.is_empty()
            || !placement.realization_characteristics.is_empty()
            || !placement.terminal_transductions.is_empty()
        {
            return Err("Body expression differs from its initialized Source witness".into());
        }
        let storage = Self::qualified_program_storage(placement)?;
        let program = PortableExpressionProgram::from_qualified_resource_reference_some_hex(
            encoded(placement)?,
            storage.preparation_bytes,
        )
        .map_err(|error| format!("Body expression decode: {error:?}"))?;
        let back = PreparedExpressionBack::qualified_resource_reference_some_storage(&program)
            .map_err(|error| format!("Body expression layout: {error:?}"))?;
        PreparedExpressionBack::prepare_qualified_resource_reference_some(
            &program,
            placement.inputs[0].temporal,
            back.preparation_bytes,
        )
        .map(Self)
        .map_err(|error| format!("Body expression prepare: {error:?}"))
    }
    pub(crate) fn qualified_preparation_backing_bound(
        _: &PlannedGear,
        storage: &QualifiedExpressionProgramStorage,
    ) -> Result<usize, String> {
        // Frozen offer/configuration witnesses are borrowed from their separate
        // initialized IMAGE owner; only the program and evaluator grow here.
        storage
            .preparation_bytes
            .checked_add(core::mem::size_of::<Self>())
            .ok_or_else(|| "Body expression backing overflow".into())
    }
}
