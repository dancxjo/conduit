//! Only checked, versioned NumericalDemand configuration reaches admission.
use super::*;
use NumericalDemandRefusal as R;
fn field<'a>(
    v: &'a StructuredInfoValue,
    name: &str,
    count: usize,
) -> Result<&'a StructuredInfoValue, R> {
    let StructuredInfoValueShape::Record(fields) = v.shape() else {
        return Err(R::InvalidPolicy);
    };
    if fields.len() != count {
        return Err(R::InvalidPolicy);
    }
    fields
        .iter()
        .find(|f| f.name() == name)
        .map(|f| f.value())
        .ok_or(R::InvalidPolicy)
}
fn variant(v: &StructuredInfoValue) -> Result<(&str, &StructuredInfoValue), R> {
    let StructuredInfoValueShape::Variant { tag, payload } = v.shape() else {
        return Err(R::InvalidPolicy);
    };
    Ok((tag, payload))
}
fn leaf<'a>(v: &'a StructuredInfoValue, kind: &str) -> Result<&'a [u8], R> {
    if !matches!(v.value_type().shape(), StructuredInfoTypeShape::Leaf(id) if id.as_str()==kind) {
        return Err(R::InvalidPolicy);
    }
    let StructuredInfoValueShape::Leaf(bytes) = v.shape() else {
        return Err(R::InvalidPolicy);
    };
    Ok(bytes)
}
fn empty(v: &StructuredInfoValue) -> Result<(), R> {
    if leaf(v, crate::EMPTY_INFO_ID)?.is_empty() {
        Ok(())
    } else {
        Err(R::InvalidPolicy)
    }
}
fn tag(v: &StructuredInfoValue) -> Result<&str, R> {
    let (tag, payload) = variant(v)?;
    empty(payload)?;
    Ok(tag)
}
fn math(v: &StructuredInfoValue, work: &mut ExactNumericWork) -> Result<ExactRational, R> {
    MathematicalValue::decode(leaf(v, crate::MATHEMATICAL_VALUE_ID)?, work)
        .map_err(|_| R::InvalidPolicy)?
        .as_rational()
        .ok_or(R::InvalidPolicy)
}
fn u64_value(v: &StructuredInfoValue) -> Result<u64, R> {
    Ok(u64::from_le_bytes(
        leaf(v, "value/u64")?
            .try_into()
            .map_err(|_| R::InvalidPolicy)?,
    ))
}
fn precision(
    value: &StructuredInfoValue,
    work: &mut ExactNumericWork,
) -> Result<NumericalPrecisionDemand, R> {
    Ok(match variant(value)? {
        ("inherited", v) => {
            empty(v)?;
            NumericalPrecisionDemand::Inherited
        }
        ("exact", v) => {
            empty(v)?;
            NumericalPrecisionDemand::Exact
        }
        ("absolute", v) => NumericalPrecisionDemand::Absolute(math(v, work)?),
        ("relative", v) => NumericalPrecisionDemand::Relative(math(v, work)?),
        ("ulps", v) => {
            let reference = match tag(field(v, "reference", 2)?)? {
                "binary32" => NumericalUlpReference::Binary32,
                "binary64" => NumericalUlpReference::Binary64,
                _ => return Err(R::InvalidPolicy),
            };
            let maximum =
                u32::try_from(u64_value(field(v, "maximum", 2)?)?).map_err(|_| R::InvalidPolicy)?;
            NumericalPrecisionDemand::Ulps { reference, maximum }
        }
        _ => return Err(R::InvalidPolicy),
    })
}
impl NumericalDemandPolicy {
    pub fn from_configuration(
        value: &StructuredConfigurationValue,
        work: &mut ExactNumericWork,
    ) -> Result<Self, R> {
        if value.canonical_value().len() > NUMERICAL_DEMAND_MAX_BYTES as usize {
            return Err(R::InvalidPolicy);
        }
        let canonical = value.canonical_value();
        let value =
            StructuredInfoValue::from_canonical_bytes(canonical).map_err(|_| R::InvalidPolicy)?;
        if value.canonical_bytes().map_err(|_| R::InvalidPolicy)? != canonical {
            return Err(R::InvalidPolicy);
        }
        let (origin, payload) = variant(&value)?;
        if origin == "inherited" {
            empty(payload)?;
            return Ok(Self::Inherited);
        }
        if origin == "precision-only" {
            return Ok(Self::Explicit(Box::new(NumericalConsumerDemand {
                precision: precision(payload, work)?,
                representation: NumericalRepresentationDemand::Any,
                rounding: None,
                range: NumericalRangeDemand::Unrestricted,
                overflow: NumericalOverflowDemand::Refuse,
                reproducibility: NumericalReproducibilityDemand::CanonicalCertificateReplay,
                maximum_admitted_limb_work: NUMERICAL_DEMAND_MAX_WORK,
                maximum_retained_payload_bytes: NUMERICAL_DEMAND_MAX_BACKING,
            })));
        }
        if origin != "explicit" {
            return Err(R::InvalidPolicy);
        }
        let get = |name| field(payload, name, 7);
        let precision = precision(get("precision")?, work)?;
        let range = match variant(get("range")?)? {
            ("unrestricted", v) => {
                empty(v)?;
                NumericalRangeDemand::Unrestricted
            }
            (kind @ ("represented" | "dynamic-input-domain"), v) => {
                let lower = math(field(v, "lower", 2)?, work)?;
                let upper = math(field(v, "upper", 2)?, work)?;
                if kind == "represented" {
                    NumericalRangeDemand::Represented { lower, upper }
                } else {
                    NumericalRangeDemand::DynamicInputDomain { lower, upper }
                }
            }
            _ => return Err(R::InvalidPolicy),
        };
        let representation = match tag(get("representation")?)? {
            "any" => NumericalRepresentationDemand::Any,
            "exact_rational" => NumericalRepresentationDemand::ExactRational,
            "outward_i64" => NumericalRepresentationDemand::OutwardI64,
            "binary64" => NumericalRepresentationDemand::Binary64,
            "enclosed_binary64" => NumericalRepresentationDemand::EnclosedBinary64,
            "fixed_point" => NumericalRepresentationDemand::FixedPoint,
            _ => return Err(R::InvalidPolicy),
        };
        let rounding = match tag(get("rounding")?)? {
            "any" => None,
            "nearest_ties_even" => Some(Binary64Rounding::NearestTiesEven),
            "toward_zero" => Some(Binary64Rounding::TowardZero),
            "toward_positive" => Some(Binary64Rounding::TowardPositive),
            "toward_negative" => Some(Binary64Rounding::TowardNegative),
            _ => return Err(R::InvalidPolicy),
        };
        let overflow = match tag(get("overflow")?)? {
            "refuse" => NumericalOverflowDemand::Refuse,
            "wrap" => NumericalOverflowDemand::Wrap,
            "saturate" => NumericalOverflowDemand::Saturate,
            _ => return Err(R::InvalidPolicy),
        };
        let reproducibility = match tag(get("reproducibility")?)? {
            "canonical-certificate-replay" => {
                NumericalReproducibilityDemand::CanonicalCertificateReplay
            }
            "cross-host-execution" => NumericalReproducibilityDemand::CrossHostExecution,
            _ => return Err(R::InvalidPolicy),
        };
        let budget = get("budget")?;
        Ok(Self::Explicit(Box::new(NumericalConsumerDemand {
            precision,
            representation,
            rounding,
            range,
            overflow,
            reproducibility,
            maximum_admitted_limb_work: u64_value(field(budget, "work", 2)?)?,
            maximum_retained_payload_bytes: usize::try_from(u64_value(field(
                budget, "backing", 2,
            )?)?)
            .map_err(|_| R::InvalidPolicy)?,
        })))
    }
}
