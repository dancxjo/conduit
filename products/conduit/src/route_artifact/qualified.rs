//! Replay a retained qualified Value from its checked Source and incoming Cord.

use super::{Inventory, Route, Target};
use conduit_core::{
    ConfigurationValue, ConnectionTrack, ExactNumericWork, FrontValueLocation, KindId,
    PlanFragment, PlannedConnection, PlannedGear, PortDirection, PortTemporal, Quantity,
    RationalQuantity, ValueConstraint,
};
use conduit_plot::{
    CheckedConnection, ExpandedAuthoringPlot, ExpandedCanonicalPlot, PortableExpressionOperation,
    PortableExpressionProgram,
};
use conduit_std_host::numerical_fore::{PreparedQualifiedReplay, QualifiedRecordRefusal};
use std::fmt::Write;

pub(super) fn render(
    inventory: &Inventory<'_>,
    fragment: &PlanFragment,
    text: &mut String,
) -> Result<(), String> {
    let schema = conduit_semantic_catalog::qualified_near_quantity_type();
    let kind = schema.profile().map_err(|e| format!("{e:?}"))?;
    let qualified = inventory.routes.iter().filter(|route| {
        route.track == ConnectionTrack::Payload && &route.kind == kind.value_kind()
    });
    // Re-expand the checked Source independently before inspecting the Plan
    // or deciding there is nothing to replay. A self-consistent resealed Plan
    // can otherwise omit its qualified Cord and retained connection report.
    let authoring = crate::plot_source::parse(&inventory.source)?.expand_entry_for_authoring()?;
    let source = &authoring.expanded;
    if source.source_document_id != fragment.source_document_id
        || source.checked_plot_id != fragment.checked_plot_id
        || source.expanded_plot_id != fragment.expanded_plot_id
    {
        return Err("qualified replay Source identities differ from the sealed fragment".into());
    }
    check_source_coverage(inventory, fragment, &authoring, kind.value_kind())?;
    // The independently matched Plan, not the retained inventory, determines
    // which qualified Value boundaries need replay.
    let cords = fragment.connections.iter().filter(|cord| {
        cord.track == ConnectionTrack::Payload && &cord.value_kind == kind.value_kind()
    });
    let fores = fragment.fore_ports.iter().filter(|fore| {
        fore.direction == PortDirection::Output
            && fore.track == ConnectionTrack::Payload
            && &fore.value_kind == kind.value_kind()
    });
    if cords.clone().next().is_none()
        && fores.clone().next().is_none()
        && qualified.clone().next().is_none()
    {
        return Ok(());
    }
    // Installed routes may also be retained after a cancelled Play. Such a
    // prefix can be useful diagnostically, but cannot certify completion.
    if inventory.play.play.lifecycle != conduit_observatory::PlanLifecycle::Completed
        || inventory.play.play.terminal_disposition
            != Some(conduit_core::TerminalDisposition::Completed)
    {
        return Err("qualified replay unverified: Play did not complete".into());
    }
    if inventory.gap.is_some() {
        return Err("qualified replay requires complete routed retention".into());
    }
    // One retained emission per planned Value Cord/Fore. This deliberately
    // refuses to certify a path that never emitted or was not retained: the
    // local route inventory cannot distinguish those explanations by itself.
    // Do not require one payload per kernel event (events also contain Signs
    // unrelated to payload delivery).
    for cord in cords {
        if cord.temporal != PortTemporal::Value
            || qualified
                .clone()
                .filter(
                    |route| matches!(&route.target, Target::Cord(id) if id == &cord.connection_id),
                )
                .count()
                != 1
        {
            return Err(format!(
                "qualified replay unverified: expected exactly one retained Value for Cord {}",
                cord.connection_id.as_str()
            ));
        }
    }
    for fore in fores {
        if fore.temporal != PortTemporal::Value
            || qualified.clone().filter(|route| {
                matches!(&route.target, Target::OutputFore(id) if id == &fore.front_port_id)
            }).count() != 1
        {
            return Err(format!(
                "qualified replay unverified: expected exactly one retained Value for Fore {}",
                fore.front_port_id.as_str()
            ));
        }
    }
    writeln!(
        text,
        "qualified checked {} expanded {}",
        source.checked_plot_id.as_str(),
        source.expanded_plot_id.as_str()
    )
    .unwrap();
    for route in qualified {
        replay(inventory, fragment, source, route, text)?;
    }
    Ok(())
}

fn cord_matches(
    source: &CheckedConnection,
    fragment: &PlanFragment,
    cord: &PlannedConnection,
) -> bool {
    let gear = |id: &conduit_core::PlacementId| {
        fragment
            .placements
            .iter()
            .find(|placement| &placement.placement_id == id)
    };
    gear(&cord.source_placement_id).is_some_and(|from| from.gear_id == source.source_gear_id)
        && gear(&cord.sink_placement_id).is_some_and(|to| to.gear_id == source.sink_gear_id)
        && cord.source_port_id == source.source_port_id
        && cord.sink_port_id == source.sink_port_id
        && cord.value_kind == source.value_kind
        && cord.track == source.track
        && cord.temporal == source.temporal
}

