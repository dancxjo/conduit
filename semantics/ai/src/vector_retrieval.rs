use alloc::{string::String, vec::Vec};
use conduit_plot::rust_binding::BoundedSequence;
use serde::{Deserialize, Serialize};

use crate::{
    CompatibleMetrics, Embedding, EmbeddingNormalization, EmbeddingProfile, FiniteEmbedding,
    MetadataFilter, MetadataFilters, SimilarityMetric, SimilarityQuery, SimilarityScore,
    SimilarityThreshold, StructuredResultInvalidity, TemporalProvenance, VectorMetadata,
    VectorRefusal, MAXIMUM_EMBEDDING_DIMENSIONS,
};

pub const MAXIMUM_VECTOR_IDENTITY_BYTES: usize = 256;
pub const MAXIMUM_VECTOR_METADATA: usize = 32;
pub const MAXIMUM_VECTOR_FILTERS: usize = 32;
pub const MAXIMUM_VECTOR_METADATA_KEY_BYTES: usize = 64;
pub const MAXIMUM_VECTOR_METADATA_VALUE_BYTES: usize = 1_024;
pub const MAXIMUM_SIMILARITY_TOP_K: u32 = 1_024;
const UNIT_NORM_TOLERANCE: f32 = 0.000_01;
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
/// Rust's generic carrier for the authored `VectorRecord<T>` Type family.
pub struct VectorRecord<T> {
    pub value: T,
    pub embedding: Embedding,
    pub source_identity: String,
    pub resource_identity: String,
    pub metadata: Vec<VectorMetadata>,
    pub temporal_provenance: Option<TemporalProvenance>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
/// Rust's generic carrier for the authored `SimilarityHit<T>` Type family.
pub struct SimilarityHit<T> {
    pub value: T,
    pub score: SimilarityScore,
    pub rank: u32,
    pub index_generation: u64,
    pub source_identity: String,
    pub resource_identity: String,
    pub temporal_provenance: Option<TemporalProvenance>,
}

impl CompatibleMetrics {
    pub fn admits(self, metric: SimilarityMetric) -> bool {
        match metric {
            SimilarityMetric::CosineSimilarity => *self.cosine_similarity(),
            SimilarityMetric::DotProductSimilarity => *self.dot_product_similarity(),
            SimilarityMetric::SquaredEuclideanDistance => *self.squared_euclidean_distance(),
        }
    }

    fn any(self) -> bool {
        *self.cosine_similarity()
            || *self.dot_product_similarity()
            || *self.squared_euclidean_distance()
    }
}

impl EmbeddingProfile {
    pub fn validate(&self) -> Result<(), VectorRefusal> {
        for identity in [
            &self.identity,
            &self.semantic_space_identity,
            &self.model_identity,
            &self.provider_identity,
        ] {
            if identity.is_empty() {
                return Err(VectorRefusal::EmptyIdentity);
            }
            if identity.len() > MAXIMUM_VECTOR_IDENTITY_BYTES {
                return Err(VectorRefusal::IdentityTooLarge);
            }
        }
        if self.dimensions == 0 {
            return Err(VectorRefusal::ZeroDimensions);
        }
        if self.dimensions as usize > MAXIMUM_EMBEDDING_DIMENSIONS {
            return Err(VectorRefusal::DimensionLimitExceeded);
        }
        if !self.compatible_metrics.any() {
            return Err(VectorRefusal::NoCompatibleMetric);
        }
        Ok(())
    }

    pub fn compatibility(
        &self,
        other: &Self,
        metric: SimilarityMetric,
    ) -> Result<(), VectorRefusal> {
        self.validate()?;
        other.validate()?;
        if self.identity != other.identity {
            return Err(VectorRefusal::ProfileIdentityMismatch);
        }
        if self.semantic_space_identity != other.semantic_space_identity {
            return Err(VectorRefusal::SemanticSpaceMismatch);
        }
        if self.model_identity != other.model_identity {
            return Err(VectorRefusal::ModelMismatch);
        }
        if self.provider_identity != other.provider_identity {
            return Err(VectorRefusal::ProviderMismatch);
        }
        if self.dimensions != other.dimensions {
            return Err(VectorRefusal::DimensionMismatch);
        }
        if self.normalization != other.normalization {
            return Err(VectorRefusal::NormalizationMismatch);
        }
        if !self.compatible_metrics.admits(metric) || !other.compatible_metrics.admits(metric) {
            return Err(VectorRefusal::MetricNotCompatible);
        }
        Ok(())
    }
}

impl Embedding {
    pub fn from_finite(
        profile: EmbeddingProfile,
        embedding: FiniteEmbedding,
    ) -> Result<Self, VectorRefusal> {
        if embedding.profile_identity().get() != &profile.identity {
            return Err(VectorRefusal::ProfileIdentityMismatch);
        }
        if *embedding.dimensions() != profile.dimensions {
            return Err(VectorRefusal::DimensionMismatch);
        }
        let result = Self {
            profile,
            values: embedding,
        };
        result.validate()?;
        Ok(result)
    }

