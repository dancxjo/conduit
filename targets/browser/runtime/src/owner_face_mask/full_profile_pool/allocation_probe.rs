//! Test-only per-thread requested-byte census. Finite bookkeeping is excluded
//! from measurements; this observes the ordinary System allocator, not a pool.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::RefCell;
// The ordinary catalog planner transiently owns more than 8192 allocations.
// Allocate this finite table before observation. Keeping its 1MiB inline in
// native TLS consumes most of an unrelated test thread's normal stack mapping.
const SLOTS: usize = 65_536;
// The actual complete mixed-profile greenhouse stage exhausted all 65,536
// entries with no duplicate/counter failure. 262,144 is the smallest
// power of two allowing that demonstrated lower bound (65,537 pointers) at
// below 50% load. On native64 this is 4MiB diagnostic backing, allocated
// BEFORE observation; it is not a product allocation, grant or profile.
// Keep the existing Full Mask default census independently unchanged.
const REVIEWED_WORKSET_SLOTS: usize = 262_144;
#[derive(Clone, Copy)]
struct Entry {
    address: usize,
    bytes: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    Full,
    DuplicateLive,
    LiveExtentOverflow,
    AllocationCountOverflow,
}
/// Diagnostic scope only. The recorded maxima are absolute live requested
/// extents of ONE continuous census, not separate peaks to add/subtract.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum WorksetPhase {
    Boundary,
    BasisEdit,
    OldInventory,
    CandidateInventory,
    HostOffers,
    PlotCatalog,
    PlotExpansion,
    PlotPlanning,
    MaskPlanning,
    BodySeal,
    RetainedExtent,
    Summary,
}

impl WorksetPhase {
    const ALL: [Self; 12] = [
        Self::Boundary,
        Self::BasisEdit,
        Self::OldInventory,
        Self::CandidateInventory,
        Self::HostOffers,
        Self::PlotCatalog,
        Self::PlotExpansion,
        Self::PlotPlanning,
        Self::MaskPlanning,
        Self::BodySeal,
        Self::RetainedExtent,
        Self::Summary,
    ];
}

#[derive(Clone, Copy, Default)]
struct PhaseExtent {
    entries: usize,
    allocations: usize,
    largest_live: usize,
    largest_occupied: usize,
}

struct Probe {
    active: bool,
    entries: Vec<Entry>,
    live: usize,
    peak: usize,
    allocations: usize,
    occupied: usize,
    peak_occupied: usize,
    failure: Option<Failure>,
    phase: WorksetPhase,
    peak_phase: WorksetPhase,
    phase_extents: [PhaseExtent; WorksetPhase::ALL.len()],
}
impl Probe {
    const fn new() -> Self {
        Self {
            active: false,
            entries: Vec::new(),
            live: 0,
            peak: 0,
            allocations: 0,
            occupied: 0,
            peak_occupied: 0,
            failure: None,
            phase: WorksetPhase::Boundary,
            peak_phase: WorksetPhase::Boundary,
            phase_extents: [PhaseExtent {
                entries: 0,
                allocations: 0,
                largest_live: 0,
                largest_occupied: 0,
            }; WorksetPhase::ALL.len()],
        }
    }
    // Mix pointer bits before mapping to the fixed power-of-two table.
    // A linear allocator's aligned addresses otherwise form long clusters.
    fn bucket(&self, address: usize) -> usize {
        let mut x = address as u64;
        x ^= x >> 30;
        x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x ^= x >> 27;
        x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^= x >> 31;
        x as usize & (self.entries.len() - 1)
    }

