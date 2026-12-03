#![no_std]
//! A prepared semantic Face and its bounded HTTP Mask; no second sampler.
extern crate alloc;
#[cfg(test)]
use conduit_environment_face::PreparedObservationFace;
#[cfg(test)]
use conduit_face::FaceBasis;
use core::cell::Cell;
use critical_section::Mutex;
pub mod exchange;
mod mask;
mod publication;
pub use mask::{face_response, HttpShowTime, PreparedHttpShow};
pub use publication::{HttpPublication, HttpPublicationRefusal};
pub mod show_mailbox;
/// Static inert Show storage; the producer handle remains with the actual kernel.
pub static HTTP_SHOW: show_mailbox::HttpShowMailbox = show_mailbox::HttpShowMailbox::new();
static AP_READY: Mutex<Cell<bool>> = Mutex::new(Cell::new(false));
pub fn set_ap_ready() {
    critical_section::with(|cs| AP_READY.borrow(cs).set(true));
}
pub fn set_ap_unavailable() {
    critical_section::with(|cs| AP_READY.borrow(cs).set(false));
}
pub fn ap_ready() -> bool {
    critical_section::with(|cs| AP_READY.borrow(cs).get())
}
/// Reading never mutates the Face, its clock or its lease. Absence/expiry is
/// distinct from a custody refusal, which the network caller must retire on.
pub fn response(
    now: u64,
    json: bool,
) -> Result<Option<heapless::String<2048>>, show_mailbox::HttpShowRefusal> {
    HTTP_SHOW.response(ap_ready(), now, json)
}
pub fn unavailable_response() -> heapless::String<2048> {
    heapless::String::try_from(
        "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
    )
    .expect("fixed bounded response")
}

#[cfg(test)]
#[macro_use]
extern crate std;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod publication_tests;