fn check_source_coverage(
    inventory: &Inventory<'_>,
    fragment: &PlanFragment,
    authoring: &ExpandedAuthoringPlot,
    kind: &KindId,
) -> Result<(), String> {
    for source in authoring
        .expanded
        .connections
        .iter()
        .filter(|source| source.track == ConnectionTrack::Payload && &source.value_kind == kind)
    {
        if source.temporal != PortTemporal::Value {
            return Err(
                "qualified replay unverified: unsupported checked Source temporal contract".into(),
            );
        }
        let mut cords = fragment
            .connections
            .iter()
            .filter(|cord| cord_matches(source, fragment, cord));
        let Some(cord) = cords.next() else {
            return Err(
                "qualified replay unverified: checked Source Cord absent from sealed Plan".into(),
            );
        };
        if cords.next().is_some() || cord.selected_line.is_some() {
            return Err(
                "qualified replay unverified: checked Source Cord must map to one local Plan Cord"
                    .into(),
            );
        }
        if inventory
            .play
            .play
            .connections
            .iter()
            .filter(|report| report.connection_id == cord.connection_id)
            .count()
            != 1
        {
            return Err(
                "qualified replay unverified: expected qualified Cord connection report".into(),
            );
        }
    }
    for port in authoring
        .front
        .outputs()
        .iter()
        .filter(|port| &port.value_kind == kind)
    {
        if port.temporal != PortTemporal::Value {
            return Err("qualified replay unverified: unsupported checked Source output Fore temporal contract".into());
        }
        let mut bindings = authoring.output_bindings.iter().filter(|binding| {
            binding.front_port_id == port.port_id && binding.track == ConnectionTrack::Payload
        });
        let Some(binding) = bindings.next() else {
            return Err(
                "qualified replay unverified: checked Source output Fore binding absent".into(),
            );
        };
        if bindings.next().is_some() {
            return Err(
                "qualified replay unverified: ambiguous checked Source output Fore binding".into(),
            );
        }
        let mut fores = fragment
            .fore_ports
            .iter()
            .filter(|fore| fore_matches(port, binding, fragment, fore));
        if fores.next().is_none() || fores.next().is_some() {
            return Err("qualified replay unverified: checked Source output Fore must map to one local Plan Fore".into());
        }
    }
    // Do not admit a newly invented qualified Fore merely because its kind
    // and producer match an otherwise valid planned computation.
    for fore in fragment.fore_ports.iter().filter(|fore| {
        fore.direction == PortDirection::Output
            && fore.track == ConnectionTrack::Payload
            && &fore.value_kind == kind
    }) {
        let matches = authoring
            .front
            .outputs()
            .iter()
            .filter(|port| {
                authoring
                    .output_bindings
                    .iter()
                    .any(|binding| fore_matches(port, binding, fragment, fore))
            })
            .count();
        if matches != 1 {
            return Err(
                "qualified replay unverified: planned output Fore differs from checked Source"
                    .into(),
            );
        }
    }
    Ok(())
}

fn fore_matches(
    port: &conduit_core::PortDescriptor,
    binding: &conduit_plot::AuthoringFrontBinding,
    fragment: &PlanFragment,
    fore: &conduit_core::PlannedForePort,
) -> bool {
    fore.direction == PortDirection::Output
        && port.port_id == binding.front_port_id
        && fore.front_port_id == binding.front_port_id
        && fore.gear_port_id == binding.gear_port_id
        && binding.track == ConnectionTrack::Payload
        && fore.track == binding.track
        && fore.value_kind == port.value_kind
        && fore.temporal == port.temporal
        && fore.selected_line.is_none()
        && fragment.placements.iter().any(|placement| {
            placement.placement_id == fore.placement_id && placement.gear_id == binding.gear_id
        })
}

fn program(
    source: &ExpandedCanonicalPlot,
    placement: &PlannedGear,
) -> Result<PortableExpressionProgram, String> {
    let gear = source
        .gears
        .iter()
        .find(|gear| gear.gear_id == placement.gear_id && gear.kind_id == placement.kind_id)
        .ok_or("qualified producer is absent from checked Source")?;
    let [entry] = gear.configuration.as_slice() else {
        return Err("qualified Source has no exact program".into());
    };
    let ("program", ConfigurationValue::Text(encoded)) = (entry.key.as_str(), &entry.value) else {
        return Err("qualified Source program is malformed".into());
    };
    PortableExpressionProgram::from_canonical_hex(encoded).map_err(|e| format!("{e:?}"))
}

fn check_cord(
    source: &ExpandedCanonicalPlot,
    fragment: &PlanFragment,
    cord: &PlannedConnection,
) -> Result<(), String> {
    if source
        .connections
        .iter()
        .filter(|connection| cord_matches(connection, fragment, cord))
        .count()
        != 1
    {
        return Err("qualified replay Cord differs from checked Source".into());
    }
    Ok(())
}