    pub fn from_values(profile: EmbeddingProfile, values: Vec<f32>) -> Result<Self, VectorRefusal> {
        let embedding = FiniteEmbedding::from_values(profile.identity.clone(), values)
            .map_err(|_: StructuredResultInvalidity| VectorRefusal::InvalidEmbedding)?;
        Self::from_finite(profile, embedding)
    }

    pub fn values_f32(&self) -> Vec<f32> {
        self.values().values_f32()
    }

    pub fn validate(&self) -> Result<(), VectorRefusal> {
        self.profile().validate()?;
        self.values()
            .validate()
            .map_err(|_: StructuredResultInvalidity| VectorRefusal::InvalidEmbedding)?;
        if self.values().profile_identity().get() != &self.profile().identity {
            return Err(VectorRefusal::ProfileIdentityMismatch);
        }
        if *self.values().dimensions() != self.profile().dimensions {
            return Err(VectorRefusal::DimensionMismatch);
        }
        if self.profile().normalization == EmbeddingNormalization::UnitLength {
            let norm_squared = dot(self.values(), self.values())?;
            if (norm_squared - 1.0).abs() > UNIT_NORM_TOLERANCE {
                return Err(VectorRefusal::NormalizationMismatch);
            }
        }
        Ok(())
    }
}

impl MetadataFilters {
    pub fn from_values(values: Vec<MetadataFilter>) -> Result<Self, VectorRefusal> {
        let values =
            BoundedSequence::try_from_iter(values).map_err(|_| VectorRefusal::TooManyFilters)?;
        Self::new(values).map_err(|_| VectorRefusal::InvalidMetadata)
    }
}

impl Serialize for Embedding {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("Embedding", 2)?;
        state.serialize_field("profile", self.profile())?;
        state.serialize_field("values", &self.values_f32())?;
        state.end()
    }
}

impl<'de> Deserialize<'de> for Embedding {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct WireEmbedding {
            profile: EmbeddingProfile,
            values: Vec<f32>,
        }

        let wire = WireEmbedding::deserialize(deserializer)?;
        Self::from_values(wire.profile, wire.values)
            .map_err(|_| serde::de::Error::custom("invalid embedding"))
    }
}

impl<T> VectorRecord<T> {
    pub fn validate(&self) -> Result<(), VectorRefusal> {
        self.embedding.validate()?;
        validate_identity(&self.source_identity)?;
        validate_identity(&self.resource_identity)?;
        validate_metadata(&self.metadata)?;
        validate_temporal_provenance(self.temporal_provenance.as_ref())
    }
}

impl SimilarityQuery {
    pub fn validate(&self) -> Result<(), VectorRefusal> {
        self.embedding.validate()?;
        if !self
            .embedding
            .profile()
            .compatible_metrics
            .admits(self.metric)
        {
            return Err(VectorRefusal::MetricNotCompatible);
        }
        if self.top_k == 0 {
            return Err(VectorRefusal::TopKZero);
        }
        if self.top_k > MAXIMUM_SIMILARITY_TOP_K {
            return Err(VectorRefusal::TopKTooLarge);
        }
        if self.filters.get().len() > MAXIMUM_VECTOR_FILTERS {
            return Err(VectorRefusal::TooManyFilters);
        }
        for filter in self.filters.get() {
            match filter {
                MetadataFilter::Equal(filter) => {
                    validate_metadata_member(filter.key(), filter.value())?
                }
                MetadataFilter::Present(filter) => {
                    validate_metadata_member(filter.key(), "present")?
                }
            }
        }
        if let Some(threshold) = self.threshold {
            validate_threshold(self.metric, threshold)?;
        }
        if self
            .temporal_intent
            .as_ref()
            .is_some_and(|intent| intent.validate().is_err())
        {
            return Err(VectorRefusal::InvalidTemporalIntent);
        }
        Ok(())
    }

