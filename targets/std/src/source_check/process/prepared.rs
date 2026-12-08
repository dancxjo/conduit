//! Only actual completed process outputs enter this preparation path.
use super::*;
use crate::source_check::{requests, PreparedSourceChecker, SourceCheckPreparationBounds};
impl PreparedSourceChecker {
    /// Reuses the existing immutable provider. The caller independently owns
    /// Source grants, selected artifact and Root metadata/admission workspace.
    /// The supplied schema is an already prepared checked declaration; nothing
    /// here restores a compiler owner from a copied report or creates a grant.
    pub fn from_process_outputs(
        schema: &SourceCheckNativeSchema,
        outputs: &[SourceCheckProcessOutput],
        bounds: SourceCheckPreparationBounds,
        control: &crate::RunControl,
    ) -> Result<Self, String> {
        let checkpoint = || {
            if control.stop_requested() {
                Err("Source-check preparation cancelled".into())
            } else {
                Ok(())
            }
        };
        checkpoint()?;
        Self::validate_bounds(outputs.len(), bounds)?;
        let mut builder = requests::Builder::new(outputs.len());
        for output in outputs {
            checkpoint()?;
            let request = schema
                .encode_request(output.request(), bounds.request_bytes as usize)
                .map_err(|error| format!("process request: {error:?}"))?;
            schema
                .admit_reply(output.canonical_bytes(), bounds.report_bytes as usize)
                .map_err(|error| format!("process reply: {error:?}"))?;
            correlate(&request, output.canonical_bytes())?;
            builder.push(&request, output.canonical_bytes())?;
        }
        Self::assemble(schema, builder, bounds, checkpoint)
    }
}

fn correlate(request: &[u8], reply: &[u8]) -> Result<(), String> {
    use conduit_core::validate_canonical_structured_value as validate;
    let request = validate(request).map_err(|e| format!("request shape: {e:?}"))?;
    let reply = validate(reply).map_err(|e| format!("reply shape: {e:?}"))?;
    // A refused preparation cannot establish a current Source/context scope.
    // Runtime stale/context refusals remain the existing provider's responsibility.
    let report = reply
        .variant_payload("checked")
        .map_err(|e| format!("reply variant: {e:?}"))?
        .ok_or("process did not establish a prepared Source context")?;
    for (given, wanted) in [
        ("snapshot", "snapshot"),
        ("context", "context"),
        ("requested_entry", "entry"),
        ("limits", "limits"),
    ] {
        let given = report
            .record_field(given)
            .map_err(|e| format!("report field: {e:?}"))?
            .ok_or("report field absent")?;
        let wanted = request
            .record_field(wanted)
            .map_err(|e| format!("request field: {e:?}"))?
            .ok_or("request field absent")?;
        if given.value_node() != wanted.value_node() {
            return Err("process report differs from its exact request".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_plot::{
        CanonicalBackCatalog, CheckContextRevision, ProfileCatalog, SourceCheckLimits,
        StartupCatalog,
    };

    #[test]
    fn specialization_accepts_only_completed_replies_from_the_exact_selected_input() {
        let schema = SourceCheckNativeSchema::prepare().unwrap();
        let context = CheckContextRevision {
            grammar_edition: "conduitese-v1".into(),
            catalog: "fixture".into(),
            kinds_fores: "fixture".into(),
            types_laws: "fixture".into(),
            backs: "empty@1".into(),
        };
        let source = "plot hello { first: unselected/kind }";
        let context = SourceCheckContext::new(
            context,
            StartupCatalog::new(),
            ProfileCatalog::new(),
            CanonicalBackCatalog::new(),
        )
        .unwrap();
        let mut projection =
            SourceCheckProjection::new("local-source", 1, source, context).unwrap();
        let request = SourceCheckRequest {
            snapshot: projection.snapshot().clone(),
            context: projection.context().clone(),
            entry: "hello".into(),
            limits: SourceCheckLimits::default(),
        };
        let report = projection.project(&request).unwrap();
        let bytes = schema
            .encode_reply(SourceCheckReply::Checked(&report), MAXIMUM_REPLY_BYTES)
            .unwrap();
        let same = schema.encode_request(&request, 16384).unwrap();
        correlate(&same, &bytes).unwrap();
        let wrong_request = [
            SourceCheckRequest {
                entry: "other".into(),
                ..request.clone()
            },
            SourceCheckRequest {
                snapshot: conduit_plot::SourceSnapshotRevision {
                    generation: 2,
                    ..request.snapshot.clone()
                },
                ..request.clone()
            },
            SourceCheckRequest {
                limits: SourceCheckLimits {
                    diagnostics: 1,
                    ..request.limits
                },
                ..request.clone()
            },
            SourceCheckRequest {
                context: CheckContextRevision {
                    catalog: "foreign".into(),
                    ..request.context.clone()
                },
                ..request
            },
        ];
        for request in wrong_request {
            let request = schema.encode_request(&request, 16384).unwrap();
            assert!(correlate(&request, &bytes).is_err());
        }
        let refused = schema
            .encode_reply(SourceCheckReply::NotPrepared, MAXIMUM_REPLY_BYTES)
            .unwrap();
        assert!(correlate(&same, &refused).is_err());
    }
}
