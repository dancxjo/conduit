//! Schema-driven rendering for retained product truth.

use conduit_observatory::{build_report, render_text_report};
use std::{fmt::Write as _, path::Path};

mod arithmetic;
mod projection;

pub(crate) const MAX_ARTIFACT_BYTES: usize = 8 * 1024 * 1024;
const BODY_BIOGRAPHY_SCHEMA: &str = "conduit.body/biography-evidence@2";

pub(crate) fn inspect(path: &Path) -> Result<String, String> {
    if path.extension().and_then(std::ffi::OsStr::to_str) == Some("conduit") {
        return inspect_plot(path);
    }
    let bytes = read_bounded(path)?;
    if bytes.starts_with(b"CPE") {
        return projection::render(&bytes);
    }
    inspect_json(path, &bytes)
}

pub(crate) fn replay(
    path: &Path,
    inputs: &Path,
    index: u16,
    maximum: Option<u64>,
    consumer_limit: Option<&str>,
) -> Result<String, String> {
    let bytes = read_bounded(path)?;
    let limit = consumer_limit
        .map(|s| {
            if s.len() > 1024 {
                return Err("consumer limit exceeds numerical literal bound".to_string());
            }
            conduit_core::Quantity::parse_plot_literal(s)
                .map_err(|e| format!("consumer limit {e:?}"))
        })
        .transpose()?;
    let verified = crate::numerical_run::inputs::replay(
        &read_bounded(inputs)?,
        index,
        &bytes,
        maximum,
        limit,
    )?;
    let rendered = projection::render_verified(&bytes)?;
    Ok(format!("{verified}\n{rendered}"))
}

fn read_bounded(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let read_error = |error| format!("read inspection artifact {}: {error}", path.display());
    let mut file = std::fs::File::open(path).map_err(read_error)?;
    let mut bytes = Vec::new();
    file.by_ref()
        .take(3)
        .read_to_end(&mut bytes)
        .map_err(read_error)?;
    let evidence = bytes == b"CPE";
    let bound = if evidence {
        conduit_core::projection::MAX_PROJECTION_EVIDENCE_BYTES
    } else {
        MAX_ARTIFACT_BYTES
    };
    // A single excess byte distinguishes oversize from a valid prefix. Do
    // not rely on metadata or buffer an unbounded file before admission.
    file.take((bound + 1 - bytes.len()) as u64)
        .read_to_end(&mut bytes)
        .map_err(read_error)?;
    if bytes.len() > bound {
        return Err(if evidence {
            "projection evidence exceeds the 1 MiB framing bound"
        } else {
            "inspection artifact exceeds the 8 MiB product bound"
        }
        .into());
    }
    Ok(bytes)
}

fn inspect_plot(path: &Path) -> Result<String, String> {
    let source = crate::plot_source::load(path)?;
    let type_view = crate::source_expansion::render_source(&source, false)?;
    if source.syntax.plots.is_empty() {
        return Ok(type_view);
    }
    let plot = source.expand_entry_for_inspection()?;
    let mut rendered = format!(
        "Plot {}\nsource {}\nchecked {}\nexpanded {}\ngears {}\nconnections {}\nshared pools {}\n",
        plot.name,
        plot.source_document_id.as_str(),
        plot.checked_plot_id.as_str(),
        plot.expanded_plot_id.as_str(),
        plot.gears.len(),
        plot.connections.len(),
        plot.shared_pools.len(),
    );
    if !source.syntax.types.is_empty()
        || source
            .syntax
            .uses
            .iter()
            .any(|import| source.startup.typed_literal_family(&import.path).is_some())
    {
        rendered.push_str(&type_view);
    }
    arithmetic::render(&plot, &mut rendered);
    Ok(rendered)
}

