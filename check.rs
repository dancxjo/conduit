extern crate self as conduit_ai;
pub const GENERATED_TEXT_CHUNK_VALUE_KIND: &str = "fixture";
use conduit_core::{bind_active_play, ActivePlayIdentity};
use std::{cell::RefCell, time::Duration};
thread_local! {
    static RELEASED: RefCell<Vec<ActivePlayIdentity>> = const { RefCell::new(Vec::new()) };
}
mod durable_host_control {
    use std::path::Path;
    pub(crate) struct Exchange {
        pub responses: Vec<Vec<u8>>,
        pub active: bool,
    }
    pub(crate) fn release_remote(_: &Path, id: &conduit_core::ActivePlayIdentity) -> Result<(), String> {
        crate::RELEASED.with(|releases| releases.borrow_mut().push(id.clone()));
        Ok(())
    }
    pub(crate) fn poll_pool_stream(_: &Path, _: &str) -> Result<Exchange, String> {
        panic!("a non-streaming member must not poll a stream");
    }
}
struct JoinedIngress;
trait RendezvousLine {
    fn poll_receive(&mut self, _: Duration) -> Result<Option<Vec<u8>>, String> {
        panic!("a non-streaming member must not poll the Line");
    }
    fn send(&mut self, _: &[u8]) -> Result<(), String> { unreachable!() }
    fn supports_interruptible_exchange(&self) -> bool { false }
}
struct Disconnected;
impl RendezvousLine for Disconnected {}
fn receive_joined(_: &mut impl RendezvousLine) -> Result<JoinedIngress, String> { Err("disconnected".into()) }
fn decode_joined(_: Vec<u8>) -> Result<JoinedIngress, String> { unreachable!() }
#[cfg(baseline)]
#[path = "baseline.rs"]
mod joined_pool_stream;
#[cfg(not(baseline))]
#[path = "candidate.rs"]
mod joined_pool_stream;
#[test]
fn disconnect_releases_the_exact_pooled_play_without_polling_a_single_result() {
    let id = bind_active_play(&"fixture/plan".into(), &"fixture/host".into(), &"fixture/boot".into(), 1);
    let mut joined = joined_pool_stream::JoinedPoolStream::new(std::path::Path::new("fixture"));
    joined.prepared(false, &id);
    joined.exchanged();
    assert!(joined.receive(&mut Disconnected).is_err());
    drop(joined);
    RELEASED.with(|releases| assert_eq!(&*releases.borrow(), &[id]));
}
#[test]
fn explicit_release_clears_disconnect_custody() {
    let id = bind_active_play(&"fixture/plan".into(), &"fixture/host".into(), &"fixture/boot".into(), 2);
    for streamed in [false, true] {
        let mut joined = joined_pool_stream::JoinedPoolStream::new(std::path::Path::new("fixture"));
        joined.prepared(streamed, &id);
        joined.released();
    }
    RELEASED.with(|releases| assert!(releases.borrow().is_empty()));
}
