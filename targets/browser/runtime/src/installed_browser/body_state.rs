//! Typed KEEP residence. The Back exchanges opaque canonical values with the
//! storage provider. Only a matching acknowledgement can emit Current.
use super::{
    factory::{validate_placement, BrowserInstallation},
    typed_state::{initial, Validator},
    BrowserBack,
};
use conduit_core::*;
use conduit_kernel::HostedValueStore;

pub(crate) const HOST_CALL: &str = "conduit.host/browser-body-state@1";
pub(crate) const RESOURCE_CLASS: &str = "conduit.resource/body-state-slot@1";
pub(crate) const IMPLEMENTATION: &str = "browser/indexeddb-body-state@1";
pub(crate) const VOLATILE: &str = "browser/volatile-state@1";
pub(crate) const MAXIMUM: usize = super::MAXIMUM_BROWSER_VALUE_BYTES;
pub(super) static INSTALLATION: BrowserInstallation = BrowserInstallation {
    implementation_id: IMPLEMENTATION,
    offer: super::typed_state::unreachable_offer,
    prepare,
    perform: None,
};

pub(super) static VOLATILE_INSTALLATION: BrowserInstallation = BrowserInstallation {
    implementation_id: VOLATILE,
    offer: super::typed_state::unreachable_offer,
    prepare,
    perform: None,
};

fn prepare(placement: &PlannedGear, values: &mut HostedValueStore) -> Result<BrowserBack, String> {
    validate_placement(
        placement,
        &super::typed_state::offer_for_placement(placement)?.ok_or("missing State offer")?,
    )?;
    BrowserBack::application_state(values, MAXIMUM as u32)
}

pub(crate) struct Cell {
    pub(crate) maximum: usize,
    validator: Validator,
    bytes: [u8; MAXIMUM],
    length: usize,
    recovering: bool,
}

impl Cell {
    pub(crate) fn for_placement(placement: &PlannedGear) -> Result<Option<Box<Self>>, String> {
        if !matches!(
            placement.implementation_id.as_str(),
            IMPLEMENTATION | VOLATILE
        ) {
            return Ok(None);
        }
        let maximum = placement
            .configuration
            .iter()
            .find_map(|entry| match (entry.key.as_str(), &entry.value) {
                ("maximum-bytes", ConfigurationValue::U64(n)) => usize::try_from(*n).ok(),
                _ => None,
            })
            .filter(|n| (1..=MAXIMUM).contains(n))
            .ok_or("invalid KEEP bound")?;
        let value = initial(&placement.configuration)?;
        let (encoded, validator) = super::typed_state::prepared_value(&value, maximum)?;
        if encoded.len() > maximum || !validator.validate(&encoded) {
            return Err("invalid KEEP initializer".into());
        }
        let mut bytes = [0; MAXIMUM];
        bytes[..encoded.len()].copy_from_slice(&encoded);
        Ok(Some(Box::new(Self {
            maximum,
            validator,
            bytes,
            length: encoded.len(),
            recovering: true,
        })))
    }

    pub(crate) fn begin(&mut self, input: &[u8]) -> Result<(), String> {
        if self.recovering {
            return if input == [0] {
                Ok(())
            } else {
                Err("expected KEEP recovery".into())
            };
        }
        if input.len() > self.maximum || !self.validator.validate(input) {
            return Err("invalid KEEP update".into());
        }
        self.bytes[..input.len()].copy_from_slice(input);
        self.length = input.len();
        Ok(())
    }

    pub(crate) fn value(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub(crate) fn acknowledge(&mut self, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() > self.maximum
            || !self.validator.validate(bytes)
            || (!self.recovering && self.value() != bytes)
        {
            return Err("invalid KEEP recovery or mismatched publication".into());
        }
        self.recovering = false;
        Ok(())
    }
}
