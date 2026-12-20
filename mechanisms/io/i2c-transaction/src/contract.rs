//! Preparation-only contract derived from reviewed Conduit Types.

use alloc::vec;
#[cfg(feature = "source-catalog")]
use alloc::{format, string::String};
use conduit_core::{
    kind_id, port_id, CapabilityLimits, Kind, KindIdentity, PortDescriptor, PortDirection,
    PortTemporal, PreparedStructuredValueValidator, StructuredInfoRefusal, StructuredInfoType,
};
#[cfg(feature = "source-catalog")]
use conduit_plot::{check_syntax_document, parse_syntax_document, ProfileCatalog, StartupCatalog};

pub const I2C_KIND: &str = "machine/i2c/transact";
pub const I2C_CALL: &str = "conduit.host/i2c-transact@1";
pub const I2C_MAXIMUM_BYTES: u32 = 4096;
#[cfg(feature = "source-catalog")]
pub const I2C_TYPES: &str = include_str!("../../../../plots/device-protocols/i2c-types.conduit");

/// Exact schemas, prepared before Play. A definition is not an available Back,
/// selected endpoint, resource reservation or authority to perform a transfer.
pub struct I2cContract {
    request: StructuredInfoType,
    result: StructuredInfoType,
    kind: Kind,
}

impl I2cContract {
    pub fn request_type(&self) -> &StructuredInfoType {
        &self.request
    }
    pub fn result_type(&self) -> &StructuredInfoType {
        &self.result
    }
    pub fn kind(&self) -> &Kind {
        &self.kind
    }

    pub fn prepare() -> Result<Self, StructuredInfoRefusal> {
        // These immutable bytes are checked from the authored Types by build.rs.
        // Decoding retains ordinary bounded schemas, never a Source syntax tree.
        let request = StructuredInfoType::from_canonical_bytes(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/request.type"
        )))?;
        let result = StructuredInfoType::from_canonical_bytes(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/result.type"
        )))?;
        let port = |name: &str, ty: &StructuredInfoType, direction| {
            Ok(PortDescriptor {
                port_id: port_id(name),
                value_kind: ty.profile()?.value_kind().clone(),
                direction,
                temporal: PortTemporal::Flow { closes: true },
                abnormal_kind: None,
            })
        };
        let input = port("request", &request, PortDirection::Input)?;
        let output = port("result", &result, PortDirection::Output)?;
        let kind = Kind {
            kind_id: kind_id(I2C_KIND),
            kind_contract_revision: KindIdentity::from("machine/i2c/transact@1"),
            startup_parameters: vec![],
            shorthand: Some((input.port_id.clone(), output.port_id.clone())),
            inputs: vec![input],
            outputs: vec![output],
            configuration: vec![],
            semantic_laws: vec![],
            limits: CapabilityLimits {
                max_active_instances: 1,
                max_queue_items: 1,
                max_queue_bytes: I2C_MAXIMUM_BYTES,
            },
        };
        Ok(Self {
            request,
            result,
            kind,
        })
    }

    pub fn request_validator(
        &self,
    ) -> Result<PreparedStructuredValueValidator, StructuredInfoRefusal> {
        PreparedStructuredValueValidator::new(&self.request, I2C_MAXIMUM_BYTES as usize)
    }

    /// Authoring-only catalogs retain the checked refinement laws. MCU execution
    /// can omit this feature and its Source machinery entirely.
    #[cfg(feature = "source-catalog")]
    pub fn catalogs(&self) -> (StartupCatalog, ProfileCatalog) {
        let mut startup = StartupCatalog::new();
        let mut profile = ProfileCatalog::new();
        self.install_catalogs(&mut startup, &mut profile)
            .expect("isolated build-checked I2C catalog");
        (startup, profile)
    }

    /// Install checked meaning into an existing authoring catalog. No offer
    /// or authority is created by this operation.
    #[cfg(feature = "source-catalog")]
    pub fn install_catalogs(
        &self,
        startup: &mut StartupCatalog,
        profile: &mut ProfileCatalog,
    ) -> Result<(), String> {
        let syntax = parse_syntax_document(I2C_TYPES);
        let checked = check_syntax_document(&syntax, &StartupCatalog::new())
            .map_err(|error| format!("I2C Type Source: {error:?}"))?;
        for (name, path) in [
            ("I2cTransaction", "machine/i2c/transact/request"),
            ("I2cResult", "machine/i2c/transact/result"),
        ] {
            let ty = checked
                .native_types
                .iter()
                .find(|ty| ty.name == name)
                .ok_or_else(|| format!("I2C Type Source omitted {name}"))?;
            startup.insert_checked_native_type_from_document(path, &checked, &ty.identity)?;
        }
        startup.insert(conduit_plot::KindSignature {
            kind: I2C_KIND.into(),
            startup_parameters: vec![],
        })?;
        startup.insert_fore(I2C_KIND, self.kind.checked_front())?;
        profile
            .insert_kind(self.kind.clone())
            .map_err(|error| format!("I2C Kind: {error:?}"))
    }
}
