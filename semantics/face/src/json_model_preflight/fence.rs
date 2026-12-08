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
        if matches!(self, Self::NativeFace) {
            match key {
                b"composition" => return native_face_composition(value),
                b"arguments" => return native_face_arguments(value),
                b"constraints" => return native_face_constraints(value),
                _ => {}
            }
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
            if key == b"configuration" {
                return native_label_configuration(value);
            }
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

// Native Mask Gears carry one bounded Text label and its checked Kind rule.
fn native_label_configuration(bytes: &[u8]) -> Result<(), JsonModelRefusal> {
    let refused = JsonModelRefusal::Unsupported;
    let bytes = skip_space(bytes.strip_prefix(b"[").ok_or(refused)?);
    if bytes.starts_with(b"]") {
        return Ok(());
    }
    let bytes =
        strip_tokens(bytes, &[b"{", br#""key""#, b":", br#""label""#, b","]).ok_or(refused)?;
    if let Some(label) = strip_tokens(
        bytes,
        &[br#""value""#, b":", b"{", br#""Text""#, b":", b"\""],
    ) {
        let length = label
            .iter()
            .take(conduit_core::MAXIMUM_DATA_LABEL_BYTES as usize + 1)
            .position(|byte| *byte == b'"')
            .ok_or(refused)?;
        let raw = &label[..length];
        if !raw.contains(&b'\\')
            && core::str::from_utf8(raw).is_ok_and(conduit_core::valid_data_label)
            && strip_tokens(&label[length + 1..], &[b"}", b"}", b"]"]).is_some()
        {
            return Ok(());
        }
    } else if strip_tokens(
        bytes,
        &[
            br#""default_value""#,
            b":",
            b"{",
            br#""Text""#,
            b":",
            br#""""#,
            b"}",
            b",",
            br#""rule""#,
            b":",
            b"{",
            br#""DataLabel""#,
            b":",
            b"{",
            br#""maximum""#,
            b":",
            b"128",
            b"}",
            b"}",
            b"}",
            b"]",
        ],
    )
    .is_some()
    {
        return Ok(());
    }
    Err(refused)
}

fn strip_tokens<'a>(mut bytes: &'a [u8], tokens: &[&[u8]]) -> Option<&'a [u8]> {
    for &token in tokens {
        bytes = skip_space(bytes).strip_prefix(token)?;
    }
    Some(bytes)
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
        bytes = after_delimited(bytes, b'[', b']').ok_or(refused)?;
        bytes = skip_space(bytes).strip_prefix(b"}").ok_or(refused)?;
        bytes = skip_space(bytes);
        if bytes.starts_with(b"]") {
            return Ok(());
        }
        bytes = bytes.strip_prefix(b",").ok_or(refused)?;
    }
}
fn after_delimited(bytes: &[u8], open: u8, close: u8) -> Option<&[u8]> {
    if !bytes.starts_with(&[open]) {
        return None;
    }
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
                byte if byte == open => depth += 1,
                byte if byte == close => {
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

// One native text argument is realizable. The regular scanner charges all
// nested cells and the Face/Scene check validates the actual argument contract.
fn native_face_arguments(bytes: &[u8]) -> Result<(), JsonModelRefusal> {
    let refused = JsonModelRefusal::Unsupported;
    let bytes = skip_space(bytes.strip_prefix(b"[").ok_or(refused)?);
    if bytes.starts_with(b"]") {
        return Ok(());
    }
    strip_tokens(after_delimited(bytes, b'{', b'}').ok_or(refused)?, &[b"]"])
        .map(|_| ())
        .ok_or(refused)
}

// Restrict the wire model to constraint variants with closed Scene wording.
// The shape census charges membership byte vectors and their outer table.
fn native_face_constraints(mut bytes: &[u8]) -> Result<(), JsonModelRefusal> {
    let refused = JsonModelRefusal::Unsupported;
    bytes = skip_space(bytes.strip_prefix(b"[").ok_or(refused)?);
    if bytes.starts_with(b"]") {
        return Ok(());
    }
    for _ in 0..conduit_core::MAX_VALUE_CONSTRAINTS {
        let variant = skip_space(bytes.strip_prefix(b"{").ok_or(refused)?);
        let value = [
            br#""ByteLength""#.as_slice(),
            br#""CanonicalMembership""#,
            br#""UnsignedRange""#,
            br#""SignedRange""#,
        ]
        .into_iter()
        .find_map(|tag| strip_tokens(variant, &[tag, b":"]))
        .ok_or(refused)?;
        let end = after_delimited(skip_space(value), b'{', b'}').ok_or(refused)?;
        bytes = skip_space(skip_space(end).strip_prefix(b"}").ok_or(refused)?);
        if bytes.starts_with(b"]") {
            return Ok(());
        }
        bytes = skip_space(bytes.strip_prefix(b",").ok_or(refused)?);
    }
    Err(refused)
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
            bytes = bytes.strip_prefix(b"\"").ok_or(refused)?;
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
