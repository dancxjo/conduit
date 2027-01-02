//! The checked Native declarations own the wire shape and its refinements.
use super::*;
use conduit_core::{
    StructuredInfoType as Type, StructuredInfoTypeShape as Shape, StructuredInfoValue as Value,
};
use conduit_plot::{
    rust_binding::*, CheckedNativeType, CheckedSyntaxDocument, KindSignature, ProfileCatalog,
    StartupCatalog,
};

pub(super) struct Schema(CheckedSyntaxDocument);
impl Schema {
    pub(super) fn new() -> Result<Self, ListError> {
        let syntax = conduit_plot::parse_syntax_document(include_str!(
            "../../../../../semantics/data/document-list.conduit"
        ));
        conduit_plot::check_syntax_document(&syntax, &StartupCatalog::new())
            .map(Self)
            .map_err(|e| ListError::Schema(e.message))
    }
    fn native(&self, name: &str) -> Result<&CheckedNativeType, ListError> {
        self.0
            .native_types
            .iter()
            .find(|n| n.name == name)
            .ok_or(ListError::Shape)
    }
    pub(super) fn kind(&self) -> Result<Kind, ListError> {
        let port = |id: &str, name, direction| -> Result<_, ListError> {
            Ok(PortDescriptor {
                port_id: id.into(),
                value_kind: self
                    .native(name)?
                    .value_type
                    .profile()?
                    .value_kind()
                    .clone(),
                direction,
                temporal: PortTemporal::Flow { closes: true },
                abnormal_kind: None,
            })
        };
        Ok(Kind {
            kind_id: KIND.into(),
            kind_contract_revision: LIST_CALL.into(),
            startup_parameters: vec![],
            shorthand: None,
            configuration: vec![],
            semantic_laws: vec![],
            inputs: vec![port(
                "request",
                "DocumentListRequest",
                PortDirection::Input,
            )?],
            outputs: vec![port("listing", "DocumentListing", PortDirection::Output)?],
            limits: CapabilityLimits {
                max_active_instances: 1,
                max_queue_items: 1,
                max_queue_bytes: MAX_OUTPUT,
            },
        })
    }
    pub(super) fn open_kind(&self) -> Result<Kind, ListError> {
        let mut kind = self.kind()?;
        kind.kind_id = OPEN_KIND.into();
        kind.kind_contract_revision = OPEN_CALL.into();
        kind.inputs[0].value_kind = self
            .native("DocumentOpenRequest")?
            .value_type
            .profile()?
            .value_kind()
            .clone();
        kind.outputs[0].port_id = "opened".into();
        kind.outputs[0].value_kind = data_reference_kind(&kind_id("value/text"));
        Ok(kind)
    }
    pub(super) fn create_kind(&self) -> Result<Kind, ListError> {
        let mut kind = self.open_kind()?;
        kind.kind_id = CREATE_KIND.into();
        kind.kind_contract_revision = CREATE_CALL.into();
        kind.inputs[0].value_kind = self
            .native("DocumentCreateRequest")?
            .value_type
            .profile()?
            .value_kind()
            .clone();
        kind.outputs[0].port_id = "created".into();
        Ok(kind)
    }
    pub(super) fn create_request(
        &self,
        root: &Membership,
        name: &str,
        origin: &str,
        document: &str,
        edit: conduit_semantic_catalog::TextDocument<'_>,
    ) -> Result<Box<[u8]>, ListError> {
        let revision = edit.revision.to_string();
        let content = std::str::from_utf8(edit.text).map_err(|_| ListError::Shape)?;
        self.encode("DocumentCreateRequest", 1536, |key, ty| {
            text(
                ty,
                match key {
                    "scope" => &root.scope,
                    "revision" => &root.revision,
                    "origin" => origin,
                    "document" => document,
                    "name" => name,
                    "edit" => &revision,
                    "content" => content,
                    _ => return Err(ListError::Shape),
                },
            )
        })
    }
    pub(super) fn selector(
        &self,
        document: &str,
        s: &Selection<'_>,
    ) -> Result<Box<[u8]>, ListError> {
        self.encode("DocumentOpenRequest", 1536, |key, ty| {
            text(
                ty,
                match key {
                    "document" => document,
                    "scope" => s.scope,
                    "revision" => s.revision,
                    "entry" => s.entry,
                    "name" => s.name,
                    _ => return Err(ListError::Shape),
                },
            )
        })
    }
    fn encode(
        &self,
        name: &str,
        maximum: u32,
        build: impl Fn(&str, &Type) -> Result<Value, ListError>,
    ) -> Result<Box<[u8]>, ListError> {
        let native = self.native(name)?;
        let bytes = record(&native.value_type, build)?.canonical_bytes()?;
        if bytes.len() > maximum as usize {
            return Err(ListError::ByteBound);
        }
        let mut admission = PreparedNativeAdmission::new(
            &self.0,
            &native.identity,
            PreparedNativeBounds {
                canonical_bytes: bytes.len(),
                scopes: 128,
                invariants: 128,
                contracts: 128,
            },
        )
        .map_err(|_| ListError::Shape)?;
        admission.begin(&bytes).map_err(|_| ListError::Shape)?;
        while admission.step().map_err(|_| ListError::Shape)? != PreparedNativeProgress::Admitted {}
        Ok(bytes.into_boxed_slice())
    }
    pub(super) fn packets(
        &self,
        scope: &str,
        revision: &str,
        entries: &[directory::Entry],
        maximum: u32,
    ) -> Result<Packets, ListError> {
        let identity = |field: &str, ty: &Type| match field {
            "scope" => text(ty, scope),
            "revision" => text(ty, revision),
            _ => Err(ListError::Shape),
        };
        let request = self.encode("DocumentListRequest", 1536, identity)?;
        let reply = self.encode("DocumentListing", maximum, |field, ty| {
            if field != "members" {
                return identity(field, ty);
            }
            let Shape::Sequence { element, .. } = ty.shape() else {
                return Err(ListError::Shape);
            };
            let mut members = Vec::with_capacity(entries.len());
            for entry in entries {
                let observed = entry.observed_kind()?;
                let name = entry.name.to_str().map_err(|_| ListError::InvalidName)?;
                if name.contains('\\') || name.chars().any(char::is_control) {
                    return Err(ListError::InvalidName);
                }
                members.push(record(element, |key, ty| match key {
                    "entry" => text(ty, &entry.id.0),
                    "name" => text(ty, name),
                    "observed" => {
                        let Shape::Variant { cases, .. } = ty.shape() else {
                            return Err(ListError::Shape);
                        };
                        let case = cases
                            .iter()
                            .find(|c| c.tag() == observed)
                            .ok_or(ListError::Shape)?;
                        Ok(Value::variant(
                            ty.clone(),
                            observed,
                            Value::leaf(case.payload_type().clone(), vec![])?,
                        )?)
                    }
                    _ => Err(ListError::Shape),
                })?);
            }
            Ok(Value::sequence(ty.clone(), members)?)
        })?;
        Ok(Packets { request, reply })
    }
}
fn text(ty: &Type, s: &str) -> Result<Value, ListError> {
    Ok(Value::leaf(ty.clone(), s.as_bytes().to_vec())?)
}
fn record(
    ty: &Type,
    build: impl Fn(&str, &Type) -> Result<Value, ListError>,
) -> Result<Value, ListError> {
    let Shape::Record { fields, .. } = ty.shape() else {
        return Err(ListError::Shape);
    };
    let mut values = Vec::with_capacity(fields.len());
    for f in fields {
        values.push(StructuredFieldValue::new(
            f.name(),
            build(f.name(), f.value_type())?,
        )?);
    }
    Ok(Value::record(ty.clone(), values)?)
}