    pub fn score(&self, candidate: &Embedding) -> Result<SimilarityScore, VectorRefusal> {
        self.validate()?;
        candidate.validate()?;
        self.embedding
            .profile()
            .compatibility(candidate.profile(), self.metric)?;
        let query_values = self.embedding.values();
        let candidate_values = candidate.values();
        let value = match self.metric {
            SimilarityMetric::DotProductSimilarity => {
                similarity_score(dot(query_values, candidate_values)?)?
            }
            SimilarityMetric::CosineSimilarity => {
                let numerator = dot(query_values, candidate_values)?;
                let left = dot(query_values, query_values)?;
                let right = dot(candidate_values, candidate_values)?;
                if left == 0.0 || right == 0.0 {
                    return Err(VectorRefusal::ZeroVector);
                }
                similarity_score(numerator / libm::sqrtf(left * right))?
            }
            SimilarityMetric::SquaredEuclideanDistance => {
                let mut total = 0.0;
                for (left, right) in query_values.iter_f32().zip(candidate_values.iter_f32()) {
                    let delta = left - right;
                    total += delta * delta;
                }
                squared_distance_score(total)?
            }
        };
        if !score_value(value).is_finite() {
            return Err(VectorRefusal::NonFiniteScore);
        }
        Ok(value)
    }

    pub fn admits_score(&self, score: SimilarityScore) -> Result<bool, VectorRefusal> {
        self.validate()?;
        validate_score_metric(self.metric, score)?;
        match (self.threshold, score) {
            (None, _) => Ok(true),
            (
                Some(SimilarityThreshold::MinimumSimilarity(minimum)),
                SimilarityScore::Similarity(value),
            ) => Ok(finite_f32(value) >= finite_f32(minimum)),
            (
                Some(SimilarityThreshold::MaximumSquaredDistance(maximum)),
                SimilarityScore::SquaredDistance(value),
            ) => Ok(finite_f32(value) <= nonnegative_f32(maximum)),
            _ => Err(VectorRefusal::ThresholdMetricMismatch),
        }
    }
}

impl SimilarityThreshold {
    pub fn minimum(value: f32) -> Result<Self, VectorRefusal> {
        let value = crate::FiniteF32::new(conduit_core::IeeeF32::from(value))
            .map_err(|_| VectorRefusal::InvalidThreshold)?;
        Self::minimum_similarity(value).map_err(|_| VectorRefusal::InvalidThreshold)
    }

    pub fn maximum_distance(value: f32) -> Result<Self, VectorRefusal> {
        let value = crate::NonnegativeFiniteF32::new(conduit_core::IeeeF32::from(value))
            .map_err(|_| VectorRefusal::InvalidThreshold)?;
        Self::maximum_squared_distance(value).map_err(|_| VectorRefusal::InvalidThreshold)
    }
}

impl SimilarityScore {
    pub fn from_similarity(value: f32) -> Result<Self, VectorRefusal> {
        similarity_score(value)
    }

    pub fn from_squared_distance(value: f32) -> Result<Self, VectorRefusal> {
        squared_distance_score(value)
    }

    pub fn value(self) -> f32 {
        score_value(self)
    }
}

impl<T> SimilarityHit<T> {
    pub fn validate_for(&self, query: &SimilarityQuery) -> Result<(), VectorRefusal> {
        query.validate()?;
        validate_identity(&self.source_identity)?;
        validate_identity(&self.resource_identity)?;
        validate_temporal_provenance(self.temporal_provenance.as_ref())?;
        if self.rank == 0 {
            return Err(VectorRefusal::RankZero);
        }
        if self.rank > query.top_k {
            return Err(VectorRefusal::RankExceedsTopK);
        }
        if !score_value(self.score).is_finite() {
            return Err(VectorRefusal::NonFiniteScore);
        }
        if !query.admits_score(self.score)? {
            return Err(VectorRefusal::ThresholdNotMet);
        }
        Ok(())
    }
}