    fn insert(&mut self, address: usize, bytes: usize) {
        if address == 0 || self.failure.is_some() {
            return;
        }
        let mask = self.entries.len() - 1;
        let start = self.bucket(address);
        for offset in 0..self.entries.len() {
            let e = &mut self.entries[(start + offset) & mask];
            if e.address == address {
                // Duplicate live allocation would invalidate the census.
                self.failure = Some(Failure::DuplicateLive);
                return;
            }
            if e.address == 0 {
                let Some(live) = self.live.checked_add(bytes) else {
                    self.failure = Some(Failure::LiveExtentOverflow);
                    return;
                };
                let Some(allocations) = self.allocations.checked_add(1) else {
                    self.failure = Some(Failure::AllocationCountOverflow);
                    return;
                };
                *e = Entry { address, bytes };
                self.live = live;
                if self.live > self.peak {
                    self.peak = self.live;
                    self.peak_phase = self.phase;
                }
                self.allocations = allocations;
                self.occupied += 1;
                self.peak_occupied = self.peak_occupied.max(self.occupied);
                let extent = &mut self.phase_extents[self.phase as usize];
                extent.allocations += 1;
                self.observe_phase_extent();
                return;
            }
        }
        self.failure = Some(Failure::Full);
    }

    fn observe_phase_extent(&mut self) {
        let extent = &mut self.phase_extents[self.phase as usize];
        extent.largest_live = extent.largest_live.max(self.live);
        extent.largest_occupied = extent.largest_occupied.max(self.occupied);
    }

    fn enter_phase(&mut self, phase: WorksetPhase) -> WorksetPhase {
        let previous = self.phase;
        self.phase = phase;
        self.phase_extents[phase as usize].entries += 1;
        self.observe_phase_extent();
        previous
    }

    fn require_valid(&self) {
        if let Some(failure) = self.failure {
            // After the first failure the probe freezes its last known
            // accounting. The occupied count is allocation-free and is
            // diagnostic only; these bytes are not a valid full-stage peak.
            let occupied = self.entries.iter().filter(|e| e.address != 0).count();
            panic!(
                "allocation census invalid: {failure:?}; table slots={} occupied={occupied}; last valid live={} peak={} calls={}",
                self.entries.len(), self.live, self.peak, self.allocations
            );
        }
    }

    fn remove(&mut self, address: usize) {
        if address == 0 || self.failure.is_some() {
            return;
        }
        let mask = self.entries.len() - 1;
        let start = self.bucket(address);
        for offset in 0..self.entries.len() {
            let index = (start + offset) & mask;
            let e = self.entries[index];
            if e.address == 0 {
                return; // Preexisting/untracked allocation.
            }
            if e.address == address {
                self.live -= e.bytes;
                self.occupied -= 1;
                self.remove_at(index);
                return;
            }
        }
    }

    /// Backward-shift deletion preserves every surviving probe chain. Unlike
    /// tombstones, retired addresses can never make every future miss scan the
    /// full table. No allocation or table growth occurs during observation.
    fn remove_at(&mut self, mut hole: usize) {
        let mask = self.entries.len() - 1;
        let empty = Entry {
            address: 0,
            bytes: 0,
        };
        self.entries[hole] = empty;
        let mut scan = (hole + 1) & mask;
        for _ in 0..self.entries.len() - 1 {
            let entry = self.entries[scan];
            if entry.address == 0 {
                break;
            }
            let home = self.bucket(entry.address);
            // Move only if the hole is earlier in the entry's own circular
            // probe sequence than its current occupied slot.
            if (hole.wrapping_sub(home) & mask) < (scan.wrapping_sub(home) & mask) {
                self.entries[hole] = entry;
                self.entries[scan] = empty;
                hole = scan;
            }
            scan = (scan + 1) & mask;
        }
    }
}
thread_local! {static PROBE:RefCell<Probe>=const{RefCell::new(Probe::new())};}
fn record(f: impl FnOnce(&mut Probe)) {
    let _ = PROBE.try_with(|p| {
        if let Ok(mut p) = p.try_borrow_mut() {
            if p.active {
                f(&mut p);
            }
        }
    });
}
/// Stack-scoped phase markers never allocate, retain a Source, change
/// the observed allocator, or reset a census. No action outside a census.
pub(crate) struct PhaseGuard(Option<WorksetPhase>);
pub(crate) fn workset_phase(phase: WorksetPhase) -> PhaseGuard {
    let mut previous = None;
    record(|probe| previous = Some(probe.enter_phase(phase)));
    PhaseGuard(previous)
}
impl Drop for PhaseGuard {
    fn drop(&mut self) {
        if let Some(previous) = self.0 {
            record(|probe| {
                probe.enter_phase(previous);
            });
        }
    }
}

