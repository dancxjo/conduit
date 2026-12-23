use super::*;
fn type_field<'a>(ty: &'a StructuredInfoType, name: &str) -> Option<&'a StructuredInfoType> {
    let Shape::Record { fields, .. } = ty.shape() else {
        return None;
    };
    fields
        .iter()
        .find(|f| f.name() == name)
        .map(|f| f.value_type())
}
fn leaf_type(ty: &StructuredInfoType, id: &str) -> bool {
    matches!(ty.shape(),Shape::Leaf(kind) if kind.as_str()==id)
}
fn empty_cases(ty: &StructuredInfoType, tags: &[&str]) -> bool {
    let Shape::Variant { cases, .. } = ty.shape() else {
        return false;
    };
    cases.len() == tags.len()
        && cases
            .iter()
            .all(|c| tags.contains(&c.tag()) && leaf_type(c.payload_type(), crate::EMPTY_INFO_ID))
}
pub(super) fn protocol_schema(ty: &StructuredInfoType, enclosed: bool) -> bool {
    check_schema(ty, enclosed, false)
}
pub(super) fn reported_schema(ty: &StructuredInfoType) -> bool {
    check_schema(ty, true, true)
}
fn check_schema(ty: &StructuredInfoType, enclosed: bool, reported: bool) -> bool {
    let Shape::Record { fields, .. } = ty.shape() else {
        return false;
    };
    if fields.len() != 9 + usize::from(reported)
        || (reported
            && !type_field(ty, "projection-evidence")
                .is_some_and(|t| leaf_type(t, crate::BYTES_INFO_ID)))
    {
        return false;
    }
    for (name, id) in [
        ("source", crate::MATHEMATICAL_VALUE_ID),
        ("source-wire", crate::BYTES_INFO_ID),
        ("unit", crate::UNIT_INFO_ID),
        ("requested-limit", crate::QUANTITY_INFO_ID),
        ("limit", crate::MATHEMATICAL_VALUE_ID),
        ("maximum-error", crate::MATHEMATICAL_VALUE_ID),
    ] {
        if !type_field(ty, name).is_some_and(|t| leaf_type(t, id)) {
            return false;
        }
    }
    if !type_field(ty, "role").is_some_and(|t| empty_cases(t, &["linear", "point", "delta"]))
        || !type_field(ty, "claim")
            .is_some_and(|t| empty_cases(t, &["exact_distance", "certified_bound"]))
    {
        return false;
    }
    let Some(rep) = type_field(ty, "representation") else {
        return false;
    };
    let Shape::Variant { cases, .. } = rep.shape() else {
        return false;
    };
    let computation = reported && cases.iter().any(|c| c.tag() == "binary64_computation");
    if cases.len() != 2 + usize::from(enclosed) + usize::from(computation)
        || cases.iter().any(|c| c.tag() == "enclosed_binary32") != enclosed
    {
        return false;
    }
    for c in cases {
        match c.tag() {
            "exact_rational" if leaf_type(c.payload_type(), crate::MATHEMATICAL_VALUE_ID) => (),
            tag @ ("binary32" | "enclosed_binary32" | "binary64_computation") => {
                let wide = tag == "binary64_computation";
                if wide
                    && (!computation
                        || !["program", "incoming"].iter().all(|name| {
                            type_field(c.payload_type(), name)
                                .is_some_and(|t| leaf_type(t, crate::BYTES_INFO_ID))
                        }))
                {
                    return false;
                }
                let Shape::Record { fields, .. } = c.payload_type().shape() else {
                    return false;
                };
                if fields.len() != if wide { 4 } else { 2 }
                    || !type_field(c.payload_type(), "target").is_some_and(|t| {
                        leaf_type(
                            t,
                            if wide {
                                crate::F64_INFO_ID
                            } else {
                                crate::F32_INFO_ID
                            },
                        )
                    })
                    || !type_field(c.payload_type(), "rounding").is_some_and(|t| {
                        empty_cases(
                            t,
                            &[
                                "nearest_ties_even",
                                "toward_zero",
                                "toward_positive",
                                "toward_negative",
                            ],
                        )
                    })
                {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

pub(super) fn has_computation(ty: &StructuredInfoType) -> bool {
    matches!(type_field(ty,"representation").map(StructuredInfoType::shape),
        Some(Shape::Variant{cases,..}) if cases.iter().any(|c|c.tag()=="binary64_computation"))
}
