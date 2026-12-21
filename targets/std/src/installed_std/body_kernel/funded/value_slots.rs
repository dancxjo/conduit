//! Preflight the same finite slot sizes that the hosted best-fit store receives.
use super::{HostedValueStore, MAX_NODES, MAX_QUEUE_SLOTS};

// At most one group per selected node and one per input Fore with queue slots.
pub(super) struct ValueSlots {
    groups: [(u16, u32); MAX_NODES + MAX_QUEUE_SLOTS],
    used: usize,
}

impl ValueSlots {
    pub(super) fn new() -> Self {
        Self {
            groups: [(0, 0); MAX_NODES + MAX_QUEUE_SLOTS],
            used: 0,
        }
    }

    pub(super) fn add(&mut self, count: u16, width: u32) -> Result<(), String> {
        if count == 0 {
            return Ok(());
        }
        let slot = self
            .groups
            .get_mut(self.used)
            .ok_or("too many funded value groups")?;
        *slot = (count, width);
        self.used += 1;
        Ok(())
    }

    pub(super) fn capacities(&self) -> impl Iterator<Item = u32> + '_ {
        self.groups[..self.used]
            .iter()
            .flat_map(|&(count, width)| (0..count).map(move |_| width))
            .chain((self.used == 0).then_some(1))
    }

    pub(super) fn backing_bytes(&self) -> Result<usize, String> {
        HostedValueStore::canonical_storage_bytes(self.capacities())
            .map_err(|_| "Tick value storage footprint is invalid".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_stream_and_face_fit_the_exact_precharged_store() {
        let mut slots = ValueSlots::new();
        slots.add(4096, 5120).unwrap();
        slots.add(1, 131072).unwrap();
        slots.add(0, 262144).unwrap();
        let backing = slots.backing_bytes().unwrap();
        assert!(backing < 24 * 1024 * 1024);
        let capacities: Vec<_> = slots.capacities().collect();
        assert_eq!(capacities.len(), 4097);
        assert_eq!(capacities.iter().filter(|&&n| n == 131072).count(), 1);
        assert!(
            HostedValueStore::try_new_with_slot_capacities(&capacities, 131072, backing - 1)
                .is_err()
        );
        HostedValueStore::try_new_with_slot_capacities(&capacities, 131072, backing).unwrap();
    }

    #[test]
    fn empty_layout_has_one_minimal_slot_and_invalid_width_is_refused() {
        let mut slots = ValueSlots::new();
        assert!(slots.capacities().eq([1]));
        slots.add(1, 0).unwrap();
        assert!(slots.backing_bytes().is_err());
    }
}
