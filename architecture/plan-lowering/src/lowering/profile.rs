//! Exact fixed-storage profile selected before Plan lowering and Play start.

/// Backing width of the allocation-independent kernel tables emitted by this
/// package. This is a storage-profile fact, not a semantic or planner limit.
pub const FIXED_KERNEL_STORAGE_PORTS_PER_NODE: usize = 16;

/// Exact fixed-storage limits selected by a host before lowering and Play.
///
/// A constrained Host may select a narrower profile than the backing tables;
/// lowering then refuses a wider Plan before any kernel state is created.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct KernelStorageProfile {
    maximum_ports_per_node: usize,
    state_storage: Option<(u16, u32)>,
    owned_state_continuity: bool,
    body_state_residence: bool,
    wake_boot_state_residence: bool,
    partitioned_regions: bool,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum KernelStorageProfileError {
    ZeroPortsPerNode,
    ZeroStateStorage,
    ExceedsFixedStorage { requested: usize, available: usize },
}

impl KernelStorageProfile {
    pub const fn new(maximum_ports_per_node: usize) -> Result<Self, KernelStorageProfileError> {
        if maximum_ports_per_node == 0 {
            return Err(KernelStorageProfileError::ZeroPortsPerNode);
        }
        if maximum_ports_per_node > FIXED_KERNEL_STORAGE_PORTS_PER_NODE {
            return Err(KernelStorageProfileError::ExceedsFixedStorage {
                requested: maximum_ports_per_node,
                available: FIXED_KERNEL_STORAGE_PORTS_PER_NODE,
            });
        }
        Ok(Self {
            maximum_ports_per_node,
            state_storage: None,
            owned_state_continuity: false,
            body_state_residence: false,
            wake_boot_state_residence: false,
            partitioned_regions: false,
        })
    }

    /// Explicit Host selection; ordinary profiles continue to refuse State.
    pub const fn with_state_storage(
        mut self,
        instances: u16,
        bytes_per_value: u32,
    ) -> Result<Self, KernelStorageProfileError> {
        if instances == 0 || bytes_per_value == 0 {
            return Err(KernelStorageProfileError::ZeroStateStorage);
        }
        self.state_storage = Some((instances, bytes_per_value));
        Ok(self)
    }

    /// Selected only by Hosts that consume and validate owned retired cells
    /// against every retained State obligation before starting execution.
    pub const fn with_owned_state_continuity(mut self) -> Self {
        self.owned_state_continuity = true;
        self
    }

    /// Select only when the Host independently retains a Body-lived State
    /// residence. This admits no retired-cell transfer or Wake/Boot residence.
    pub const fn with_body_state_residence(mut self) -> Self {
        self.body_state_residence = true;
        self
    }

    /// The Host owns separate volatile residences for a Wake and a Boot.
    pub const fn with_wake_boot_state_residence(mut self) -> Self {
        self.wake_boot_state_residence = true;
        self
    }

    pub const fn supports_wake_boot_state_residence(self) -> bool {
        self.wake_boot_state_residence
    }

    pub const fn supports_body_state_residence(self) -> bool {
        self.body_state_residence
    }

    pub const fn supports_owned_state_continuity(self) -> bool {
        self.owned_state_continuity
    }

    pub const fn state_storage(self) -> Option<(u16, u32)> {
        self.state_storage
    }

    /// Only the explicit region-preparation entrance may opt in. Existing
    /// target installers must not silently execute partitioned metadata.
    pub(crate) const fn with_partitioned_regions(mut self) -> Self {
        self.partitioned_regions = true;
        self
    }

    pub(crate) const fn supports_partitioned_regions(self) -> bool {
        self.partitioned_regions
    }

    pub const fn maximum_ports_per_node(self) -> usize {
        self.maximum_ports_per_node
    }
}

pub const FIXED_KERNEL_STORAGE_PROFILE: KernelStorageProfile = KernelStorageProfile {
    maximum_ports_per_node: FIXED_KERNEL_STORAGE_PORTS_PER_NODE,
    state_storage: None,
    owned_state_continuity: false,
    body_state_residence: false,
    wake_boot_state_residence: false,
    partitioned_regions: false,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_are_finite_and_cannot_outgrow_fixed_backing() {
        assert_eq!(
            KernelStorageProfile::new(0),
            Err(KernelStorageProfileError::ZeroPortsPerNode)
        );
        assert_eq!(
            KernelStorageProfile::new(FIXED_KERNEL_STORAGE_PORTS_PER_NODE + 1),
            Err(KernelStorageProfileError::ExceedsFixedStorage {
                requested: FIXED_KERNEL_STORAGE_PORTS_PER_NODE + 1,
                available: FIXED_KERNEL_STORAGE_PORTS_PER_NODE,
            })
        );
        assert_eq!(
            KernelStorageProfile::new(1)
                .unwrap()
                .maximum_ports_per_node(),
            1
        );
    }
}
