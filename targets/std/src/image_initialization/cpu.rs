//! Realize the checked native CPU's finite workspace in the IMAGE ledger.
use super::*;

pub struct SelectedCpuWorkspace {
    pub configuration_id: String,
    pub pool: String,
    pub bytes: u32,
}

impl SelectedCpuWorkspace {
    pub(crate) fn prepare(
        self,
        config: &StdHostConfig,
        image: &HostImage,
        checked: &conduit_host_make::CheckedHostConfiguration,
    ) -> Result<BaseProviderEntry, String> {
        let manifest = &image.manifest;
        let target = &checked.configuration().target;
        if !cfg!(target_os = "linux")
            || usize::BITS != 64
            || target.os.as_deref() != Some("linux")
            || target.architecture != std::env::consts::ARCH
            || checked.configuration_id() != self.configuration_id
            || manifest.source_configuration_id.as_deref() != Some(&self.configuration_id)
            || self.bytes == 0
        {
            return Err("CPU workspace requires its checked native 64-bit Linux IMAGE".into());
        }
        let mut cpus = manifest
            .base_selections
            .iter()
            .filter(|base| base.kind == "compute/cpu");
        let cpu = cpus
            .next()
            .ok_or("CPU workspace requires its selected Base")?;
        if cpus.next().is_some()
            || cpu.driver != "hosted/cpu-64@1"
            || !manifest.resource_budgets.iter().any(|resource| {
                resource.id == self.pool
                    && resource.class == RUNTIME_MEMORY_RESOURCE_CLASS
                    && resource.slots == self.bytes
                    && resource.bytes == u64::from(self.bytes)
            })
        {
            return Err("CPU workspace differs from its exact selected Base and byte pool".into());
        }
        Ok(BaseProviderEntry {
            base_id: cpu.id.as_str().into(),
            provider_instance_id: format!("{}/cpu64", config.boot_id.as_str()).into(),
            provider_generation: config.offer_generation.0,
            implementation_id: cpu.driver.as_str().into(),
            mechanism_family: cpu.kind.as_str().into(),
            enforcement_class: BaseEnforcementClass::Cooperative,
            lifecycle: BaseLifecycle::Ready,
            capabilities: Vec::new(),
            resources: vec![resource_offer(
                &self.pool,
                RUNTIME_MEMORY_RESOURCE_CLASS,
                self.bytes,
            )],
        })
    }
}
