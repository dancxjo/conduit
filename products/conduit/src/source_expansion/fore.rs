//! Checked Fore contracts correlated with their authored port declarations.
use super::SourceSpan;
use conduit_core::{FrontValueLocation, PortDirection};
use conduit_plot::{CheckedCanonicalPlot, RuntimePortDirection};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub(super) struct ForeView<'a> {
    plot: &'a str,
    checked_plot_id: &'a str,
    ports: Vec<PortView<'a>>,
}

#[derive(Debug, Serialize)]
struct PortView<'a> {
    name: &'a str,
    direction: &'static str,
    temporal: &'static str,
    value_kind: &'a str,
    checked_maximum_bytes: Option<u32>,
    authored_maximum_bytes: Option<u64>,
    source_span: Option<SourceSpan>,
}

pub(super) fn views(plots: &[CheckedCanonicalPlot]) -> Vec<ForeView<'_>> {
    plots
        .iter()
        .filter_map(|plot| {
            let front = &plot.runtime_front;
            let ports = front
                .inputs()
                .iter()
                .chain(front.outputs())
                .map(|port| {
                    let (direction, syntax_direction, location) = match port.direction {
                        PortDirection::Input => (
                            "input",
                            RuntimePortDirection::Input,
                            FrontValueLocation::Input(port.port_id.clone()),
                        ),
                        PortDirection::Output => (
                            "output",
                            RuntimePortDirection::Output,
                            FrontValueLocation::Output(port.port_id.clone()),
                        ),
                    };
                    let authored = plot.runtime_ports.iter().find(|candidate| {
                        candidate.direction == syntax_direction
                            && candidate.name.text == port.port_id.as_str()
                    });
                    PortView {
                        name: port.port_id.as_str(),
                        direction,
                        temporal: port.temporal.as_str(),
                        value_kind: port.value_kind.as_str(),
                        checked_maximum_bytes: front
                            .value_contract(&location)
                            .map(|contract| contract.maximum_bytes),
                        authored_maximum_bytes: authored.and_then(|port| port.maximum_bytes),
                        source_span: authored.map(|port| port.span.into()),
                    }
                })
                .collect::<Vec<_>>();
            (!ports.is_empty()).then_some(ForeView {
                plot: &plot.name,
                checked_plot_id: plot.checked_plot_id.as_str(),
                ports,
            })
        })
        .collect()
}

pub(super) fn render(fores: &[ForeView<'_>], output: &mut String) {
    use std::fmt::Write;
    for fore in fores {
        let _ = writeln!(output, "\nChecked Fore of `{}`", fore.plot);
        for port in &fore.ports {
            let _ = write!(
                output,
                "  {} `{}` {} {}",
                port.direction, port.name, port.temporal, port.value_kind
            );
            if let Some(bytes) = port.checked_maximum_bytes {
                let _ = write!(output, ", checked maximum {bytes} bytes");
            }
            if let Some(bytes) = port.authored_maximum_bytes {
                let _ = write!(output, ", authored maximum {bytes} bytes");
            }
            if let Some(span) = port.source_span {
                let _ = write!(output, " at {}:{}", span.line, span.column);
            }
            output.push('\n');
        }
    }
}
