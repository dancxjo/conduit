//! Invocation-local test observation of actual typed decoding, never RTC cost.
extern crate std;
use core::cell::Cell;
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Work {
    pub text_bytes: u64,
    pub named_identifiers: u64,
}
std::thread_local! {
    static WORK: Cell<Work> = const { Cell::new(Work { text_bytes: 0, named_identifiers: 0 }) };
}
pub(super) fn text(bytes: u64) {
    WORK.with(|work| {
        let mut next = work.get();
        next.text_bytes = next.text_bytes.saturating_add(bytes);
        work.set(next);
    });
}
pub(super) fn identifier() {
    WORK.with(|work| {
        let mut next = work.get();
        next.named_identifiers = next.named_identifiers.saturating_add(1);
        work.set(next);
    });
}
pub(crate) fn reset() {
    WORK.with(|work| work.set(Work::default()));
}
pub(crate) fn read() -> Work {
    WORK.with(Cell::get)
}
