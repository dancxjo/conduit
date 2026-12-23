//! Inspect the complete retained wire inventory. Domain bytes remain opaque.
//! Debug formatting quotes all untrusted labels, including control characters.
use conduit_core::projection::{
    inspect_projection_evidence, ProjectionLoss, PROJECTION_LOSS_CLASSES,
};
use std::fmt::Write;

fn hex(out: &mut String, label: &str, bytes: &[u8]) {
    write!(out, "{label} ({} bytes) ", bytes.len()).unwrap();
    for b in bytes {
        write!(out, "{b:02x}").unwrap();
    }
    out.push('\n');
}

fn section<T: std::fmt::Debug>(
    out: &mut String,
    name: &str,
    items: impl ExactSizeIterator<Item = T>,
) {
    writeln!(out, "{name} count {}", items.len()).unwrap();
    for (index, item) in items.enumerate() {
        writeln!(out, "{name}[{index}] {item:?}").unwrap();
    }
}

pub(super) fn render(bytes: &[u8]) -> Result<String, String> {
    render_inventory(
        bytes,
        "Framing checked. Policy, domain and execution claims remain unverified.",
    )
}

pub(super) fn render_verified(bytes: &[u8]) -> Result<String, String> {
    render_inventory(bytes,"Reconstructed report and policy match the supplied pair. Execution provenance is unauthenticated.")
}

fn render_inventory(bytes: &[u8], status: &str) -> Result<String, String> {
    let v = inspect_projection_evidence(bytes)
        .map_err(|e| format!("projection evidence framing: {e:?}"))?;
    let mut out = format!("Projection evidence (CPE v1)\n{status}\n");
    for (label, value) in [
        ("codec", v.codec),
        ("report", v.report),
        ("source contract", v.source_contract),
        ("target contract", v.target_contract),
        ("policy", v.policy),
        ("source identity", v.source_identity),
        ("projector", v.projector),
        ("requested route", v.requested_route),
    ] {
        writeln!(out, "{label} {value:?}").unwrap();
    }
    writeln!(
        out,
        "target identity {:?}\nboundary {:?}",
        v.target_identity, v.boundary
    )
    .unwrap();
    hex(&mut out, "configuration digest", v.configuration_digest);
    hex(&mut out, "opaque policy", v.policy_bytes);
    hex(&mut out, "opaque source", v.source_bytes);
    if let Some(target) = v.target_bytes {
        hex(&mut out, "opaque target", target);
    } else {
        out.push_str("opaque target absent\n");
    }
    section(&mut out, "fact", v.facts());
    section(&mut out, "native", v.native());
    section(&mut out, "score", v.scores());
    section(&mut out, "admitted", v.admitted());
    section(&mut out, "attempt", v.attempts());
    section(&mut out, "diagnostic", v.diagnostics());
    writeln!(
        out,
        "selected attempt {:?}\nmechanism {:?}",
        v.selected_attempt, v.mechanism
    )
    .unwrap();
    let summary = v.claimed_summary;
    writeln!(
        out,
        "claimed disposition {:?}\npreserved {}\ntransformed {}",
        summary.disposition, summary.preserved, summary.transformed
    )
    .unwrap();
    use ProjectionLoss::*;
    let losses: [ProjectionLoss; PROJECTION_LOSS_CLASSES] = [
        Unrepresentable,
        Unrecognized,
        Precision,
        Range,
        Cardinality,
        Ordering,
        TemporalFinality,
        Identity,
        Provenance,
        UnsupportedVariant,
        Truncation,
        Approximation,
    ];
    for loss in losses {
        writeln!(out, "loss {loss:?} {}", summary.losses[loss as usize]).unwrap();
    }
    Ok(out)
}
