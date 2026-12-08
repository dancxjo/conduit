//! Prepare a checked immediate Source before publishing the selected IMAGE.
use super::*;
use crate::kernel_preparation::{ImageMemoryLease, StagedImageMemory};
use conduit_host_make::HostImage;

pub struct ImmediateSourcePreparationBudget {
    pub preparation_bytes: usize,
    pub retained_bytes: usize,
}

pub struct ImageImmediateSource<'a> {
    pub definition: NativeSourceDefinition,
    pub preparation_pool: ResourcePoolId,
    pub budget: ImmediateSourcePreparationBudget,
    pub prepare: Box<dyn FnOnce() -> Result<Box<dyn ImmediateNativeSource>, String> + 'a>,
}

pub(crate) struct PreparedImageImmediate {
    pub(crate) definition: NativeSourceDefinition,
    pub(crate) preparation_pool: ResourcePoolId,
    provider: Box<dyn ImmediateNativeSource>,
    memory: ImageMemoryLease,
}

impl ImageImmediateSource<'_> {
    pub(crate) fn stage(
        self,
        image: &HostImage,
        memory: &StagedImageMemory<'_>,
    ) -> Result<PreparedImageImmediate, String> {
        let [offer] = self.definition.base.capabilities.as_slice() else {
            return Err("selected immediate Source requires one exact Back".into());
        };
        let [pool] = self.definition.base.resources.as_slice() else {
            return Err("selected immediate Source requires one exact resource".into());
        };
        let manifest = &image.manifest;
        if self.budget.retained_bytes < ImageMemoryLease::owned_backing_bytes()
            || self.budget.preparation_bytes < self.budget.retained_bytes
            || !manifest.base_selections.iter().any(|base| {
                base.id == self.definition.base.base_id.as_str()
                    && base.kind == self.definition.base.mechanism_family.as_str()
                    && base.driver == self.definition.base.implementation_id.as_str()
            })
            || !manifest
                .implementations
                .iter()
                .any(|id| id == offer.implementation.implementation_id.as_str())
            || !manifest.resource_budgets.iter().any(|resource| {
                resource.id == self.preparation_pool.as_str()
                    && resource.class == RUNTIME_MEMORY_RESOURCE_CLASS
                    && resource.bytes >= self.budget.preparation_bytes as u64
                    && u64::from(resource.slots) >= self.budget.preparation_bytes as u64
            })
            || !manifest.resource_budgets.iter().any(|resource| {
                resource.id == pool.pool_id.as_str()
                    && resource.class == pool.class_id.as_str()
                    && resource.slots == pool.capacity_units
                    && resource.bytes == self.definition.resource_bytes
                    && usize::try_from(resource.bytes)
                        .is_ok_and(|bytes| bytes >= self.budget.retained_bytes)
            })
        {
            return Err("immediate Source differs from finite selected IMAGE".into());
        }
        let mut retained = memory.reserve(self.budget.preparation_bytes)?;
        let provider = (self.prepare)()?;
        retained.retain_result(self.budget.retained_bytes);
        Ok(PreparedImageImmediate {
            definition: self.definition,
            preparation_pool: self.preparation_pool,
            provider,
            memory: retained,
        })
    }
}

impl PreparedImageImmediate {
    pub(crate) fn finish(self, host: &mut crate::StdHost) -> Result<(), String> {
        validate_definition(&self.definition, &host.advertisement, None)?;
        host.native_source_compiler = Some(InitializedNativeSource {
            definition: self.definition,
            provider: NativeProvider::Immediate(self.provider),
            backing: None,
            _image_memory: Some(self.memory),
        });
        Ok(())
    }
}