fn inspect_json(path: &Path, bytes: &[u8]) -> Result<String, String> {
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("decode inspection artifact {}: {error}", path.display()))?;
    let schema = value
        .get("schema")
        .and_then(serde_json::Value::as_str)
        .ok_or("inspection artifact does not identify its schema")?;
    match schema {
        crate::route_artifact::SCHEMA => crate::route_artifact::inspect(bytes),
        crate::numerical_run::inputs::SCHEMA => crate::numerical_run::inputs::inspect(bytes),
        conduit_observatory::SNAPSHOT_SCHEMA => inspect_report(bytes),
        conduit_observatory::PLAN_ARTIFACT_SCHEMA => inspect_plan(bytes),
        conduit_observatory::PLAY_ARTIFACT_SCHEMA => inspect_play(bytes),
        conduit_observatory::SIGN_ARTIFACT_SCHEMA => inspect_sign(bytes),
        BODY_BIOGRAPHY_SCHEMA => inspect_body(bytes),
        crate::durable_host::INSTALL_SCHEMA => crate::durable_host::inspect_installation(path),
        _ => Err(format!("inspection does not yet support schema {schema}")),
    }
}

fn inspect_plan(bytes: &[u8]) -> Result<String, String> {
    let artifact: conduit_observatory::PlanArtifact =
        serde_json::from_slice(bytes).map_err(|error| format!("decode Plan artifact: {error}"))?;
    conduit_observatory::validate_plan_artifact(&artifact)?;
    let placement_count = artifact
        .plan
        .fragments
        .iter()
        .map(|fragment| fragment.placements.len())
        .sum::<usize>();
    let connection_count = artifact
        .plan
        .fragments
        .iter()
        .map(|fragment| fragment.connections.len())
        .sum::<usize>();
    let mut report = format!(
        "Plan {}\nsource {}\nchecked {}\nexpanded {}\ncompletion {:?}\nfragments {}\nplacements {}\nconnections {}\n",
        artifact.plan.plan_id.as_str(),
        artifact.plan.source_document_id.as_str(),
        artifact.plan.checked_plot_id.as_str(),
        artifact.plan.expanded_plot_id.as_str(),
        artifact.plan.completion_policy,
        artifact.plan.fragments.len(),
        placement_count,
        connection_count,
    );
    for entry in &artifact.plan.activations {
        use conduit_core::PlannedActivationEntry;
        let (id, mode, limits) = match entry {
            PlannedActivationEntry::Unary(entry) => (&entry.activation_id, "unary", &entry.limits),
            PlannedActivationEntry::Fold(entry) => (&entry.activation_id, "fold", &entry.limits),
            PlannedActivationEntry::Scan(entry) => (&entry.activation_id, "scan", &entry.limits),
        };
        writeln!(
            report,
            "activation {id} ({mode}) maximum items {}, active {}, queue {} items / {} bytes",
            limits.maximum_items,
            limits.maximum_active,
            limits.maximum_queue_items,
            limits.maximum_queue_bytes,
        )
        .expect("writing to String");
    }
    // Standalone inspection is separately bounded, not a promise that every
    // hypothetical remote or much larger Plan can be replayed in an inspector.
    let numerical = || {
        artifact
            .plan
            .fragments
            .iter()
            .flat_map(|fragment| &fragment.placements)
            .filter(|gear| {
                gear.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_REALIZE_KIND
            })
    };
    if numerical().take(33).count() > 32 {
        return Err("numerical Plan inspection exceeds 32 closed-certificate placements".into());
    }
    for gear in numerical() {
        render_numerical_demand(gear, &mut report)?;
    }
    let mut count = 0;
    for fragment in &artifact.plan.fragments {
        for gear in &fragment.placements {
            if gear.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_FACE_KIND {
                validate_numerical_face(gear)?;
            }
        }
        let verified = conduit_planner::validate_numerical_consumer_fragment(fragment)
            .map_err(|why| why.to_string())?;
        count += verified.len();
        if count > 32 {
            return Err("numerical consumer inspection exceeds 32 routed demands".into());
        }
        for evidence in verified {
            writeln!(report,"numerical consumer demand verified consuming gear {} via Cord {} producer {} cumulative absolute limit {} independently certified error {} cumulative work {} certificate backing {} bytes physical placement {}",evidence.consumer.as_str(),evidence.connection_id.as_str(),evidence.producer.as_str(),numerical_ratio(evidence.cumulative_error),numerical_ratio(evidence.certified_error),evidence.admitted_work,evidence.admitted_backing,evidence.producer_placement.as_str()).unwrap();
        }
    }
    Ok(report)
}