pub fn canonical_hit_order<T>(
    left: &SimilarityHit<T>,
    right: &SimilarityHit<T>,
) -> core::cmp::Ordering {
    let score_order = match (left.score, right.score) {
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
        .then_with(|| left.source_identity.cmp(&right.source_identity))
        .then_with(|| left.resource_identity.cmp(&right.resource_identity))
}

fn dot(left: &FiniteEmbedding, right: &FiniteEmbedding) -> Result<f32, VectorRefusal> {
    if left.dimensions() != right.dimensions() {
        return Err(VectorRefusal::DimensionMismatch);
    }
    let mut total = 0.0;
    for (left, right) in left.iter_f32().zip(right.iter_f32()) {
        total += left * right;
    }
    if !total.is_finite() {
        return Err(VectorRefusal::NonFiniteScore);
    }
    Ok(total)
}

fn score_value(score: SimilarityScore) -> f32 {
    match score {
        SimilarityScore::Similarity(value) | SimilarityScore::SquaredDistance(value) => {
            finite_f32(value)
        }
    }
}

fn similarity_score(value: f32) -> Result<SimilarityScore, VectorRefusal> {
    let value = crate::FiniteF32::new(conduit_core::IeeeF32::from(value))
        .map_err(|_| VectorRefusal::NonFiniteScore)?;
    SimilarityScore::similarity(value).map_err(|_| VectorRefusal::NonFiniteScore)
}

fn squared_distance_score(value: f32) -> Result<SimilarityScore, VectorRefusal> {
    let value = crate::FiniteF32::new(conduit_core::IeeeF32::from(value))
        .map_err(|_| VectorRefusal::NonFiniteScore)?;
    SimilarityScore::squared_distance(value).map_err(|_| VectorRefusal::NonFiniteScore)
}

fn validate_score_metric(
    metric: SimilarityMetric,
    score: SimilarityScore,
) -> Result<(), VectorRefusal> {
    match (metric, score) {
        (
            SimilarityMetric::CosineSimilarity | SimilarityMetric::DotProductSimilarity,
            SimilarityScore::Similarity(_),
        )
        | (SimilarityMetric::SquaredEuclideanDistance, SimilarityScore::SquaredDistance(_)) => {
            Ok(())
        }
        _ => Err(VectorRefusal::ThresholdMetricMismatch),
    }
}

fn validate_temporal_provenance(
    provenance: Option<&TemporalProvenance>,
) -> Result<(), VectorRefusal> {
    if provenance.is_some_and(|provenance| provenance.validate().is_err()) {
        Err(VectorRefusal::InvalidTemporalProvenance)
    } else {
        Ok(())
    }
}

fn validate_identity(identity: &str) -> Result<(), VectorRefusal> {
    if identity.is_empty() {
        return Err(VectorRefusal::EmptyIdentity);
    }
    if identity.len() > MAXIMUM_VECTOR_IDENTITY_BYTES {
        return Err(VectorRefusal::IdentityTooLarge);
    }
    Ok(())
}

fn validate_metadata(metadata: &[VectorMetadata]) -> Result<(), VectorRefusal> {
    if metadata.len() > MAXIMUM_VECTOR_METADATA {
        return Err(VectorRefusal::TooManyMetadata);
    }
    for member in metadata {
        validate_metadata_member(&member.key, &member.value)?;
    }
    if metadata.iter().enumerate().any(|(index, member)| {
        metadata[index + 1..]
            .iter()
            .any(|candidate| candidate.key == member.key)
    }) {
        return Err(VectorRefusal::DuplicateMetadata);
    }
    Ok(())
}

fn validate_metadata_member(key: &str, value: &str) -> Result<(), VectorRefusal> {
    if key.is_empty()
        || value.is_empty()
        || key.len() > MAXIMUM_VECTOR_METADATA_KEY_BYTES
        || value.len() > MAXIMUM_VECTOR_METADATA_VALUE_BYTES
    {
        return Err(VectorRefusal::InvalidMetadata);
    }
    Ok(())
}

fn validate_threshold(
    metric: SimilarityMetric,
    threshold: SimilarityThreshold,
) -> Result<(), VectorRefusal> {
    let valid = match (metric, threshold) {
        (
            SimilarityMetric::CosineSimilarity | SimilarityMetric::DotProductSimilarity,
            SimilarityThreshold::MinimumSimilarity(value),
        ) => finite_f32(value).is_finite(),
        (
            SimilarityMetric::SquaredEuclideanDistance,
            SimilarityThreshold::MaximumSquaredDistance(value),
        ) => {
            let value = nonnegative_f32(value);
            value.is_finite() && value >= 0.0
        }
        _ => return Err(VectorRefusal::ThresholdMetricMismatch),
    };
    if valid {
        Ok(())
    } else {
        Err(VectorRefusal::InvalidThreshold)
    }
}

fn finite_f32(value: crate::FiniteF32) -> f32 {
    value.get().value()
}

fn nonnegative_f32(value: crate::NonnegativeFiniteF32) -> f32 {
    value.get().value()
}
