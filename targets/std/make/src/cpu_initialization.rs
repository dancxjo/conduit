//! Explicit native 64-bit CPU profile intent. Static checking validates the
//! requested target; fabrication does not execute or emulate its CPU provider.
use conduit_host_make::{
    BaseInitializationContract, CheckedHostConfiguration, ConfigurationValue, ImplementationOffer,
    KindConfigurationField, KindConfigurationRule,
};
pub const CPU_BASE_KIND: &str = "compute/cpu";
pub const CPU_IMPLEMENTATION: &str = "hosted/cpu-64@1";
pub fn cpu_initialization_contract() -> BaseInitializationContract {
    BaseInitializationContract {
        fields: vec![
            KindConfigurationField {
                key: "pointer_bits".into(),
                default_value: ConfigurationValue::U64(64),
                rule: KindConfigurationRule::U64Range {
                    minimum: 64,
                    maximum: 64,
                },
            },
            KindConfigurationField {
                key: "memory_pool".into(),
                default_value: ConfigurationValue::Text(String::new()),
                rule: KindConfigurationRule::DataLabel { maximum: 256 },
            },
            KindConfigurationField {
                key: "memory_bytes".into(),
                default_value: ConfigurationValue::U64(1),
                rule: KindConfigurationRule::U64Range {
                    minimum: 1,
                    maximum: u32::MAX as u64,
                },
            },
        ],
    }
}
pub(super) fn offer() -> ImplementationOffer {
    ImplementationOffer {
        base_kind: CPU_BASE_KIND.into(),
        implementation_id: CPU_IMPLEMENTATION.into(),
        implementation_revision: 1,
        target_patterns: vec!["std/x86_64/*".into(), "std/aarch64/*".into()],
        prerequisites: vec![],
        build_feature: None,
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedCpuInitialization {
    pub configuration_id: String,
    pub memory_pool: String,
    pub memory_bytes: u32,
}
impl CheckedCpuInitialization {
    pub fn from_configuration(checked: &CheckedHostConfiguration) -> Result<Self, String> {
        let configuration = checked.configuration();
        if configuration.target.os.as_deref() != Some("linux")
            || !matches!(
                configuration.target.architecture.as_str(),
                "x86_64" | "aarch64"
            )
        {
            return Err("selected CPU profile requires a supported 64-bit Linux target".into());
        }
        let mut bases = configuration
            .bases
            .iter()
            .filter(|base| base.kind == CPU_BASE_KIND);
        let base = bases.next().ok_or("no selected CPU Base")?;
        if bases.next().is_some()
            || !checked
                .resolved_bases()
                .iter()
                .any(|(kind, implementation)| {
                    kind == CPU_BASE_KIND && implementation == CPU_IMPLEMENTATION
                })
        {
            return Err("selected CPU requires one exact native implementation".into());
        }
        let values = base
            .initialization
            .as_ref()
            .ok_or("selected CPU requires explicit finite initialization")?
            .checked_values(&cpu_initialization_contract())?;
        let memory_pool = match values.get("memory_pool") {
            Some(ConfigurationValue::Text(value)) => value.clone(),
            _ => return Err("selected CPU memory pool missing".into()),
        };
        let memory_bytes = match values.get("memory_bytes") {
            Some(ConfigurationValue::U64(value)) => {
                u32::try_from(*value).map_err(|e| e.to_string())?
            }
            _ => return Err("selected CPU memory capacity missing".into()),
        };
        let budgets = configuration
            .resources
            .iter()
            .filter(|budget| budget.id == memory_pool)
            .collect::<Vec<_>>();
        if budgets.len() != 1
            || budgets[0].class != conduit_core::RUNTIME_MEMORY_RESOURCE_CLASS
            || budgets[0].slots != memory_bytes
            || budgets[0].bytes != u64::from(memory_bytes)
            || u64::from(memory_bytes) > configuration.limits.heap_arena_bytes
        {
            return Err("selected CPU requires its exact finite byte-counted memory pool within IMAGE heap bounds".into());
        }
        Ok(Self {
            configuration_id: checked.configuration_id().into(),
            memory_pool,
            memory_bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_host_make::{
        check_host_configuration, parse_host_configuration_conduit, MakeCatalog, MakePackageSet,
    };

    #[test]
    fn selected_cpu_resolves_the_exact_retained_pool() {
        let source = include_str!("../../profiles/linux-computer.host.conduit").replace(
            "  limits =",
            r#"  base = {kind: "compute/cpu", implementation: "hosted/cpu-64@1", initialization: {pointer_bits: 64, memory_pool: "ambient/facets", memory_bytes: 3130972}}
  need = {id: "ambient/facets", class: "conduit.resource/runtime-memory@1", slots: 3130972, bytes: 3130972}
  limits ="#,
        );
        let packages = MakePackageSet::compose(&[&crate::HostedMakePackage]).unwrap();
        let catalog = MakeCatalog::canonical().with_packages(&packages);
        let check = |source: &str| {
            check_host_configuration(
                parse_host_configuration_conduit(source).unwrap(),
                &catalog,
                &packages,
            )
            .unwrap()
        };
        let checked = check(&source);
        let cpu = CheckedCpuInitialization::from_configuration(&checked).unwrap();
        assert_eq!(cpu.memory_bytes, 3130972);
        assert_eq!(cpu.memory_pool, "ambient/facets");
        assert_eq!(cpu.configuration_id, checked.configuration_id());

        let changed = check(&source.replace("slots: 3130972", "slots: 3130971"));
        assert!(CheckedCpuInitialization::from_configuration(&changed).is_err());
    }
}