/// Print after measurement has stopped: observer formatting itself is not
/// counted. Peak is the actual phase that first achieved the aggregate peak.
pub(crate) fn report_workset_phases(label: &str) {
    let (peak, phase, extents) = PROBE.with(|probe| {
        let probe = probe.borrow();
        assert!(!probe.active);
        probe.require_valid();
        assert_eq!(
            probe
                .phase_extents
                .iter()
                .map(|entry| entry.largest_live)
                .max(),
            Some(probe.peak)
        );
        assert_eq!(
            probe
                .phase_extents
                .iter()
                .map(|entry| entry.allocations)
                .sum::<usize>(),
            probe.allocations
        );
        (probe.peak, probe.peak_phase, probe.phase_extents)
    });
    eprintln!("WORKSET_PHASE_CENSUS {label} aggregate_peak={peak} peak_phase={phase:?}");
    for (phase, entry) in WorksetPhase::ALL.into_iter().zip(extents) {
        eprintln!("WORKSET_PHASE {phase:?} entries={} allocation_calls={} max_live_bytes={} max_live_pointers={}",entry.entries,entry.allocations,entry.largest_live,entry.largest_occupied);
    }
}

struct Observed;
#[global_allocator]
static ALLOCATOR: Observed = Observed;
// SAFETY: every operation is forwarded unchanged to System. Bookkeeping only
// observes successful pointers and never dereferences or frees those pointers.
unsafe impl GlobalAlloc for Observed {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller supplies the allocator's valid Layout.
        let p = unsafe { System.alloc(layout) };
        record(|s| s.insert(p as usize, layout.size()));
        p
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller supplies the allocator's valid Layout.
        let p = unsafe { System.alloc_zeroed(layout) };
        record(|s| s.insert(p as usize, layout.size()));
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        record(|s| s.remove(p as usize));
        // SAFETY: the pointer and Layout are forwarded from the caller.
        unsafe { System.dealloc(p, layout) }
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the allocation and new extent are forwarded unchanged.
        let next = unsafe { System.realloc(p, layout, new_size) };
        if !next.is_null() {
            record(|s| {
                s.remove(p as usize);
                s.insert(next as usize, new_size);
            });
        }
        next
    }
}
pub(crate) fn measure<T>(f: impl FnOnce() -> T) -> (T, usize, usize) {
    let (result, peak, allocations, _) = measure_bounded(SLOTS, f);
    (result, peak, allocations)
}

pub(crate) fn measure_reviewed_workset<T>(f: impl FnOnce() -> T) -> (T, usize, usize, usize) {
    measure_bounded(REVIEWED_WORKSET_SLOTS, f)
}

fn measure_bounded<T>(slots: usize, f: impl FnOnce() -> T) -> (T, usize, usize, usize) {
    PROBE.with(|p| {
        let mut p = p.borrow_mut();
        assert!(!p.active);
        p.entries.resize(
            slots,
            Entry {
                address: 0,
                bytes: 0,
            },
        );
        p.entries.fill(Entry {
            address: 0,
            bytes: 0,
        });
        p.live = 0;
        p.peak = 0;
        p.allocations = 0;
        p.occupied = 0;
        p.peak_occupied = 0;
        p.failure = None;
        p.phase = WorksetPhase::Boundary;
        p.peak_phase = WorksetPhase::Boundary;
        p.phase_extents.fill(PhaseExtent::default());
        p.active = true;
    });
    let result = f();
    PROBE.with(|p| {
        let mut p = p.borrow_mut();
        p.active = false;
        p.require_valid();
        let actual = p.entries.iter().filter(|e| e.address != 0).count();
        assert_eq!(actual, p.occupied);
        assert!(p.peak_occupied >= actual && p.peak_occupied <= slots);
        (result, p.peak, p.allocations, p.peak_occupied)
    })
}

