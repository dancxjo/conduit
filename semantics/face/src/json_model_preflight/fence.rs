//! Narrow preparse fences for the two selected owning-model families.
//! Inspect raw keys and value prefixes without serde scratch or owned strings.
use super::super::JsonModelRefusal;

#[derive(Clone, Copy)]
pub(super) enum Grammar {
    Census,
    Face,
    NativeFace,
    GenericPlan,
    NativePlan,
}
const PLAN_EMPTY: &[&[u8]] = &[
    b"activations",
    b"activation_preparations",
    b"realization_backs",
    b"execution_regions",
    b"execution_fusions",
    b"states",
    b"shared_pools",
    b"configuration",
    b"realization_properties",
    b"realization_characteristics",
    b"terminal_transductions",
    b"pool_references",
    b"laws",
];
const PLAN_NULL: &[&[u8]] = &[b"protected", b"compute", b"content", b"resource"];
const FACE_EMPTY: &[&[u8]] = &[b"composition", b"constraints", b"arguments"];

impl Grammar {
    pub(super) fn check_field(self, key: &[u8], remaining: &[u8]) -> Result<(), JsonModelRefusal> {
        if matches!(self, Self::Census) {
            return Ok(());
        }
        // Canonical serde field names never contain escapes. Refuse escaped
        // keys before a borrowed-key deserializer could allocate scratch.
        if key.contains(&b'\\') {
            return Err(JsonModelRefusal::Unsupported);
        }
        let (empty, null) = match self {
            Self::Census => unreachable!(),
            Self::Face | Self::NativeFace => (FACE_EMPTY, &[][..]),
            Self::GenericPlan | Self::NativePlan => (PLAN_EMPTY, PLAN_NULL),
        };
        let value = skip_space(remaining);
        if matches!(self, Self::NativeFace) && key == b"composition" {
            return native_face_composition(value);
        }
        // A selected Line names its Base with a string newtype. A placement's
        // BaseProviderBinding is an owning record, which this model excludes.
        // Strings already have their own conservative census storage charge.
        if matches!(self, Self::GenericPlan)
            && key == b"base"
            && !value.starts_with(b"null")
            && !value.starts_with(b"\"")
        {
            return Err(JsonModelRefusal::Unsupported);
        }

        if matches!(self, Self::NativePlan) {
            if key == b"laws" {
                return native_laws(value);
            }
            if key == b"resource" {
                return Ok(());
            }
            if key == b"mobility" && !value.starts_with(b"\"HostLocal\"") {
                return Err(JsonModelRefusal::Unsupported);
            }
            if key == b"value_contract" && !value.starts_with(b"null") {
                return Err(JsonModelRefusal::Unsupported);
            }
        }
        if empty.contains(&key)
            && !value
                .strip_prefix(b"[")
                .is_some_and(|tail| skip_space(tail).starts_with(b"]"))
            || null.contains(&key) && !value.starts_with(b"null")
        {
            return Err(JsonModelRefusal::Unsupported);
        }
        Ok(())
    }
}
fn skip_space(bytes: &[u8]) -> &[u8] {
    let length = bytes
        .iter()
        .take_while(|byte| matches!(byte, b' ' | b'\n' | b'\r' | b'\t'))
        .count();
    &bytes[length..]
}

// Only this plain semantic-law variant has an owning receipt. The ordinary
// scanner still validates every nested JSON value and every protected field.
fn native_laws(mut bytes: &[u8]) -> Result<(), JsonModelRefusal> {
    let refused = JsonModelRefusal::Unsupported;
    bytes = skip_space(bytes).strip_prefix(b"[").ok_or(refused)?;
    if skip_space(bytes).starts_with(b"]") {
        return Ok(());
    }
    loop {
        bytes = skip_space(bytes).strip_prefix(b"{").ok_or(refused)?;
        bytes = skip_space(bytes)
            .strip_prefix(b"\"ResourcePorts\"")
            .ok_or(refused)?;
        bytes = skip_space(bytes).strip_prefix(b":").ok_or(refused)?;
        bytes = skip_space(bytes);
        if !bytes.starts_with(b"[") {
            return Err(refused);
        }
        bytes = after_array(bytes).ok_or(refused)?;
        bytes = skip_space(bytes).strip_prefix(b"}").ok_or(refused)?;
        bytes = skip_space(bytes);
        if bytes.starts_with(b"]") {
            return Ok(());
        }
        bytes = bytes.strip_prefix(b",").ok_or(refused)?;
    }
}
fn after_array(bytes: &[u8]) -> Option<&[u8]> {
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    for (at, byte) in bytes.iter().copied().enumerate() {
        if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
        } else {
            match byte {
                b'"' => quoted = true,
                b'[' => depth += 1,
                b']' => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        return Some(&bytes[at + 1..]);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

// Canonical native owner serialization orders the four relation fields. Only
// the two plain Home relations are admitted here. Canonical identity strings
// need no escapes; the owning decoder still validates their IDs and scope.
fn native_face_composition(bytes: &[u8]) -> Result<(), JsonModelRefusal> {
    let refused = JsonModelRefusal::Unsupported;
    let mut bytes = skip_space(bytes.strip_prefix(b"[").ok_or(refused)?);
    if bytes.starts_with(b"]") {
        return Ok(());
    }
    for _ in 0..2 {
        bytes = skip_space(bytes.strip_prefix(b"{").ok_or(refused)?);
        for key in [br#""identity""#.as_slice(), br#""source""#, br#""target""#] {
            bytes = skip_space(bytes.strip_prefix(key).ok_or(refused)?);
            bytes = skip_space(bytes.strip_prefix(b":").ok_or(refused)?);
            bytes = bytes.strip_prefix(&[b'"']).ok_or(refused)?;
            let length = bytes
                .iter()
                .take(crate::MAX_FACE_ID_BYTES + 1)
                .position(|byte| *byte == b'"')
                .ok_or(refused)?;
            if bytes[..length].contains(&b'\\') {
                return Err(refused);
            }
            bytes = skip_space(&bytes[length + 1..]);
            bytes = skip_space(bytes.strip_prefix(b",").ok_or(refused)?);
        }
        bytes = skip_space(bytes.strip_prefix(br#""kind""#).ok_or(refused)?);
        bytes = skip_space(bytes.strip_prefix(b":").ok_or(refused)?);
        bytes = skip_space(
            bytes
                .strip_prefix(br#""Subordinate""#)
                .or_else(|| bytes.strip_prefix(br#""Associate""#))
                .ok_or(refused)?,
        );
        bytes = skip_space(bytes.strip_prefix(b"}").ok_or(refused)?);
        if bytes.starts_with(b"]") {
            return Ok(());
        }
        bytes = skip_space(bytes.strip_prefix(b",").ok_or(refused)?);
    }
    Err(refused)
}
