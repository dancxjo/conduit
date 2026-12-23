//! Ordinary Source -> installed numerical selection -> Body, driven by stdin Fore.
mod evidence;
pub(crate) mod inputs;
mod preparation;
use crate::plot_source::CanonicalSource;
use conduit_core::*;
use conduit_std_host::numerical_fore::NumericalFore;
#[cfg(test)]
use conduit_std_host::{StdHost, StdHostComposition, StdHostConfig};
use preparation::prepare;
use std::{
    io::{BufRead, Read, Write},
    path::Path,
};

pub(crate) fn run(
    source: &CanonicalSource,
    report_path: Option<&Path>,
    artifacts: Option<&Path>,
) -> Result<(), String> {
    if artifacts.is_some_and(Path::exists) {
        return Err("execution artifact destination already exists".into());
    }
    let checked = source.check()?;
    let authored = conduit_plot::expand_canonical_plot_for_authoring(
        &checked,
        "quantity-projection/main",
        source.authoring_catalog(),
    )
    .map_err(|e| format!("{e:?}"))?;
    let (host, plan) = prepare(source, &checked, &authored)?;
    if artifacts.is_some()
        && conduit_plot::canonical_source_document_id(&source.source) != plan.source_document_id
    {
        return Err("numerical artifact Source differs from selected Plan".into());
    }
    let enclosed = matches!(plan.activations.as_slice(), [PlannedActivationEntry::Unary(each)] if each.selected_plan.fragments[0].placements[0].kind_id.as_str() == conduit_semantic_catalog::ENCLOSED_NEAR_KIND);
    let metadata = (report_path.is_some() || artifacts.is_some())
        .then(|| (host.advertisement().clone(), plan.clone()));
    let mut accepted = if artifacts.is_some() {
        let [PlannedActivationEntry::Unary(each)] = plan.activations.as_slice() else {
            return Err("expected a single numerical Each".into());
        };
        Some(Vec::with_capacity(usize::from(each.limits.maximum_items)))
    } else {
        None
    };
    let (mut execution, frames) = if artifacts.is_some() {
        let (execution, frames) = NumericalFore::with_projection_frames(host, plan)?;
        (execution, Some(frames))
    } else {
        (NumericalFore::from_plan(host, plan)?, None)
    };
    let body_plan = metadata.as_ref().map(|_| execution.body_plan().clone());
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let mut buffer = Vec::with_capacity(1025);
    let mut failure = None;
    loop {
        buffer.clear();
        let length = match (&mut input).take(1025).read_until(b'\n', &mut buffer) {
            Ok(n) => n,
            Err(e) => {
                failure = Some(e.to_string());
                break;
            }
        };
        if length == 0 {
            break;
        }
        let result = (|| -> Result<(), String> {
            if length > 1024 {
                return Err("numerical Fore line exceeds 1024 bytes".into());
            }
            let line = std::str::from_utf8(&buffer)
                .map_err(|e| e.to_string())?
                .trim();
            if line.is_empty() {
                return Ok(());
            }
            let encoded = if enclosed {
                symbolic_input(line)?
            } else {
                Quantity::parse_plot_literal(line)
                    .map_err(|e| format!("Quantity: {e:?}"))?
                    .encode()
                    .to_vec()
            };
            let result = execution.execute_frame(&encoded)?;
            if let Some(pairs) = &mut accepted {
                if pairs.len() == pairs.capacity() {
                    return Err("accepted input inventory full".into());
                }
                pairs.push((encoded, result.canonical));
            }
            let record = match result.value.representation() {
                VerifiedNearRepresentation::ExactRational => {
                    serde_json::json!({"source":line,"representation":"exact","within_declared_limit":true})
                }
                VerifiedNearRepresentation::Binary32 { target, .. } => {
                    serde_json::json!({"source":line,"representation":if enclosed { "enclosed_binary32" } else { "binary32" },"value":f32::from_bits(target.bits()),"within_declared_limit":true})
                }
            };
            writeln!(&mut output, "{record}").map_err(|e| e.to_string())?;
            output.flush().map_err(|e| e.to_string())?;
            Ok(())
        })();
        if let Err(why) = result {
            failure = Some(why);
            break;
        }
    }
    let report = execution.finish()?;
    // Mandatory child evidence is checked even for reportless invocation.
    report
        .each_child_signs
        .as_ref()
        .map_err(|e| format!("numerical child evidence: {e:?}"))?;
    if let Some((advertisement, plan)) = metadata {
        let body = body_plan
            .as_ref()
            .ok_or("numerical Body evidence basis is missing")?;
        let native = evidence::render(source, &advertisement, &plan, body, &report)?;
        if let Some(path) = report_path {
            write_json(path, &native)?;
        }
        if let Some(directory) = artifacts {
            let inputs = inputs::encode(
                body,
                &report,
                accepted.take().ok_or("missing input inventory")?,
                frames.as_ref().ok_or("missing live projection frames")?,
            )?;
            std::fs::create_dir(directory).map_err(|e| e.to_string())?;
            std::fs::write(directory.join("inputs.json"), inputs.inputs)
                .map_err(|e| e.to_string())?;
            for (index, frame) in inputs.frames.iter().enumerate() {
                std::fs::write(directory.join(format!("projection-{index}.cpe")), frame)
                    .map_err(|e| e.to_string())?;
            }
            std::fs::write(directory.join("source.conduit"), &source.source)
                .map_err(|e| e.to_string())?;
            for (name, value) in [
                (
                    "plan.json",
                    serde_json::to_value(&plan).map_err(|e| e.to_string())?,
                ),
                (
                    "body-plan.json",
                    serde_json::to_value(body).map_err(|e| e.to_string())?,
                ),
                (
                    "play.json",
                    serde_json::to_value(&report.play).map_err(|e| e.to_string())?,
                ),
                ("sign.json", native["each_child_signs"].clone()),
                ("report.json", native),
            ] {
                write_json(&directory.join(name), &value)?;
            }
        }
    }
    if let Some(why) = failure {
        return Err(why);
    }
    if report.terminal != TerminalDisposition::Completed
        || report.each_cancellation_failed
        || report.each_output_completion_failed
    {
        return Err(format!(
            "numerical Body ended: {:?}; {:?}",
            report.terminal, report.failure
        ));
    }
    Ok(())
}
fn write_json(path: &Path, value: &serde_json::Value) -> Result<(), String> {
    let temporary = path.with_extension("json.tmp");
    std::fs::write(
        &temporary,
        serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    std::fs::rename(temporary, path).map_err(|e| e.to_string())
}

fn symbolic_input(line: &str) -> Result<Vec<u8>, String> {
    let (coordinate, unit) = line
        .rsplit_once(char::is_whitespace)
        .ok_or("expected mathematical coordinate and Unit")?;
    let unit = Unit::resolve(unit).map_err(|why| format!("Unit: {why:?}"))?;
    let mut work = ExactNumericWork::new(MATHEMATICAL_VALUE_VALIDATION_WORK);
    let value = MathematicalValue::parse_literal(coordinate.trim(), &mut work)
        .map_err(|why| format!("coordinate: {why:?}"))?;
    let mut bytes = vec![0; MATHEMATICAL_VALUE_MAX_ENCODED_BYTES];
    let n = value
        .encode(&mut bytes)
        .map_err(|why| format!("coordinate encoding: {why:?}"))?;
    let view = MathematicalValueView::decode(&bytes[..n], &mut work)
        .map_err(|why| format!("coordinate validation: {why:?}"))?;
    let mut wire = vec![0; MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES];
    let n =
        encode_mathematical_quantity_value(&view, unit, QuantityRole::Linear, &mut wire, &mut work)
            .map_err(|why| format!("physical coordinate: {why:?}"))?;
    wire.truncate(n);
    Ok(wire)
}

#[cfg(test)]
mod tests;
