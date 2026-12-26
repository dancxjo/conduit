//! Actual installed catalogue preparation, separately from the matched
//! whole-workset ABI. A cold sample contains actual newly initialized common
//! retained owners; a later warm sample excludes existing allocations.
//! Neither sample proves the physical Host backing or total WASM heap.
use super::*;
use crate::owner_face_mask::full_profile_pool::allocation_probe::{
    live_requested_bytes, measure_reviewed_workset,
};
use std::hint::black_box;

type SelectedCensus = ((usize, usize), usize, usize, usize);

fn observe_selected(face: FaceProfile) -> SelectedCensus {
    measure_reviewed_workset(|| {
        let pair = black_box(catalogs_for_face(face).unwrap());
        assert!(pair.0.signature("scalar/literal").is_some());
        assert!(pair
            .1
            .get(&conduit_core::kind_id("scalar/literal"))
            .is_some());
        let held_with_selected = live_requested_bytes();
        drop(pair);
        (held_with_selected, live_requested_bytes())
    })
}

#[test]
#[ignore = "opt-in cold catalogue diagnostic (#6341): fixed census exhausted at >=57,980,289 requested bytes before complete cold measurement"]
fn actual_installed_profile_cold_requested_census() {
    std::thread::spawn(|| {
        // Fresh native thread: COMMON_CATALOGS starts uninitialized. This is
        // the normal installed path, not a benchmark of a mock catalogue.
        let ((selected, retained), peak, calls, pointers) =
            observe_selected(FaceProfile::Annotation);
        assert!(peak >= selected && selected >= retained);
        eprintln!("PROFILE_CATALOG_COLD requested_peak={peak} held_with_selected={selected} retained_after_selected_drop={retained} allocation_calls={calls} peak_pointers={pointers}");
    }).join().unwrap();
}

#[test]
fn actual_installed_profile_warm_extensions_requested_census() {
    std::thread::spawn(|| {
        // Explicitly warm the existing installed common owner outside this
        // sample. Cold preparation has its own unresolved diagnostic above.
        drop(catalogs_for_face(FaceProfile::Annotation).unwrap());
        for (label, face) in [("annotation", FaceProfile::Annotation), ("quantity", FaceProfile::Quantity)] {
            let ((selected, retained), peak, calls, pointers) = observe_selected(face);
            assert!(peak >= selected && selected >= retained);
            eprintln!("PROFILE_CATALOG_WARM face={label} requested_peak={peak} held_with_selected={selected} retained_after_selected_drop={retained} allocation_calls={calls} peak_pointers={pointers}");

            // The ordinary full installed profile already exists. Its exact
            // independent Clone must preserve value/Fore semantics. Mark the
            // returned value opaque so optimizing test modes do not elide it.
            let (_, profile) = catalogs_for_face(face).unwrap();
            let ((held, released), peak, calls, pointers) = measure_reviewed_workset(|| {
                let clone = black_box(profile.clone());
                assert_eq!(clone, profile);
                assert_eq!(clone.get(&conduit_core::kind_id("scalar/literal")), profile.get(&conduit_core::kind_id("scalar/literal")));
                let held = live_requested_bytes();
                drop(clone);
                (held, live_requested_bytes())
            });
            assert!(peak >= held);
            assert_eq!(released, 0);
            eprintln!("PROFILE_CATALOG_CLONE face={label} requested_peak={peak} held={held} released={released} allocation_calls={calls} peak_pointers={pointers}");
        }
    }).join().unwrap();
}