/// Declare the portable Fore even on a Host without a selected root.
pub fn declare(
    startup: &mut StartupCatalog,
    profiles: &mut ProfileCatalog,
) -> Result<(), ListError> {
    let schema = Schema::new()?;
    let mut next = startup.clone();
    let mut kinds = profiles.clone();
    for native in &schema.0.native_types {
        let owner = check_prepared_decode_native(
            &schema.0,
            native.identity.as_str(),
            &native.value_type.canonical_bytes()?,
            &native.value_contracts,
            &native.invariants,
        )
        .map_err(|_| ListError::Shape)?;
        next.insert_checked_native_type(native.name.clone(), owner)
            .map_err(|_| ListError::Shape)?;
    }
    for kind in [schema.kind()?, schema.open_kind()?, schema.create_kind()?] {
        let id = kind.kind_id.as_str();
        next.insert(KindSignature {
            kind: id.into(),
            startup_parameters: vec![],
        })
        .map_err(|e| ListError::Schema(e.to_string()))?;
        next.insert_fore(id, kind.checked_front())
            .map_err(|e| ListError::Schema(e.to_string()))?;
        kinds
            .insert_kind(kind)
            .map_err(|e| ListError::Schema(e.to_string()))?;
    }
    *startup = next;
    *profiles = kinds;
    Ok(())
}
