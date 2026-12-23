// A ResourceReadLease is a private, process-local value. Reconstructing even
// the very same admitted binding must not resurrect an earlier provider's
// readers. Allocate once at preparation, never on the Play path.
use super::ResourcePublicationRefusal;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_PROVIDER: AtomicU64 = AtomicU64::new(1);

pub(super) fn issue() -> Result<u64, ResourcePublicationRefusal> {
    issue_from(&NEXT_PROVIDER)
}

fn issue_from(counter: &AtomicU64) -> Result<u64, ResourcePublicationRefusal> {
    // Only uniqueness is shared. No provider data is published via this counter.
    counter
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| ResourcePublicationRefusal::LeaseExhausted)
}

#[test]
fn last_provider_scope_is_issued_once_and_exhaustion_is_permanent() {
    let counter = AtomicU64::new(u64::MAX - 1);
    assert_eq!(issue_from(&counter), Ok(u64::MAX - 1));
    for _ in 0..2 {
        assert_eq!(
            issue_from(&counter),
            Err(ResourcePublicationRefusal::LeaseExhausted)
        );
    }
}
