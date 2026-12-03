//! Sole prepared Face owner; HTTP readers receive only leased immutable Shows.
use crate::{show_mailbox::*, PreparedHttpShow};
use alloc::boxed::Box;
use conduit_environment_face::{PreparedObservationFace, PublicationRefusal};
use conduit_face::FaceBasis;

#[derive(Debug, PartialEq, Eq)]
pub enum HttpPublicationRefusal {
    Budget,
    ClockExtent,
    Face(PublicationRefusal),
    Projection(conduit_seven_segment_mask::FaceProjectionRefusal),
    Show(HttpShowRefusal),
}
/// Root retains this sole producer for the admitted kernel lifetime. Dropping
/// it withdraws the Show; an independently retained control can withdraw sooner.
pub struct HttpPublication<'a> {
    face: Box<PreparedObservationFace>,
    publisher: Option<HttpShowPublisher<'a>>,
    stale_after_ms: u64,
    until_ms: u64,
    revision: u64,
    wake_at_ms: u64,
}
impl<'a> HttpPublication<'a> {
    /// One warming Show, one per observation and at most one freshness
    /// transition per observation. `stale_after_ms` is semantic freshness;
    /// `lifetime_ms` is independent finite Root custody, never a renewal.
    /// Stale values remain visible within that custody. Expiry returns no Show,
    /// rather than pretending that unavailable custody is a stale reading.
    /// Face construction and the Box allocation precede the caller's Play seal.
    pub fn prepare(
        basis: FaceBasis,
        maximum_samples: u32,
        stale_after_ms: u64,
        lifetime_ms: u64,
        mailbox: &'a HttpShowMailbox,
        now_ms: u64,
    ) -> Result<(Self, HttpShowControl<'a>), HttpPublicationRefusal> {
        let publications = maximum_samples
            .checked_mul(2)
            .and_then(|n| n.checked_add(1))
            .filter(|_| maximum_samples != 0 && lifetime_ms != 0 && stale_after_ms != 0)
            .ok_or(HttpPublicationRefusal::Budget)?;
        let until_ms = now_ms
            .checked_add(lifetime_ms)
            .ok_or(HttpPublicationRefusal::ClockExtent)?;
        let face = Box::new(
            PreparedObservationFace::prepare(basis, maximum_samples, stale_after_ms)
                .map_err(HttpPublicationRefusal::Face)?,
        );
        let (publisher, control) = mailbox
            .claim(publications, lifetime_ms)
            .map_err(HttpPublicationRefusal::Show)?;
        let mut owner = Self {
            face,
            publisher: Some(publisher),
            stale_after_ms,
            until_ms,
            revision: u64::MAX,
            wake_at_ms: until_ms,
        };
        owner.refresh(now_ms)?;
        Ok((owner, control))
    }
    /// Next existing-clock wake needed for a semantic transition or custody
    /// expiry. It creates neither an observation nor a second sampling clock.
    pub fn next_wake_ms(&self) -> Option<u64> {
        self.publisher.as_ref().map(|_| self.wake_at_ms)
    }
    pub fn publish(
        &mut self,
        index: usize,
        bytes: &[u8],
        now_ms: u64,
    ) -> Result<(), HttpPublicationRefusal> {
        if self.publisher.is_none() {
            return Err(HttpPublicationRefusal::Show(HttpShowRefusal::Withdrawn));
        }
        let result = self
            .face
            .publish_result(index, bytes, now_ms)
            .map_err(HttpPublicationRefusal::Face)
            .and_then(|()| self.refresh(now_ms));
        if result.is_err() {
            // Refused producer work cannot leave its older Show apparently live.
            self.publisher.take();
        }
        result
    }
    /// Only the producer advances semantic freshness. An unchanged revision
    /// never renews its lease or consumes another publication slot.
    pub fn advance(&mut self, now_ms: u64) -> Result<(), HttpPublicationRefusal> {
        if self.publisher.is_none() {
            return Err(HttpPublicationRefusal::Show(HttpShowRefusal::Withdrawn));
        }
        let result = (|| {
            self.face.at(now_ms).map_err(HttpPublicationRefusal::Face)?;
            if now_ms >= self.until_ms {
                return Err(HttpPublicationRefusal::Show(HttpShowRefusal::Lifetime));
            }
            if self.face.current().revision != self.revision {
                self.refresh(now_ms)?;
            }
            Ok(())
        })();
        if result.is_err() {
            self.publisher.take();
        }
        result
    }
    fn refresh(&mut self, now_ms: u64) -> Result<(), HttpPublicationRefusal> {
        let mut until = self.until_ms;
        let show =
            PreparedHttpShow::prepare(self.face.at(now_ms).map_err(HttpPublicationRefusal::Face)?)
                .map_err(HttpPublicationRefusal::Projection)?;
        // Freshness ends at its semantic boundary even if the producer has
        // not yet polled. A later stale revision retains the original values
        // through the independently finite Root custody deadline.
        let fresh = self.face.current().properties.iter().any(|p| {
            p.subject == "environment"
                && p.name == "fresh"
                && p.value == conduit_face::FacePropertyValue::Flag(true)
        });
        if fresh {
            let time = match show.time_coordinate() {
                crate::HttpShowTime::SampledAtBootMs(t)
                | crate::HttpShowTime::ObservedAtBootMs(t) => t,
                crate::HttpShowTime::Unavailable => {
                    return Err(HttpPublicationRefusal::ClockExtent)
                }
            };
            until = until.min(
                time.checked_add(self.stale_after_ms)
                    .and_then(|t| t.checked_add(1))
                    .ok_or(HttpPublicationRefusal::ClockExtent)?,
            );
        }
        self.wake_at_ms = until;
        self.revision = show.face_revision();
        self.publisher
            .as_mut()
            .ok_or(HttpPublicationRefusal::Show(HttpShowRefusal::Withdrawn))?
            .publish(show, now_ms, until)
            .map_err(HttpPublicationRefusal::Show)
    }
}