fn consumer_limit(
    source: &ExpandedCanonicalPlot,
    fragment: &PlanFragment,
    route: &Route<'_>,
    program: &PortableExpressionProgram,
) -> Result<Quantity, String> {
    let PortableExpressionOperation::QualifiedQuantity { output, .. } = &program.root.operation
    else {
        return Err("retained qualified route has no computed Source program".into());
    };
    let contract = match &route.target {
        Target::OutputFore(_) => output,
        Target::Cord(id) => {
            let cord = fragment
                .connections
                .iter()
                .find(|cord| &cord.connection_id == id && cord.temporal == PortTemporal::Value)
                .ok_or("qualified route has no sealed Value Cord")?;
            check_cord(source, fragment, cord)?;
            let sink = fragment
                .placements
                .iter()
                .find(|gear| gear.placement_id == cord.sink_placement_id)
                .ok_or("qualified route consumer is absent")?;
            let checked = source
                .gears
                .iter()
                .find(|gear| gear.gear_id == sink.gear_id && gear.kind_id == sink.kind_id)
                .ok_or("qualified consumer is absent from checked Source")?;
            if checked.semantic_contract.value_contracts()
                != sink.semantic_contract.value_contracts()
            {
                return Err("qualified consumer tolerance differs from checked Source".into());
            }
            &checked
                .semantic_contract
                .value_contracts()
                .iter()
                .find(|entry| {
                    entry.location == FrontValueLocation::Input(cord.sink_port_id.clone())
                })
                .ok_or("qualified route consumer has no checked tolerance")?
                .contract
        }
    };
    let [ValueConstraint::NearQuantity { limit, .. }] = contract.constraints.as_slice() else {
        return Err("qualified route consumer has no single Near tolerance".into());
    };
    Ok(**limit)
}

fn replay(
    inventory: &Inventory<'_>,
    fragment: &PlanFragment,
    source: &ExpandedCanonicalPlot,
    route: &Route<'_>,
    text: &mut String,
) -> Result<(), String> {
    let producer = fragment
        .placements
        .iter()
        .find(|gear| gear.placement_id == route.producer)
        .ok_or("qualified producer is absent from the fragment")?;
    let [port] = producer.inputs.as_slice() else {
        return Err("qualified producer must have one input".into());
    };
    let mut inputs = fragment.connections.iter().filter(|cord| {
        cord.sink_placement_id == producer.placement_id
            && cord.sink_port_id == port.port_id
            && cord.track == ConnectionTrack::Payload
            && cord.temporal == PortTemporal::Value
    });
    let input = inputs
        .next()
        .ok_or("qualified producer has no incoming Value Cord")?;
    check_cord(source, fragment, input)?;
    if inputs.next().is_some() {
        return Err("qualified producer has ambiguous incoming Value Cords".into());
    }
    let mut frames = inventory.routes.iter().filter(
        |candidate| matches!(&candidate.target, Target::Cord(id) if id == &input.connection_id),
    );
    let frame = frames
        .next()
        .ok_or("qualified producer input was not retained")?;
    if frames.next().is_some() || frame.kernel_sequence >= route.kernel_sequence {
        return Err("qualified producer input is ambiguous or out of order".into());
    }
    let program = program(source, producer)?;
    let mut verifier = PreparedQualifiedReplay::for_placement(producer, &program)?;
    // Preparation of the consumer's tolerance has its own bound. The CPE
    // includes the producer's full replay allowance and must reproduce it.
    let bound = PreparedQualifiedReplay::work_per_record();
    let limit = RationalQuantity::from_quantity(
        consumer_limit(source, fragment, route, &program)?,
        &mut ExactNumericWork::new(bound),
    )
    .map_err(|error| format!("qualified consumer tolerance: {error:?}"))?;
    let mut work = ExactNumericWork::new(bound);
    match verifier.verify(&route.bytes, &frame.bytes, limit, &mut work) {
        Ok(target) => {
            let incoming = conduit_core::validate_canonical_structured_value(&frame.bytes)
                .map_err(|error| format!("qualified incoming record: {error:?}"))?;
            let representation = incoming
                .record_field("representation")
                .map_err(|error| format!("qualified incoming representation: {error:?}"))?
                .ok_or("qualified incoming frame has no representation")?
                .variant_tag()
                .map_err(|error| format!("qualified incoming variant: {error:?}"))?;
            writeln!(
                text,
                "verified qualified replay input Sign {} Cord {} representation {} output Sign {} {:?} binary64 {:016x}",
                frame.kernel_sequence,
                input.connection_id.as_str(),
                representation,
                route.kernel_sequence,
                route.target,
                target.coordinate().bits()
            )
        }

        // Routed artifact publication follows successful semantic completion.
        // A reconstructed refusal is not a certified output of that consumer.
        Err(QualifiedRecordRefusal::InsufficientTolerance) => return Err(format!(
            "qualified replay refused consumer tolerance input Sign {} Cord {} output Sign {} {:?}",
            frame.kernel_sequence,
            input.connection_id.as_str(),
            route.kernel_sequence,
            route.target
        )),
        Err(error) => return Err(format!("qualified route replay refused: {error:?}")),
    }
    .map_err(|e| e.to_string())
}
