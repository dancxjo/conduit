//! Intrinsic role kinds preserve declaration identity through ordinary leaf validation.
use super::*;
use alloc::string::String;
use core::fmt::Write;
const PREFIX: &str = "quantity/role/";
pub fn quantity_role_info_id(
    family: QuantityFamilyDefinition,
    role: QuantityRole,
) -> Result<String, PhysicalDefinitionRefusal> {
    if !family.admits(role) {
        return Err(PhysicalDefinitionRefusal::InvalidRoles);
    }
    let mut result = String::from(PREFIX);
    for byte in family.identity() {
        write!(result, "{byte:02x}").expect("String write");
    }
    result.push('/');
    result.push_str(match role {
        QuantityRole::Linear => "linear",
        QuantityRole::Point => "point",
        QuantityRole::Delta => "delta",
    });
    result.push_str("@1");
    Ok(result)
}
pub fn parse_quantity_role_info_id(kind: &str) -> Option<([u8; 32], QuantityRole)> {
    let suffix = kind.strip_prefix(PREFIX)?;
    let bytes = suffix.as_bytes();
    if bytes.len() < 66 || bytes[64] != b'/' {
        return None;
    }
    fn hex(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            _ => None,
        }
    }
    let mut identity = [0; 32];
    for (index, item) in identity.iter_mut().enumerate() {
        *item = (hex(bytes[index * 2])? << 4) | hex(bytes[index * 2 + 1])?;
    }
    let role = match &suffix[65..] {
        "linear@1" => QuantityRole::Linear,
        "point@1" => QuantityRole::Point,
        "delta@1" => QuantityRole::Delta,
        _ => return None,
    };
    Some((identity, role))
}
pub const fn builtin_temperature_family() -> QuantityFamilyDefinition {
    BUILTIN_KELVIN.family()
}
pub fn temperature_delta_info_id() -> String {
    quantity_role_info_id(builtin_temperature_family(), QuantityRole::Delta)
        .expect("source-declared paired temperature role")
}

/// Canonical Angle coordinate comes from the source-declared default origin.
pub const fn builtin_angle_unit() -> crate::Unit {
    crate::Unit::from_definition(BUILTIN_ANGLE_DEFAULT_UNIT)
}

/// A display name from the generated built-in physical declarations only.
/// A canonical Kind may have other Source aliases; this does not recover their
/// spelling or imply a unit, numeric bound, or connection compatibility.
pub fn builtin_quantity_role_name(kind: &str) -> Option<&'static str> {
    unique_role_name(kind, BUILTIN_QUANTITY_ROLE_INFO_IDS)
}

fn unique_role_name<'a>(kind: &str, names: &'a [(&'a str, &'a str)]) -> Option<&'a str> {
    let mut matching = names.iter().filter(|(_, identity)| *identity == kind);
    let (name, _) = matching.next()?;
    matching.next().is_none().then_some(*name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_names_preserve_exact_roles_and_refuse_unknown_or_ambiguous() {
        assert_eq!(
            builtin_quantity_role_name(BUILTIN_FREQUENCY_INFO_ID),
            Some("Frequency")
        );
        assert_eq!(
            builtin_quantity_role_name(BUILTIN_DURATION_INFO_ID),
            Some("Duration")
        );
        assert_eq!(
            builtin_quantity_role_name(BUILTIN_TEMPERATURE_INFO_ID),
            Some("Temperature")
        );
        assert_eq!(
            builtin_quantity_role_name(BUILTIN_TEMPERATURE_DELTA_INFO_ID),
            Some("TemperatureDelta")
        );
        assert_ne!(
            BUILTIN_TEMPERATURE_INFO_ID,
            BUILTIN_TEMPERATURE_DELTA_INFO_ID
        );
        assert_eq!(builtin_quantity_role_name("value/quantity@1"), None);
        assert_eq!(builtin_quantity_role_name("value/tick@1"), None);
        assert_eq!(
            unique_role_name("same", &[("First", "same"), ("Second", "same")]),
            None
        );
    }
}
