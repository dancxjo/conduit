//! Flat document wording census; all sizes are UTF-8 byte upper bounds.
use super::*;
use conduit_face::FaceActionAvailability;

pub(super) struct Census {
    pub clauses: usize,
    pub detail_bytes: usize,
    pub primary_items: usize,
    pub primary_bytes: usize,
    pub format_scratch: usize,
    pub arguments: usize,
    pub input: usize,
}
fn name(face: &Face, id: &str) -> Result<usize> {
    face.subjects
        .iter()
        .find(|s| s.identity == id)
        .map(|s| s.name.len())
        .ok_or(NativeSceneMemoryRefusal::Unsupported)
}
pub(super) fn census(face: &Face, localized_weather: bool, structure: bool) -> Result<Census> {
    let arguments = face.actions.iter().try_fold(0, |count, action| {
        if action.arguments.len() > usize::from(structure) {
            return Err(NativeSceneMemoryRefusal::Unsupported);
        }
        add(count, action.arguments.len())
    })?;
    let clauses = sum([
        face.subjects.len(),
        face.relationships.len(),
        face.composition.len(),
        face.properties.len(),
        face.text.len(),
        face.actions.len(),
        arguments,
        face.disclosures.len(),
        face.temporal_references.len(),
        face.temporal_facts.len(),
    ])?;
    if clauses > conduit_face::MAX_FACE_UTTERANCE_CLAUSES {
        return Err(NativeSceneMemoryRefusal::Unsupported);
    }
    let mut detail = 0;
    let mut primary = 0;
    let mut largest_value = 0;
    let mut largest_role = 0;
    let mut contract_scratch = 0;
    let mut input = 0;
    for s in &face.subjects {
        let role = match &s.role {
            FaceRole::Semantic(k) => add("Role ".len(), k.as_str().len())?,
            _ => "Manifestation".len(),
        };
        largest_role = largest_role.max(role);
        detail = add(detail, sum([role, s.name.len(), ": .".len()])?)?;
        primary = add(primary, add(s.name.len(), "Incomplete · ".len())?)?;
    }
    for r in &face.relationships {
        let kind = match &r.kind {
            conduit_face::FaceRelationshipKind::Semantic(k) => k.as_str().len(),
            _ => 0,
        };
        detail = add(
            detail,
            sum([
                name(face, &r.source)?,
                name(face, &r.target)?,
                kind,
                " has relationship  to .".len(),
            ])?,
        )?;
    }
    for relation in &face.composition {
        let framing = match relation.kind {
            FaceCompositionKind::Subordinate => " supports .".len(),
            FaceCompositionKind::Associate => "Consider  in connection with .".len(),
            _ => return Err(NativeSceneMemoryRefusal::Unsupported),
        };
        detail = add(
            detail,
            sum([
                name(face, &relation.source)?,
                name(face, &relation.target)?,
                framing,
            ])?,
        )?;
    }
    let mut typed = 0;
    // A quantity decimal has at most39 coefficient digits,256 inserted zeros,
    // sign/decimal framing, and a128-byte Unit symbol. Other typed wording is
    // the bounded Kind identity plus a decimal byte count and literal suffix.
    let quantity = 40 + 256 + 2 + conduit_core::DEFINITION_NAME_BYTES + 1;
    for p in &face.properties {
        let value = match &p.value {
            FacePropertyValue::Identity(s) => add("identity ".len(), s.len())?,
            FacePropertyValue::BaseImplementationId(s) => {
                add("base implementation ".len(), s.as_str().len())?
            }
            FacePropertyValue::Text(s) => add(mul(s.len(), 6)?, "text \"\"".len())?,
            FacePropertyValue::Count(_) => 20 + "count ".len(),
            FacePropertyValue::Signed(_) => 20 + "signed value ".len(),
            FacePropertyValue::Flag(_) => "flag false".len(),
            FacePropertyValue::Content(_) => {
                2 * conduit_core::MAXIMUM_RESOURCE_REFERENCE_IDENTITY_BYTES
                    + 2 * 20
                    + "bounded content of profile , access class ,  bytes, and  items".len()
            }
            FacePropertyValue::TypedValue { contract, .. } => {
                typed += 1;
                let value = quantity
                    .max(contract.value_kind.as_str().len() + 20 + ":  canonical bytes".len());
                primary = add(primary, sum([p.name.len(), value, ": ".len()])?)?;
                value
            }
            FacePropertyValue::ValueContract(contract) => {
                let wording = contracts::wording(contract)?;
                contract_scratch = contract_scratch.max(wording.scratch);
                sum([
                    wording.bytes,
                    contract.value_kind.as_str().len(),
                    10,
                    "a value contract of kind  permitting at most  bytes: ".len(),
                ])?
            }
        };
        largest_value = largest_value.max(value);
        detail = add(
            detail,
            sum([
                name(face, &p.subject)?,
                p.name.len(),
                value,
                " has property : .".len(),
            ])?,
        )?;
    }
    for t in &face.text {
        detail = add(detail, t.text.len())?;
        primary = add(primary, t.text.len())?;
    }
    for d in &face.disclosures {
        detail = add(
            detail,
            add(name(face, &d.subject)?, "Exact provenance: .".len())?,
        )?;
    }
    for a in &face.actions {
        let availability = match &a.availability {
            FaceActionAvailability::Available => 0,
            FaceActionAvailability::Unavailable {
                reason_code,
                explanation,
            }
            | FaceActionAvailability::Refused {
                reason_code,
                explanation,
            } => add(reason_code.len(), explanation.len())?,
        };
        detail = add(
            detail,
            sum([
                a.name.len(),
                name(face, &a.target)?,
                availability,
                "Unavailable action: , for . Reason : ".len(),
            ])?,
        )?;
        primary = add(
            primary,
            sum([
                a.name.len(),
                availability,
                " · View only on this host · Unavailable:  ()".len(),
            ])?,
        )?;
        if let [argument] = a.arguments.as_slice() {
            let wording = contracts::wording(&argument.contract)?;
            input = input.max(contracts::argument_input(argument)?);
            contract_scratch = contract_scratch.max(wording.scratch);
            detail = add(
                detail,
                sum([
                    a.name.len(),
                    argument.value_name.len(),
                    argument.contract.value_kind.as_str().len(),
                    wording.bytes,
                    10,
                    "For action , the argument  has kind  and permits at most  bytes: .".len(),
                ])?,
            )?;
            // The editor hint can join the same finite set, or display
            // a shorter input prompt. Its field preview is frame workspace.
            primary = add(
                primary,
                sum([argument.value_name.len(), wording.bytes, 64])?,
            )?;
        }
    }
    for reference in &face.temporal_references {
        detail=add(detail,sum([reference.identity.len(),reference.instant.clock_basis.as_str().len(),
            3*40,"Time reference  is tick  on  at InternationalAtomic scale, resolution  ticks, uncertainty  ticks.".len()])?)?;
    }
    for fact in &face.temporal_facts {
        detail = add(
            detail,
            sum([
                name(face, &fact.subject)?,
                fact.source.clock_basis.as_str().len(),
                fact.reference.len(),
                fact.sign_id.as_ref().map_or(0, |s| s.as_str().len()),
                3 * 40,
                " was observed at tick  on . Between  and  ticks before relative to ; Sign .".len(),
            ])?,
        )?;
    }
    let mut weather_items = 0;
    if localized_weather {
        for subject in &face.subjects {
            if !matches!(&subject.role, FaceRole::Semantic(kind) if kind.as_str() == "weather/conditions")
            {
                continue;
            }
            let wording_bytes = face
                .properties
                .iter()
                .filter(|property| {
                    property.subject == subject.identity
                        && matches!(
                            property.name.as_str(),
                            "location" | "conditions" | "attribution"
                        )
                })
                .try_fold(0, |bytes, property| match &property.value {
                    FacePropertyValue::Text(text) => add(bytes, text.len()),
                    _ => Ok(bytes),
                })?;
            // One converted coordinate (at most 39 i128 digits), stale wording
            // and the provider label. Existing source rows remain charged.
            let framing =
                39 + "Last reported for : -0. °F, . Weather is out of date.Weather source: .".len();
            primary = add(primary, add(wording_bytes, framing)?)?;
            weather_items = add(weather_items, 2)?;
        }
    }
    let primary_items = sum([
        weather_items,
        face.subjects.len(),
        face.text.len(),
        mul(typed, 2)?,
        face.actions.len(),
        arguments,
    ])?;
    // At Info subjects the typed value and its label are two separate items.
    // Their sum is no larger than the combined label/value bound above.
    if detail > layout::MAX_DOCUMENT_BYTES || primary > layout::MAX_DOCUMENT_BYTES {
        return Err(NativeSceneMemoryRefusal::Unsupported);
    }
    let format_scratch = sum([
        contract_scratch,
        string_capacity(largest_role, 1)?,
        string_capacity(largest_value, 1)?,
        // Quantity's digits, optional zero run, expanded decimal and Unit string.
        string_capacity(40, 1)?,
        256,
        string_capacity(40 + 256 + 2, 1)?,
        string_capacity(conduit_core::DEFINITION_NAME_BYTES, 1)?,
        // Temporal relation and optional Sign suffix coexist with final wording.
        string_capacity(2 * 40 + "Between  and  ticks before".len(), 1)?,
        string_capacity(conduit_face::MAX_FACE_ID_BYTES + "; Sign ".len(), 1)?,
        // Stable sort compares two newly formatted relationship-kind keys.
        2 * (2 * conduit_face::MAX_FACE_ID_BYTES + 8),
    ])?;
    Ok(Census {
        clauses,
        detail_bytes: detail,
        primary_items,
        primary_bytes: primary,
        format_scratch,
        arguments,
        input,
    })
}
