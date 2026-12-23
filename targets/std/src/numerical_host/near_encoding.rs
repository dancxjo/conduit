//! Prepared qualified-result encoding; original wire bytes remain inspectable.
pub mod qualified;
use conduit_core::*;
use conduit_semantic_catalog::{
    near_quantity_type, NearQuantityAlgorithm, NUMERICAL_NEAR_MAX_BYTES,
};

pub struct PreparedNearEncoding {
    source: PreparedStructuredComposer,
    wire: PreparedStructuredComposer,
    requested_limit: PreparedStructuredComposer,
    unit: PreparedStructuredComposer,
    error: PreparedStructuredComposer,
    limit: PreparedStructuredComposer,
    exact: PreparedStructuredComposer,
    target: PreparedStructuredComposer,
    floating: PreparedStructuredComposer,
    representation: PreparedStructuredComposer,
    result: PreparedStructuredComposer,
    roles: [Vec<u8>; 3],
    claims: [Vec<u8>; 2],
    rounding: Vec<u8>,
}
fn field(ty: &StructuredInfoType, name: &str) -> StructuredInfoType {
    let StructuredInfoTypeShape::Record { fields, .. } = ty.shape() else {
        unreachable!("reviewed near record")
    };
    fields
        .iter()
        .find(|f| f.name() == name)
        .unwrap()
        .value_type()
        .clone()
}
fn case(ty: &StructuredInfoType, name: &str) -> StructuredInfoType {
    let StructuredInfoTypeShape::Variant { cases, .. } = ty.shape() else {
        unreachable!("reviewed near variant")
    };
    cases
        .iter()
        .find(|c| c.tag() == name)
        .unwrap()
        .payload_type()
        .clone()
}
fn tag(ty: &StructuredInfoType, name: &str) -> Result<Vec<u8>, StructuredInfoRefusal> {
    StructuredInfoValue::variant(
        ty.clone(),
        name,
        StructuredInfoValue::leaf(StructuredInfoType::leaf(kind_id(EMPTY_INFO_ID))?, vec![])?,
    )?
    .canonical_bytes()
}
fn leaf(
    ty: &StructuredInfoType,
    maximum_payload: usize,
) -> Result<PreparedStructuredComposer, StructuredInfoRefusal> {
    PreparedStructuredComposer::new(ty, ty.canonical_bytes()?.len() + 5 + maximum_payload)
}
impl PreparedNearEncoding {
    pub fn new() -> Result<Self, StructuredInfoRefusal> {
        Self::prepare(
            near_quantity_type(),
            "binary32",
            2 + EXACT_RATIONAL_MAX_ENCODED_BYTES,
            QUANTITY_VALUE_MAX_ENCODED_BYTES,
            NUMERICAL_NEAR_MAX_BYTES as usize,
        )
    }
    pub fn enclosed() -> Result<Self, StructuredInfoRefusal> {
        Self::prepare(
            conduit_semantic_catalog::enclosed_near_quantity_type(),
            "enclosed_binary32",
            MATHEMATICAL_VALUE_MAX_ENCODED_BYTES,
            MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES,
            MATHEMATICAL_NEAR_EVIDENCE_MAX_BYTES,
        )
    }
    fn prepare(
        ty: StructuredInfoType,
        strategy: &str,
        source_bound: usize,
        wire_bound: usize,
        result_bound: usize,
    ) -> Result<Self, StructuredInfoRefusal> {
        let representation = field(&ty, "representation");
        let floating = case(&representation, strategy);
        let math = field(&ty, "source");
        let role = field(&ty, "role");
        let claim = field(&ty, "claim");
        Ok(Self {
            source: leaf(&math, source_bound)?,
            requested_limit: leaf(&field(&ty, "requested-limit"), QUANTITY_ENCODED_LEN)?,
            wire: leaf(&field(&ty, "source-wire"), wire_bound)?,
            unit: leaf(&field(&ty, "unit"), UNIT_ENCODED_LEN)?,
            error: leaf(
                &field(&ty, "maximum-error"),
                2 + EXACT_RATIONAL_MAX_ENCODED_BYTES,
            )?,
            limit: leaf(&field(&ty, "limit"), 2 + EXACT_RATIONAL_MAX_ENCODED_BYTES)?,
            exact: leaf(
                &case(&representation, "exact_rational"),
                2 + EXACT_RATIONAL_MAX_ENCODED_BYTES,
            )?,
            target: leaf(&field(&floating, "target"), 4)?,
            rounding: tag(&field(&floating, "rounding"), "nearest_ties_even")?,
            floating: PreparedStructuredComposer::new(&floating, 4096)?,
            representation: PreparedStructuredComposer::new(&representation, 8192)?,
            result: PreparedStructuredComposer::new(&ty, result_bound)?,
            roles: [
                tag(&role, "linear")?,
                tag(&role, "point")?,
                tag(&role, "delta")?,
            ],
            claims: [
                tag(&claim, "exact_distance")?,
                tag(&claim, "certified_bound")?,
            ],
        })
    }
    pub fn prepared_heap_bytes(&self) -> usize {
        [
            &self.source,
            &self.wire,
            &self.requested_limit,
            &self.unit,
            &self.error,
            &self.limit,
            &self.exact,
            &self.target,
            &self.floating,
            &self.representation,
            &self.result,
        ]
        .iter()
        .map(|c| c.prepared_heap_bytes())
        .sum::<usize>()
            + self
                .roles
                .iter()
                .chain(&self.claims)
                .map(Vec::capacity)
                .sum::<usize>()
            + self.rounding.capacity()
    }
    pub fn encoded(&self) -> &[u8] {
        self.result.encoded()
    }
    pub fn encode(
        &mut self,
        source: RationalQuantity,
        wire: &[u8],
        requested_limit: Quantity,
        limit: RationalQuantity,
        algorithm: NearQuantityAlgorithm,
        projection: Option<&PreparedQuantityBinary32Projection>,
    ) -> Result<&[u8], StructuredInfoRefusal> {
        let mut bytes = [0; 2 + EXACT_RATIONAL_MAX_ENCODED_BYTES];
        let n = MathematicalValue::rational(source.coordinate())
            .encode(&mut bytes)
            .map_err(|_| StructuredInfoRefusal::WrongType)?;
        let target = match (algorithm, projection) {
            (NearQuantityAlgorithm::ExactRational, None) => None,
            (NearQuantityAlgorithm::Binary32, Some(p)) => Some(("binary32", p.target(), p.error())),
            _ => return Err(StructuredInfoRefusal::WrongType),
        };
        self.compose(
            &bytes[..n],
            wire,
            requested_limit,
            limit,
            (source.unit(), source.role()),
            target,
        )
    }
    pub fn encode_enclosed(
        &mut self,
        receipt: &BorrowedMathematicalQuantityBinary32<'_>,
        requested: Quantity,
    ) -> Result<&[u8], StructuredInfoRefusal> {
        if receipt.midpoint().numeric().rounding() != Binary32Rounding::NearestTiesEven {
            return Err(StructuredInfoRefusal::WrongType);
        }
        let source = receipt.source();
        self.compose(
            source.coordinate().encoded(),
            source.encoded(),
            requested,
            receipt.maximum_error(),
            (source.unit(), source.role()),
            Some(("enclosed_binary32", receipt.target(), receipt.error())),
        )
    }
    fn compose(
        &mut self,
        coordinate: &[u8],
        wire: &[u8],
        requested_limit: Quantity,
        limit: RationalQuantity,
        physical: (Unit, QuantityRole),
        target: Option<(&str, QuantityBinary32, Binary32ErrorClaim)>,
    ) -> Result<&[u8], StructuredInfoRefusal> {
        let (error, claim) = match target.map(|(_, _, error)| error) {
            Some(Binary32ErrorClaim::ExactDistance(v)) => (v, 0),
            Some(Binary32ErrorClaim::CertifiedBound(v)) => (v, 1),
            None => (ExactRational::ZERO, 0),
        };
        let mut error_bytes = [0; 2 + EXACT_RATIONAL_MAX_ENCODED_BYTES];
        let mut limit_bytes = [0; 2 + EXACT_RATIONAL_MAX_ENCODED_BYTES];
        let write = |q: ExactRational, bytes: &mut [u8]| {
            MathematicalValue::rational(q)
                .encode(bytes)
                .map_err(|_| StructuredInfoRefusal::WrongType)
        };
        let error_len = write(error, &mut error_bytes)?;
        let limit_len = write(limit.coordinate(), &mut limit_bytes)?;
        let source_value = self.source.leaf(coordinate)?;
        let wire_value = self.wire.leaf(wire)?;
        let requested_limit_value = self.requested_limit.leaf(&requested_limit.encode())?;
        let unit_value = self.unit.leaf(&physical.0.encode())?;
        let error_value = self.error.leaf(&error_bytes[..error_len])?;
        let limit_value = self.limit.leaf(&limit_bytes[..limit_len])?;
        let representation = match target {
            None => {
                let exact = self.exact.leaf(coordinate)?;
                self.representation.variant(
                    "exact_rational",
                    validate_canonical_structured_value(exact)?,
                )?
            }
            Some((strategy, value, _)) => {
                let target = self.target.leaf(&value.coordinate().bits().to_le_bytes())?;
                let floating = self.floating.record(&[
                    validate_canonical_structured_value(&self.rounding)?,
                    validate_canonical_structured_value(target)?,
                ])?;
                self.representation
                    .variant(strategy, validate_canonical_structured_value(floating)?)?
            }
        };
        let role = match physical.1 {
            QuantityRole::Linear => 0,
            QuantityRole::Point => 1,
            QuantityRole::Delta => 2,
        };
        self.result.record(&[
            validate_canonical_structured_value(&self.claims[claim])?,
            validate_canonical_structured_value(limit_value)?,
            validate_canonical_structured_value(error_value)?,
            validate_canonical_structured_value(representation)?,
            validate_canonical_structured_value(requested_limit_value)?,
            validate_canonical_structured_value(&self.roles[role])?,
            validate_canonical_structured_value(source_value)?,
            validate_canonical_structured_value(wire_value)?,
            validate_canonical_structured_value(unit_value)?,
        ])
    }
}