// A structurally resealed Plan can copy an arbitrary revision/Fore. For this
// known Kind, appraise against the exact reviewed historic or current contract;
// this is independent semantic replay, not authentication of Source or Host.
fn validate_numerical_face(gear: &conduit_core::PlannedGear) -> Result<(), String> {
    use conduit_core::*;
    use conduit_semantic_catalog::*;
    let contract = match gear.kind_contract_revision.as_str() {
        "numeric-result/face@1" => {
            // This is precisely the published @1 builder (before the demand
            // startup field and routing law were introduced).
            let mut kind =
                structured_face_semantic_contract("NumericalResult", &numerical_result_type());
            kind.kind_id = kind_id(NUMERICAL_FACE_KIND);
            kind.kind_contract_revision = "numeric-result/face@1".into();
            if gear.configuration.len() != 1 {
                return Err(
                    "historic numerical Face must have just its label, without demand".into(),
                );
            }
            face_data_label(&gear.configuration)?;
            kind
        }
        "numeric-result/face@2" => numerical_face_semantic_contract(),
        _ => return Err("unrecognized numerical consuming Face revision".into()),
    };
    if gear.semantic_contract != contract.semantic_contract()
        || gear.inputs != contract.inputs
        || gear.outputs != contract.outputs
    {
        return Err("numeric consuming Face differs from its checked demand Fore".into());
    }
    if gear.kind_contract_revision.as_str() == "numeric-result/face@2" {
        numerical_face_demand_configuration(
            &gear.configuration,
            &mut ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK),
        )?;
    }
    Ok(())
}

