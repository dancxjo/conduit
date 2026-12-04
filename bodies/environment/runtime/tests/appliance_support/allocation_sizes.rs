//! Opt-in request-size diagnostics layered over the existing test allocator.
//! Fixed TLS requested-byte accounting; no backtraces or allocator/RSS claim.
use super::allocation_probe;
use std::{
    alloc::{GlobalAlloc, Layout},
    cell::{Cell, RefCell},
};
pub const EVENT_CAPACITY: usize = 16_384;
#[derive(Clone, Copy, Debug)]
pub enum Event {
    Alloc {
        pointer: usize,
        layout: Layout,
    },
    Dealloc {
        pointer: usize,
        layout: Layout,
    },
    Realloc {
        pointer: usize,
        next: usize,
        layout: Layout,
        size: usize,
    },
}
const EMPTY_EVENT: Event = Event::Alloc {
    pointer: 0,
    layout: Layout::new::<u8>(),
};
struct Events {
    entries: [Event; EVENT_CAPACITY],
    length: usize,
    overflow: bool,
}
std::thread_local! {
    static EVENTS: RefCell<Events> = const { RefCell::new(Events { entries: [EMPTY_EVENT; EVENT_CAPACITY], length: 0, overflow: false }) };
}
#[derive(Debug)]
pub enum TraceRefusal {
    Active,
    Overflow,
    UntrackedRemoval,
}
/// Copy only after finish, outside all measured allocation. Trace storage is
/// fixed TLS; this owned diagnostic Vec and replay bookkeeping are excluded.
pub fn take_events() -> Result<Vec<Event>, TraceRefusal> {
    if ACTIVE.with(Cell::get) {
        return Err(TraceRefusal::Active);
    }
    if SIZES.with(Cell::get).untracked_removed_bytes != 0 {
        return Err(TraceRefusal::UntrackedRemoval);
    }
    EVENTS.with(|events| {
        let events = events.borrow();
        if events.overflow {
            return Err(TraceRefusal::Overflow);
        }
        Ok(events.entries[..events.length].to_vec())
    })
}
fn event(value: Event) {
    let _ = ACTIVE.try_with(|active| {
        if !active.get() {
            return;
        }
        let _ = EVENTS.try_with(|events| {
            let mut events = events.borrow_mut();
            let index = events.length;
            if index == EVENT_CAPACITY {
                events.overflow = true;
            } else {
                events.entries[index] = value;
                events.length += 1;
            }
        });
    });
}
#[derive(Clone, Copy, Debug)]
pub struct Stats {
    pub live_bytes: usize,
    pub peak_bytes: usize,
    /// Nonzero means a pre-scope owner was freed: this scope is not closed.
    pub untracked_removed_bytes: usize,
}
impl Stats {
    const fn empty() -> Self {
        Self {
            live_bytes: 0,
            peak_bytes: 0,
            untracked_removed_bytes: 0,
        }
    }
}
std::thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static SIZES: Cell<Stats> = const { Cell::new(Stats::empty()) };
}
/// Start one explicit same-thread measurement; nesting is refused rather than
/// silently replacing another diagnostic scope.
pub fn start() {
    ACTIVE.with(|active| {
        assert!(!active.get(), "allocation-size diagnostic already active");
        SIZES.with(|stats| stats.set(Stats::empty()));
        EVENTS.with(|events| {
            let mut events = events.borrow_mut();
            events.length = 0;
            events.overflow = false;
        });
        active.set(true);
    });
}
/// Disable before returning/formatting the copy. Counts include attempted large
/// allocation/reallocation requests, including underlying-probe refusals.
pub fn finish() -> Stats {
    ACTIVE.with(|active| {
        assert!(
            active.replace(false),
            "allocation-size diagnostic not active"
        );
    });
    SIZES.with(Cell::get)
}
/// Whole-owner scopes must start before allocation and finish after their last
/// measured transition. Realloc replaces requested capacity atomically here;
/// allocator-internal old/new overlap is outside this requested-storage model.
fn update_live(added: usize, removed: usize) {
    let _ = ACTIVE.try_with(|active| {
        if !active.get() {
            return;
        }
        let _ = SIZES.try_with(|cell| {
            let mut stats = cell.get();
            stats.untracked_removed_bytes = stats
                .untracked_removed_bytes
                .saturating_add(removed.saturating_sub(stats.live_bytes));
            stats.live_bytes = stats
                .live_bytes
                .saturating_sub(removed)
                .saturating_add(added);
            if stats.live_bytes > stats.peak_bytes {
                stats.peak_bytes = stats.live_bytes;
            }
            cell.set(stats);
        });
    });
}
pub struct Allocator;
// SAFETY: every operation delegates unchanged pointer/layout arguments to the
// original GlobalAlloc implementation; diagnostics use fixed nonallocating TLS.
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { allocation_probe::Allocator.alloc(layout) };
        if !pointer.is_null() {
            update_live(layout.size(), 0);
            event(Event::Alloc {
                pointer: pointer as usize,
                layout,
            });
        }
        pointer
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { allocation_probe::Allocator.alloc_zeroed(layout) };
        if !pointer.is_null() {
            update_live(layout.size(), 0);
            event(Event::Alloc {
                pointer: pointer as usize,
                layout,
            });
        }
        pointer
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { allocation_probe::Allocator.dealloc(pointer, layout) };
        update_live(0, layout.size());
        event(Event::Dealloc {
            pointer: pointer as usize,
            layout,
        });
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let next = unsafe { allocation_probe::Allocator.realloc(pointer, layout, size) };
        if !next.is_null() {
            update_live(size, layout.size());
            event(Event::Realloc {
                pointer: pointer as usize,
                next: next as usize,
                layout,
                size,
            });
        }
        next
    }
}
