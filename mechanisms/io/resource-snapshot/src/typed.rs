//! Typed reference, input and completion rules above the immutable record codec.
use alloc::vec::Vec;
use conduit_core::{
    BoundedResourceRef, ConfigurationValue, PlannedGear, MAXIMUM_RESOURCE_REFERENCE_ENCODED_BYTES,
};

use crate::{MAXIMUM_SNAPSHOT_BYTES, PUBLISH_OPERATION, READ_OPERATION};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnapshotPreparationRefusal {
    InvalidBinding,
    WrongReference,
}

#[derive(Debug, Eq, PartialEq)]
pub enum SnapshotValueRefusal<E> {
    WrongReference,
    InvalidContent(E),
    WrongCompletion,
}

pub struct TypedSnapshotOperation {
    reference: Vec<u8>,
    publish: bool,
}

impl TypedSnapshotOperation {
    pub fn prepare(
        placement: &PlannedGear,
        content_profile: &str,
    ) -> Result<(Self, BoundedResourceRef), SnapshotPreparationRefusal> {
        use SnapshotPreparationRefusal::*;
        let [call] = placement.host_calls.as_slice() else {
            return Err(InvalidBinding);
        };
        let publish = match call.contract_id.as_str() {
            PUBLISH_OPERATION => true,
            READ_OPERATION => false,
            _ => return Err(InvalidBinding),
        };
        let [configured] = placement.configuration.as_slice() else {
            return Err(InvalidBinding);
        };
        let ConfigurationValue::Text(hex) = &configured.value else {
            return Err(InvalidBinding);
        };
        if configured.key != "reference" {
            return Err(InvalidBinding);
        }
        if hex.is_empty()
            || hex.len() % 2 != 0
            || hex.len() > 2 * MAXIMUM_RESOURCE_REFERENCE_ENCODED_BYTES
        {
            return Err(WrongReference);
        }
        let mut decoded = [0; MAXIMUM_RESOURCE_REFERENCE_ENCODED_BYTES];
        let bytes = &mut decoded[..hex.len() / 2];
        for (byte, pair) in bytes.iter_mut().zip(hex.as_bytes().as_chunks::<2>().0) {
            *byte = (digit(pair[0]).ok_or(WrongReference)? << 4)
                | digit(pair[1]).ok_or(WrongReference)?;
        }
        let reference = BoundedResourceRef::decode(bytes).map_err(|_| WrongReference)?;
        let canonical = reference.encode().map_err(|_| WrongReference)?;
        if reference.content_profile.as_str() != content_profile || canonical[..] != bytes[..] {
            return Err(WrongReference);
        }
        Ok((
            Self {
                reference: canonical,
                publish,
            },
            reference,
        ))
    }

    pub fn is_publish(&self) -> bool {
        self.publish
    }

    pub fn maximum_output_bytes(&self) -> u32 {
        if self.publish {
            MAXIMUM_RESOURCE_REFERENCE_ENCODED_BYTES as u32
        } else {
            MAXIMUM_SNAPSHOT_BYTES as u32
        }
    }

    pub fn validate_input<E>(
        &self,
        bytes: &[u8],
        validate: impl FnOnce(&[u8]) -> Result<(), E>,
    ) -> Result<(), SnapshotValueRefusal<E>> {
        if self.publish {
            validate(bytes).map_err(SnapshotValueRefusal::InvalidContent)
        } else if bytes == self.reference.as_slice() {
            Ok(())
        } else {
            Err(SnapshotValueRefusal::WrongReference)
        }
    }

    /// A publish acknowledgement carries no data. A read acknowledgement
    /// supplies the payload already restored by the selected record codec.
    pub fn complete<'a, E>(
        &'a self,
        content: Option<&'a [u8]>,
        validate: impl FnOnce(&[u8]) -> Result<(), E>,
    ) -> Result<&'a [u8], SnapshotValueRefusal<E>> {
        match (self.publish, content) {
            (true, None) => Ok(&self.reference),
            (false, Some(bytes)) => {
                validate(bytes).map_err(SnapshotValueRefusal::InvalidContent)?;
                Ok(bytes)
            }
            _ => Err(SnapshotValueRefusal::WrongCompletion),
        }
    }
}

fn digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}
