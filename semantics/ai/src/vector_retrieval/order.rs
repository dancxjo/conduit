//! A single ordering for borrowed candidates and published hits. Best sorts
//! first, so a max heap exposes the worst retained record for replacement.
use super::{finite_f32, SimilarityHit, SimilarityScore, VectorRecord};
use core::cmp::Ordering;

type Key<'a> = (SimilarityScore, &'a str, &'a str);

pub fn canonical_hit_order<T>(left: &SimilarityHit<T>, right: &SimilarityHit<T>) -> Ordering {
    compare(
        (left.score, &left.source_identity, &left.resource_identity),
        (
            right.score,
            &right.source_identity,
            &right.resource_identity,
        ),
    )
}

pub(crate) struct RankedRecord<'a, T> {
    pub(crate) score: SimilarityScore,
    pub(crate) record: &'a VectorRecord<T>,
}

impl<T> RankedRecord<'_, T> {
    fn key(&self) -> Key<'_> {
        (
            self.score,
            &self.record.source_identity,
            &self.record.resource_identity,
        )
    }
}

impl<T> Ord for RankedRecord<'_, T> {
    fn cmp(&self, other: &Self) -> Ordering {
        compare(self.key(), other.key())
    }
}
impl<T> PartialOrd for RankedRecord<'_, T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<T> PartialEq for RankedRecord<'_, T> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl<T> Eq for RankedRecord<'_, T> {}

fn compare(left: Key<'_>, right: Key<'_>) -> Ordering {
    let score_order = match (left.0, right.0) {
        (SimilarityScore::Similarity(left), SimilarityScore::Similarity(right)) => {
            finite_f32(right).total_cmp(&finite_f32(left))
        }
        (SimilarityScore::SquaredDistance(left), SimilarityScore::SquaredDistance(right)) => {
            finite_f32(left).total_cmp(&finite_f32(right))
        }
        (SimilarityScore::Similarity(_), SimilarityScore::SquaredDistance(_)) => {
            core::cmp::Ordering::Less
        }
        (SimilarityScore::SquaredDistance(_), SimilarityScore::Similarity(_)) => {
            core::cmp::Ordering::Greater
        }
    };
    score_order
        .then_with(|| left.1.cmp(right.1))
        .then_with(|| left.2.cmp(right.2))
}
