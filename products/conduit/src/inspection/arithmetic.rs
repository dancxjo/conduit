//! Render evidence about checks in the canonical expression program.
use conduit_plot::{
    ArithmeticDisposition, ArithmeticEvidence, ArithmeticEvidenceRefusal, ExpandedCanonicalPlot,
};
use std::fmt::Write as _;

pub(super) fn render(plot: &ExpandedCanonicalPlot, output: &mut String) {
    for gear in &plot.gears {
        let evidence = match ArithmeticEvidence::from_expanded(plot, &gear.gear_id) {
            Ok(evidence) => evidence,
            Err(ArithmeticEvidenceRefusal::Contract) => continue,
            Err(refusal) => {
                writeln!(
                    output,
                    "\nArithmetic evidence unavailable for `{}` ({refusal:?})",
                    gear.gear_id.as_str(),
                )
                .expect("writing to String");
                continue;
            }
        };
        if evidence.sites.is_empty() && evidence.collection_indices.is_empty() {
            continue;
        }
        writeln!(output, "\nArithmetic in `{}`", evidence.gear_id.as_str())
            .expect("writing to String");
        for site in evidence.sites {
            let status = match site.disposition {
                ArithmeticDisposition::StaticallyEstablished => "bound established by the checker",
                ArithmeticDisposition::CheckedAtPlay => "dynamic check retained in Play",
            };
            writeln!(
                output,
                "  node {} {:?}: {status}",
                site.node, site.operation
            )
            .expect("writing to String");
        }
        for site in evidence.collection_indices {
            writeln!(
                output,
                "  node {}: index {} within exact extent {}",
                site.node, site.index, site.extent,
            )
            .expect("writing to String");
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn display_distinguishes_proved_bounds_and_checks_retained_in_play() {
        let source = "type Interval = {\n start: U64 in 0..=9\n end: U64 in 0..=9\n where .start <= .end\n}\nplot difference (\n >> interval: Interval <= 256B\n result: U64 >>\n) = (.end - .start)\nplot quotient (\n >> interval: Interval <= 256B\n result: U64 >>\n) = (.end / .start)\n";
        let path = std::env::temp_dir().join(format!(
            "conduit-arithmetic-inspection-{}.conduit",
            std::process::id()
        ));
        for (entry, message) in [
            ("", "Divide: dynamic check retained in Play"),
            (
                "\nplot measured (\n >> interval: Interval <= 256B\n result: U64 >>\n) = (.end - .start)\n",
                "Subtract: bound established by the checker",
            ),
        ] {
            std::fs::write(&path, format!("{source}{entry}")).unwrap();
            let text = super::super::inspect(&path);
            std::fs::remove_file(&path).unwrap();
            let text = text.unwrap();
            assert!(text.contains(message), "{text}");
        }
    }
}
