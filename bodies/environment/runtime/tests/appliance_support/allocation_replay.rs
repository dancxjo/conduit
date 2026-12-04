//! Diagnostic replay of a closed requested-layout trace into the target allocator.
//! Trace/bookkeeping/System arena preparation is outside measurement. Host ABI
//! layouts do not establish Cortex layout, stack, DMA or physical fit.
use super::allocation_sizes::Event;
use linked_list_allocator::Heap;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    ptr::NonNull,
};
#[derive(Debug)]
pub enum ReplayRefusal {
    Arena,
    InvalidEvent {
        event: usize,
    },
    Capacity {
        event: usize,
        layout: Layout,
        used: usize,
    },
}
impl core::fmt::Display for ReplayRefusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Arena => f.write_str("arena allocation failed"),
            Self::InvalidEvent { event } => write!(f, "invalid ownership event {event}"),
            Self::Capacity {
                event,
                layout,
                used,
            } => write!(
                f,
                "capacity at event {event}: {layout:?}, {used} bytes used"
            ),
        }
    }
}
#[derive(Debug)]
pub struct ReplayStats {
    pub peak_used: usize,
    pub final_used: usize,
    pub events: usize,
}
struct Arena {
    pointer: NonNull<u8>,
    layout: Layout,
}
impl Drop for Arena {
    fn drop(&mut self) {
        unsafe { System.dealloc(self.pointer.as_ptr(), self.layout) };
    }
}
struct Live {
    original: usize,
    simulated: NonNull<u8>,
    layout: Layout,
}
pub fn replay(events: &[Event], capacity: usize) -> Result<ReplayStats, ReplayRefusal> {
    if capacity == 0 {
        return Err(ReplayRefusal::Arena);
    }
    let layout = Layout::from_size_align(capacity, 4096).map_err(|_| ReplayRefusal::Arena)?;
    let pointer = NonNull::new(unsafe { System.alloc(layout) }).ok_or(ReplayRefusal::Arena)?;
    let arena = Arena { pointer, layout };
    let mut heap = Heap::empty();
    // SAFETY: unique writable System allocation, retained until after heap and
    // simulated owners drop. Original pointer integers are never dereferenced.
    unsafe { heap.init(arena.pointer.as_ptr(), capacity) };
    let mut live: Vec<Live> = Vec::new();
    let mut peak = 0;
    for (index, event) in events.iter().enumerate() {
        let invalid = || ReplayRefusal::InvalidEvent { event: index };
        match *event {
            Event::Alloc { pointer, layout } => {
                if pointer == 0 || live.iter().any(|item| item.original == pointer) {
                    return Err(invalid());
                }
                let simulated =
                    heap.allocate_first_fit(layout)
                        .map_err(|_| ReplayRefusal::Capacity {
                            event: index,
                            layout,
                            used: heap.used(),
                        })?;
                live.push(Live {
                    original: pointer,
                    simulated,
                    layout,
                });
                peak = peak.max(heap.used());
            }
            Event::Dealloc { pointer, layout } => {
                let slot = live
                    .iter()
                    .position(|item| item.original == pointer)
                    .ok_or_else(invalid)?;
                if live[slot].layout != layout {
                    return Err(invalid());
                }
                let item = live.swap_remove(slot);
                unsafe { heap.deallocate(item.simulated, item.layout) };
            }
            Event::Realloc {
                pointer,
                next,
                layout,
                size,
            } => {
                let slot = live
                    .iter()
                    .position(|item| item.original == pointer)
                    .ok_or_else(invalid)?;
                if next == 0
                    || live[slot].layout != layout
                    || live
                        .iter()
                        .enumerate()
                        .any(|(i, item)| i != slot && item.original == next)
                {
                    return Err(invalid());
                }
                let replacement =
                    Layout::from_size_align(size, layout.align()).map_err(|_| invalid())?;
                // ProbeHeap uses GlobalAlloc's default realloc: allocate first,
                // preserve the old block through the copy, then free it.
                let simulated =
                    heap.allocate_first_fit(replacement)
                        .map_err(|_| ReplayRefusal::Capacity {
                            event: index,
                            layout: replacement,
                            used: heap.used(),
                        })?;
                peak = peak.max(heap.used());
                let old = live.swap_remove(slot);
                unsafe { heap.deallocate(old.simulated, old.layout) };
                live.push(Live {
                    original: next,
                    simulated,
                    layout: replacement,
                });
            }
        }
    }
    let result = ReplayStats {
        peak_used: peak,
        final_used: heap.used(),
        events: events.len(),
    };
    // Remaining owners describe actual retention at measurement end. Heap has
    // no destructor that accesses the arena, and no simulated pointer escapes.
    drop(live);
    drop(arena);
    Ok(result)
}

#[test]
fn replay_preserves_default_realloc_overlap_even_for_same_original_pointer() {
    let old = Layout::from_size_align(80, 8).unwrap();
    let new = Layout::from_size_align(96, 8).unwrap();
    let events = [
        Event::Alloc {
            pointer: 16,
            layout: old,
        },
        Event::Realloc {
            pointer: 16,
            next: 16,
            layout: old,
            size: 96,
        },
        Event::Dealloc {
            pointer: 16,
            layout: new,
        },
    ];
    let result = replay(&events, 4096).unwrap();
    assert!(result.peak_used >= 176);
    assert_eq!(result.final_used, 0);
    assert_eq!(result.events, 3);
    assert!(matches!(
        replay(&events, 128),
        Err(ReplayRefusal::Capacity { event: 1, .. })
    ));
}
#[test]
fn replay_refuses_unknown_free_wrong_layout_and_duplicate_ownership() {
    let layout = Layout::new::<u64>();
    assert!(matches!(
        replay(
            &[Event::Dealloc {
                pointer: 16,
                layout
            }],
            4096
        ),
        Err(ReplayRefusal::InvalidEvent { event: 0 })
    ));
    for tail in [
        Event::Alloc {
            pointer: 16,
            layout,
        },
        Event::Dealloc {
            pointer: 16,
            layout: Layout::new::<u32>(),
        },
    ] {
        assert!(matches!(
            replay(
                &[
                    Event::Alloc {
                        pointer: 16,
                        layout
                    },
                    tail
                ],
                4096
            ),
            Err(ReplayRefusal::InvalidEvent { event: 1 })
        ));
    }
}