#[inline(never)]
fn render_numerical_demand(
    gear: &conduit_core::PlannedGear,
    report: &mut String,
) -> Result<(), String> {
    use conduit_core::*;
    let required_kind = match gear.kind_contract_revision.as_str() {
        conduit_semantic_catalog::NUMERICAL_REALIZE_LEGACY_REVISION => {
            conduit_semantic_catalog::numerical_realize_legacy_semantic_contract()
        }
        conduit_semantic_catalog::NUMERICAL_REALIZE_REVISION => {
            conduit_semantic_catalog::numerical_realize_semantic_contract()
        }
        _ => return Err("unrecognized numerical realization revision".into()),
    };
    if gear.semantic_contract != required_kind.semantic_contract()
        || gear.inputs != required_kind.inputs
        || gear.outputs != required_kind.outputs
    {
        return Err("numeric Plan Fore differs from reviewed numerical contract".into());
    }
    let mut work = ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK);
    let (request, demand) = conduit_semantic_catalog::numerical_realize_configuration(
        gear.kind_contract_revision.as_str(),
        &gear.configuration,
        &mut work,
    )?;
    if !valid_realization_properties(&gear.realization_properties) {
        return Err("invalid numerical Plan properties".into());
    }
    let property = gear
        .realization_properties
        .iter()
        .find(|p| *p.profile() == numerical_realization_profile())
        .ok_or("numeric Plan certificate missing")?;
    let prepared = PreparedNumericalRealization::from_property(property, &mut work)
        .map_err(|why| format!("numeric Plan certificate: {why:?}"))?;
    demand
        .admits(&request, &prepared, &mut work)
        .map_err(|why| format!("numeric Plan demand: {why:?}"))?;
    let maximum = demand
        .maximum_error(&request, &mut work)
        .map_err(|why| format!("numeric Plan demand: {why:?}"))?;
    let origin = match &demand {
        NumericalDemandPolicy::Inherited => "inherited checked request",
        NumericalDemandPolicy::Explicit(_) => "explicit refinement of checked request",
    };
    writeln!(report,"numerical demand verified gear {} revision {} origin {origin} selected {:?} recorded host {} offer {} artifact {} physical placement {}",gear.gear_id.as_str(),gear.kind_contract_revision.as_str(),prepared.algorithm(),gear.host_id.as_str(),gear.capability_id.as_str(),gear.artifact_id.as_str(),gear.placement_id.as_str()).unwrap();
    writeln!(
        report,
        "  request absolute limit {} resolved absolute limit {} independently certified error {}",
        numerical_ratio(request.maximum_error()),
        numerical_ratio(maximum),
        numerical_ratio(prepared.maximum_error())
    )
    .unwrap();
    writeln!(report,"  admitted work {} / {} (spent {}) certificate payload {} / {} bytes; overflow refuse; reproducibility canonical-certificate-replay (not cross-host execution or installed artifact verification)",prepared.admitted_limb_work(),demand.admitted_work(),prepared.spent_limb_work(),prepared.retained_payload_bytes(),demand.admitted_backing()).unwrap();
    if let NumericalDemandPolicy::Explicit(explicit) = &demand {
        let range = match explicit.range {
            NumericalRangeDemand::Unrestricted => "unrestricted".to_string(),
            NumericalRangeDemand::Represented { lower, upper } => {
                format!(
                    "represented [{}..{}]",
                    numerical_ratio(lower),
                    numerical_ratio(upper)
                )
            }
            NumericalRangeDemand::DynamicInputDomain { .. } => {
                return Err("unverified dynamic domain".into())
            }
        };
        writeln!(
            report,
            "  explicit representation {:?}, rounding {:?}, range {range}",
            explicit.representation, explicit.rounding
        )
        .unwrap();
    }
    Ok(())
}

fn numerical_ratio(value: conduit_core::ExactRational) -> String {
    use conduit_core::EXACT_RATIONAL_MAX_ENCODED_BYTES;
    let (sign, magnitude) = if value.is_negative() {
        ("-", value.negated())
    } else {
        ("", value)
    };
    if let Ok((n, d)) = magnitude.checked_unsigned_ratio() {
        format!("{sign}{n}/{d}")
    } else {
        let mut bytes = [0; EXACT_RATIONAL_MAX_ENCODED_BYTES];
        let n = value.encode(&mut bytes).expect("bounded exact rational");
        let mut rendered = "canonical-rational:".to_string();
        for byte in &bytes[..n] {
            write!(rendered, "{byte:02x}").unwrap();
        }
        rendered
    }
}

fn inspect_play(bytes: &[u8]) -> Result<String, String> {
    let artifact: conduit_observatory::PlayArtifact =
        serde_json::from_slice(bytes).map_err(|error| format!("decode Play artifact: {error}"))?;
    conduit_observatory::validate_play_artifact(&artifact)?;
    Ok(format!(
        "Play {}\nPlan {}\nHost {}\nBoot {}\nsequence {}\nlifecycle {:?}\nterminal {:?}\nfailure {}\nplacements {}\nconnections {}\n",
        artifact.identity.active_play_id.as_str(),
        artifact.identity.plan_id.as_str(),
        artifact.identity.host_id.as_str(),
        artifact.identity.boot_id.as_str(),
        artifact.identity.play_sequence,
        artifact.play.lifecycle,
        artifact.play.terminal_disposition,
        artifact.play.failure_message.as_deref().unwrap_or("none"),
        artifact.play.placements.len(),
        artifact.play.connections.len(),
    ))
}