/// Successful requested bytes still live from allocations made inside the
/// current observation. Preexisting allocations and allocator metadata are
/// deliberately excluded. No allocation is performed by this checkpoint.
pub(crate) fn live_requested_bytes() -> usize {
    PROBE.with(|p| {
        let p = p.borrow();
        assert!(p.active);
        p.require_valid();
        p.live
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small_probe() -> Probe {
        let mut p = Probe::new();
        p.entries.resize(
            8,
            Entry {
                address: 0,
                bytes: 0,
            },
        );
        p
    }

    #[test]
    fn requested_census_collision_wrap_retirement_reuse_and_pressure() {
        let mut p = small_probe();
        // Independent expected ledger. Force a chain across the last/first
        // bucket, then delete its middle and first elements.
        let colliders: Vec<_> = (1..1000)
            .map(|x| x * 16)
            .filter(|a| p.bucket(*a) == 7)
            .take(9)
            .collect();
        assert_eq!(colliders.len(), 9);
        let [a, b, c, d, ..] = colliders.as_slice() else {
            unreachable!()
        };
        p.insert(*a, 11);
        p.insert(*b, 23);
        p.insert(*c, 37);
        assert_eq!((p.live, p.peak, p.allocations), (71, 71, 3));
        p.remove(*b);
        p.remove(*d); // untracked collision cannot remove another pointer
        assert_eq!(p.live, 48);
        p.remove(*a);
        assert_eq!(p.live, 37);
        p.insert(*b, 41); // reused pointer after retirement
        p.remove(*c); // still becomes findable across shifted wraparound
        p.remove(*b);
        assert_eq!((p.live, p.peak, p.allocations), (0, 78, 4));
        assert!(p.entries.iter().all(|e| e.address == 0));

        // A long deterministic mixed insertion/removal schedule checks each
        // observed live extent against an independently maintained ledger.
        let mut p = small_probe();
        let mut expected = std::collections::BTreeMap::new();
        let mut peak = 0;
        let mut calls = 0;
        for i in 0..1000 {
            let a = colliders[(i * 5 + 3) % colliders.len()];
            if let Some(_bytes) = expected.remove(&a) {
                p.remove(a);
            } else if expected.len() < 8 && i % 3 != 0 {
                let bytes = i + 1;
                expected.insert(a, bytes);
                p.insert(a, bytes);
                calls += 1;
            } else {
                p.remove(a);
            }
            let live = expected.values().sum();
            peak = peak.max(live);
            assert_eq!((p.live, p.peak, p.allocations), (live, peak, calls));
            assert_eq!(p.failure, None);
            assert_eq!(p.occupied, expected.len());
        }
        // Occupancy limit is still the original fixed table, no silent loss.
        let mut p = small_probe();
        for a in &colliders[..8] {
            p.insert(*a, 1);
        }
        p.remove(colliders[2]);
        assert_eq!(p.live, 7);
        p.insert(colliders[8], 2);
        assert_eq!(p.live, 9);
        p.insert(colliders[2], 3);
        assert_eq!(p.failure, Some(Failure::Full));
        assert_eq!((p.occupied, p.peak_occupied), (8, 8));
    }

    #[test]
    fn requested_census_diagnostic_failure_classes_freeze_first_valid_ledger() {
        let mut duplicate = small_probe();
        duplicate.insert(16, 7);
        duplicate.insert(16, 99);
        duplicate.remove(16);
        assert_eq!(duplicate.failure, Some(Failure::DuplicateLive));
        assert_eq!(
            (duplicate.live, duplicate.peak, duplicate.allocations),
            (7, 7, 1)
        );
        let mut extent = small_probe();
        extent.live = usize::MAX;
        extent.insert(16, 1);
        assert_eq!(extent.failure, Some(Failure::LiveExtentOverflow));
        assert_eq!(extent.entries.iter().filter(|e| e.address != 0).count(), 0);
        let mut count = small_probe();
        count.allocations = usize::MAX;
        count.insert(16, 1);
        assert_eq!(count.failure, Some(Failure::AllocationCountOverflow));
        assert_eq!((count.live, count.peak), (0, 0));
        let mut pressure = small_probe();
        for a in 1..=8 {
            pressure.insert(a * 16, a);
        }
        pressure.insert(9 * 16, 9);
        assert_eq!(pressure.failure, Some(Failure::Full));
        assert_eq!(
            (pressure.live, pressure.peak, pressure.allocations),
            (36, 36, 8)
        );
        assert_eq!(
            pressure.entries.iter().filter(|e| e.address != 0).count(),
            8
        );
    }

    #[test]
    fn requested_census_phases_share_one_continuous_high_water() {
        let mut p = small_probe();
        p.insert(16, 100);
        let prior = p.enter_phase(WorksetPhase::OldInventory);
        p.insert(32, 200);
        p.enter_phase(WorksetPhase::CandidateInventory);
        p.remove(16);
        p.insert(48, 150);
        p.enter_phase(prior);
        p.remove(32);
        assert_eq!(p.peak_phase, WorksetPhase::CandidateInventory);
        assert_eq!(p.peak, 350);
        assert_eq!(p.live, 150);
        assert_eq!(
            p.phase_extents[WorksetPhase::OldInventory as usize].largest_live,
            300
        );
        assert_eq!(
            p.phase_extents[WorksetPhase::CandidateInventory as usize].largest_live,
            350
        );
        assert_eq!(
            p.phase_extents[WorksetPhase::Boundary as usize].largest_live,
            350
        );
        assert_eq!(
            p.phase_extents
                .iter()
                .map(|entry| entry.allocations)
                .sum::<usize>(),
            3
        );
    }

    #[test]
    fn requested_census_actual_allocator_realloc_and_preexisting_control() {
        use std::hint::black_box;
        let small = Layout::from_size_align(32, 8).unwrap();
        let big = Layout::from_size_align(96, 8).unwrap();
        // An unused allocation can lawfully disappear in an optimized build.
        // Pass actual pointers through an opaque boundary and access distinct
        // volatile sentinel bytes, including surviving bytes after realloc
        // and one byte in the newly allocated extent. This observes actual
        // global allocator calls rather than demanding that dead allocations
        // count as if the optimizer had emitted them.
        // SAFETY: every pointer is obtained from the global allocator, accessed
        // only in its original/current layout, and freed exactly once. The
        // sentinel reads are initialized and realloc preserves the old extent.
        unsafe {
            let prior = black_box(std::alloc::alloc(small));
            assert!(!prior.is_null());
            prior.write_volatile(0x7b);
            let ((first, resized, final_live), peak, calls) = measure(|| {
                let pointer = black_box(std::alloc::alloc(small));
                assert!(!pointer.is_null());
                pointer.write_volatile(0x2a);
                pointer.add(small.size() - 1).write_volatile(0x63);
                let first = live_requested_bytes();
                assert_eq!(prior.read_volatile(), 0x7b);
                std::alloc::dealloc(prior, small);
                let pointer = black_box(std::alloc::realloc(pointer, small, big.size()));
                assert!(!pointer.is_null());
                assert_eq!(pointer.read_volatile(), 0x2a);
                assert_eq!(pointer.add(small.size() - 1).read_volatile(), 0x63);
                pointer.add(big.size() - 1).write_volatile(0xd5);
                assert_eq!(pointer.add(big.size() - 1).read_volatile(), 0xd5);
                let resized = live_requested_bytes();
                std::alloc::dealloc(pointer, big);
                (first, resized, live_requested_bytes())
            });
            assert_eq!(
                (first, resized, final_live, peak, calls),
                (32, 96, 0, 96, 2)
            );
        }
    }
}