fn inspect_sign(bytes: &[u8]) -> Result<String, String> {
    let artifact: conduit_observatory::SignArtifact =
        serde_json::from_slice(bytes).map_err(|error| format!("decode Sign artifact: {error}"))?;
    conduit_observatory::validate_sign_artifact(&artifact)?;
    #[cfg(target_os = "linux")]
    let result = artifact
        .play
        .as_ref()
        .map(|play| crate::numeric_results::render(&play.plan, &play.play, &artifact.sign))
        .transpose()?
        .flatten();
    #[cfg(not(target_os = "linux"))]
    let result: Option<String> = None;
    let kind = result.map_or_else(
        || format!("{:?}", artifact.sign.kind),
        |r| {
            if matches!(
                artifact.sign.kind,
                conduit_core::ObservationKind::ValuePresented { .. }
            ) {
                format!("ValuePresented\n{}", r.trim_end())
            } else {
                format!("ValueAccepted\n{}", r.trim_end())
            }
        },
    );
    Ok(format!(
        "Sign {}\nHost {}\nBoot {}\nsequence {}\nPlay {}\nPlan {}\nplacement {}\nconnection {}\nface {}\nkind {}\n",
        artifact.identity.sign_id.as_str(),
        artifact.identity.host_id.as_str(),
        artifact.identity.boot_id.as_str(),
        artifact.identity.sequence,
        artifact
            .identity
            .active_play_id
            .as_ref()
            .map_or("none", conduit_core::ActivePlayId::as_str),
        artifact
            .sign
            .plan_id
            .as_ref()
            .map_or("none", conduit_core::PlanId::as_str),
        artifact
            .sign
            .placement_id
            .as_ref()
            .map_or("none", conduit_core::PlacementId::as_str),
        artifact
            .sign
            .connection_id
            .as_ref()
            .map_or("none", conduit_core::ConnectionId::as_str),
        artifact
            .sign
            .face_id
            .as_ref()
            .map_or("none", conduit_core::FaceId::as_str),
        kind,
    ))
}

fn inspect_report(bytes: &[u8]) -> Result<String, String> {
    let snapshot: conduit_observatory::ObservatorySnapshot = serde_json::from_slice(bytes)
        .map_err(|error| format!("decode Observatory report: {error}"))?;
    // build_report validates the complete external snapshot before projection.
    let report = build_report(&snapshot)?;
    let text = render_text_report(&report);
    #[cfg(target_os = "linux")]
    let text = text + &crate::numeric_results::render_report(&snapshot, true)?;
    Ok(text)
}

fn inspect_body(bytes: &[u8]) -> Result<String, String> {
    let biography: conduit_body::BodyBiographyEvidence =
        serde_json::from_slice(bytes).map_err(|error| format!("decode Body biography: {error}"))?;
    biography
        .validate()
        .map_err(|error| format!("Body biography refused: {error:?}"))?;
    let present_members = biography
        .membership
        .parts
        .iter()
        .filter(|part| part.current.is_some())
        .count();
    Ok(format!(
        "Body {}\nname {}\nstate {:?}\nmembers {}\npresent members {}\nrecords {}\nwakes {}\n",
        biography.body_id.as_str(),
        biography.friendly_name,
        biography.body.state,
        biography.membership.parts.len(),
        present_members,
        biography.records.len(),
        biography.wakes.len(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_schema_fails_explicitly() {
        let error =
            inspect_json(Path::new("artifact.json"), br#"{"schema":"elsewhere/v1"}"#).unwrap_err();
        assert_eq!(error, "inspection does not yet support schema elsewhere/v1");
    }

    #[test]
    fn malformed_known_schema_is_not_pretty_printed_as_truth() {
        let error = inspect_json(
            Path::new("body.json"),
            br#"{"schema":"conduit.body/biography-evidence@2"}"#,
        )
        .unwrap_err();
        assert!(error.starts_with("decode Body biography:"));
    }
}
