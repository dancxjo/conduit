//! Pure, bounded Workspace authoring. No installation, Host offer or mutation of the active Play.
use super::{encode, BodyLifecycleSession, Refusal};
use conduit_core::KindConfigurationRule;
use conduit_plot::{BackStatement, CordStage, ProfileCatalog, StartupCatalog};
use conduit_semantic_catalog::GearPalette;
use patchbay_application::authoring::{self, PatchbayGraph, PatchbayPortCompatibility};
use serde::Deserialize;
use serde_json::json;

#[path = "patchbay_draft_settings.rs"]
mod settings;

const SOURCE_BYTES: usize = 32 * 1024;
const ENTRY: &str = "making";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Draft {
    body_id: String,
    revision: u32,
    source: String,
    edit: Option<Edit>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    source_document_id: String,
    checked_plot_id: String,
    expanded_plot_id: String,
    operation: Operation,
}

#[derive(Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
enum Operation {
    Place {
        kind_id: String,
        data_label: Option<String>,
    },
    Configure {
        gear: String,
        key: String,
        value: String,
    },
    Remove {
        gear: String,
    },
    Duplicate {
        gear: String,
    },
    Replace {
        source: String,
    },
    Connect {
        source: String,
        sink: String,
    },
    Disconnect {
        cord: String,
    },
}

fn check(
    source: &str,
    startup: &StartupCatalog,
    profile: &ProfileCatalog,
) -> Result<PatchbayGraph, Refusal> {
    if source.len() > SOURCE_BYTES {
        return Err(Refusal::new("DraftSize", "Draft exceeds 32 KiB"));
    }
    let syntax = conduit_plot::parse_syntax_document_with_glyph_notations(source, startup);
    if let Some(error) = syntax.diagnostics.first() {
        return Err(Refusal::new(error.code, error.message.clone()));
    }
    if syntax.plots.len() != 1 || syntax.plots[0].name.text != ENTRY || !source.ends_with("}\n") {
        return Err(Refusal::new("DraftEntry", "Expected one making Plot"));
    }
    let checked =
        conduit_plot::check_syntax_document_with_literal_constructors(&syntax, startup, profile)
            .map_err(|error| Refusal::new(error.code, error.message))?;
    let expanded = conduit_plot::expand_canonical_plot_for_authoring(&checked, ENTRY, profile)
        .map_err(|error| Refusal::new("DraftExpansion", error.to_string()))?;
    let mut graph = PatchbayGraph::from_authoring(&expanded)
        .map_err(|error| Refusal::new("DraftGraph", error.to_string()))?;
    // Source order is stable across insertions even when expanded IDs sort differently.
    graph.gears.sort_by_key(|gear| syntax.plots[0].back.iter().position(|statement|
        matches!(statement, BackStatement::NamedGear(named) if gear.gear_id.as_str().strip_prefix("making/") == Some(&named.name.text))));
    Ok(graph)
}

fn fresh_name(graph: &PatchbayGraph, stem: &str) -> Result<String, Refusal> {
    (1..=graph.gears.len() + 1)
        .map(|n| {
            if n == 1 {
                stem.to_string()
            } else {
                format!("{stem}-{n}")
            }
        })
        .find(|name| {
            !graph
                .gears
                .iter()
                .any(|g| g.gear_id.as_str() == format!("{ENTRY}/{name}"))
        })
        .ok_or_else(|| "No free Gear name".into())
}

fn change_gear(
    source: &mut String,
    graph: &PatchbayGraph,
    identity: &str,
    duplicate: bool,
    startup: &StartupCatalog,
) -> Result<(), Refusal> {
    let name = graph
        .gears
        .iter()
        .find(|g| g.identity == identity)
        .and_then(|g| g.gear_id.as_str().strip_prefix("making/"))
        .ok_or("Unknown Gear")?;
    let syntax = conduit_plot::parse_syntax_document_with_glyph_notations(source, startup);
    let statements = &syntax.plots[0].back;
    let named = statements
        .iter()
        .find_map(|statement| match statement {
            BackStatement::NamedGear(named) if named.name.text == name => Some(named),
            _ => None,
        })
        .ok_or("Not a direct Gear")?;
    if duplicate {
        let fresh = fresh_name(graph, name)?;
        let invocation = &source[named.invocation.span.start..named.invocation.span.end];
        let line = format!("    {fresh}: {invocation}\n");
        source.insert_str(source.len() - 2, &line);
    } else {
        let mut spans = vec![named.span];
        for statement in statements {
            if let BackStatement::Cord(cord) = statement {
                if cord.stages.iter().any(|stage| {
                    matches!(stage,CordStage::Reference(reference)
                    if reference.text.split('.').next() == Some(name))
                }) {
                    spans.push(cord.span);
                }
            }
        }
        spans.sort_by_key(|span| span.start);
        for span in spans.into_iter().rev() {
            let start = source[..span.start].rfind('\n').map_or(0, |i| i + 1);
            let end = source[span.end..]
                .find('\n')
                .map_or(source.len(), |i| span.end + i + 1);
            if !source[start..span.start].trim().is_empty()
                || !source[span.end..end].trim().is_empty()
            {
                return Err("Only direct, single-statement lines can be removed".into());
            }
            source.replace_range(start..end, "");
        }
    }
    Ok(())
}

fn connection(graph: &PatchbayGraph, source: &str, sink: &str) -> Result<String, Refusal> {
    let endpoint = |id: &str, output: bool| {
        graph
            .gears
            .iter()
            .flat_map(|gear| if output { &gear.outputs } else { &gear.inputs })
            .find(|port| port.identity == id)
            .and_then(|port| {
                let name = port.gear_id.as_str().strip_prefix("making/")?;
                (!name.contains('/'))
                    .then(|| format!("{name}.{}", port.descriptor.port_id.as_str()))
            })
            .ok_or_else(|| Refusal::new("PortDirection", "Select a direct output, then an input"))
    };
    Ok(authoring::cord_statement(
        &endpoint(source, true)?,
        &endpoint(sink, false)?,
    ))
}

pub(super) fn project(body: &BodyLifecycleSession, draft: Draft) -> Result<Vec<u8>, Refusal> {
    if draft.body_id != body.evidence().body_id.as_str() {
        return Err(Refusal::new(
            "StaleBody",
            "The draft belongs to another Body",
        ));
    }
    let mut startup = conduit_plot::checked_physical_catalog_for_document(
        &conduit_plot::parse_syntax_document(""),
        &StartupCatalog::new(),
    )
    .map_err(|error| Refusal::new("DraftCatalog", format!("{error:?}")))?;
    let mut profile = ProfileCatalog::new();
    conduit_semantic_catalog::install_text_pipeline_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_value_primitive_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_math_catalogs(&mut startup, &mut profile)?;
    conduit_time::install_time_every_catalog(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_sound_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_quantity_mapping_catalog(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_quantity_info_catalog(&mut startup, &mut profile)?;
    conduit_data::install_measurement_observation_catalog(&mut startup, &mut profile)?;
    conduit_data::install_measurement_window_catalog(&mut startup, &mut profile)?;
    conduit_data::install_measurement_plot_catalog(&mut startup, &mut profile)?;
    let palette =
        GearPalette::standard().map_err(|e| Refusal::new("DraftPalette", format!("{e:?}")))?;
    let entries = palette
        .entries()
        .iter()
        .filter(|entry| authoring::accepts(entry, &startup, &profile))
        .collect::<Vec<_>>();
    let mut revision = draft.revision;
    let mut source = draft.source;
    let mut graph = check(&source, &startup, &profile)?;
    if let Some(edit) = draft.edit {
        if graph.source_document_id.as_str() != edit.source_document_id
            || graph.checked_plot_id.as_str() != edit.checked_plot_id
            || graph.expanded_plot_id.as_str() != edit.expanded_plot_id
        {
            return Err(Refusal::new("StaleDraft", "The offered graph has changed"));
        }
        revision = revision.checked_add(1).ok_or("Draft revision exhausted")?;
        let close = source.len() - 2;
        match edit.operation {
            Operation::Remove { gear } => change_gear(&mut source, &graph, &gear, false, &startup)?,
            Operation::Duplicate { gear } => {
                change_gear(&mut source, &graph, &gear, true, &startup)?
            }
            Operation::Replace { source: prior } => source = prior,
            Operation::Configure { gear, key, value } => {
                let target = graph
                    .gears
                    .iter()
                    .find(|g| g.identity == gear)
                    .ok_or("Unknown Gear")?;
                let name = target
                    .gear_id
                    .as_str()
                    .strip_prefix("making/")
                    .ok_or("Not a direct Gear")?;
                let kind = profile
                    .canonical_kind(&target.kind_id)
                    .ok_or("Kind unavailable")?;
                let (index, field) = kind
                    .configuration
                    .iter()
                    .enumerate()
                    .find(|(_, f)| f.key == key)
                    .ok_or("Unknown setting")?;
                let value = settings::parse(field, &value)?;
                let syntax =
                    conduit_plot::parse_syntax_document_with_glyph_notations(&source, &startup);
                let invocation = syntax.plots[0]
                    .back
                    .iter()
                    .find_map(|s| match s {
                        BackStatement::NamedGear(named) if named.name.text == name => {
                            Some(&named.invocation)
                        }
                        _ => None,
                    })
                    .ok_or("Unknown Gear invocation")?;
                source = authoring::replace_argument(
                    &source,
                    invocation,
                    index,
                    &key,
                    &authoring::configuration_spelling(&field.rule, &value),
                )
                .ok_or("Invalid argument span")?;
            }
            Operation::Place {
                kind_id,
                data_label,
            } => {
                let entry = entries
                    .iter()
                    .find(|e| e.kind_id.as_str() == kind_id)
                    .ok_or_else(|| Refusal::new("UnknownKind", "Kind unavailable for placement"))?;
                let stem = authoring::canonical_gear_stem(&kind_id).ok_or("Invalid Gear name")?;
                let name = fresh_name(&graph, &stem)?;
                let label = settings::data_label(entry, data_label)?;
                source.insert_str(
                    close,
                    &authoring::gear_statement(entry, &name, label.as_ref()),
                );
            }
            Operation::Connect { source: from, sink } => {
                if let mismatch @ (PatchbayPortCompatibility::DuplicateCord
                | PatchbayPortCompatibility::UnknownPort
                | PatchbayPortCompatibility::InvalidDirection
                | PatchbayPortCompatibility::IncompatibleInfo { .. }
                | PatchbayPortCompatibility::IncompatibleTemporal { .. }) =
                    graph.connection_compatibility(&from, &sink)
                {
                    return Err(Refusal::new("IncompatiblePorts", format!("{mismatch:?}")));
                }
                source.insert_str(close, &connection(&graph, &from, &sink)?);
            }
            Operation::Disconnect { cord } => {
                let edge = graph
                    .cords
                    .iter()
                    .find(|c| c.identity == cord)
                    .ok_or("Stale Cord")?;
                let line = connection(&graph, &edge.source_port, &edge.sink_port)?;
                let mut matches = source.match_indices(&line);
                let (start, _) = matches.next().ok_or("Not a direct authored Cord")?;
                if matches.next().is_some() || !source[..start].ends_with('\n') {
                    return Err("Ambiguous Cord".into());
                }
                source.replace_range(start..start + line.len(), "");
            }
        }
        graph = check(&source, &startup, &profile)?;
    }
    let (mut subjects, mut relationships, mut properties) = (vec![], vec![], vec![]);
    patchbay_application::graph_face::append(
        &graph,
        &format!("body/{}", draft.body_id),
        &mut patchbay_application::graph_face::Content {
            subjects: &mut subjects,
            relationships: &mut relationships,
            properties: &mut properties,
            texts: &mut vec![],
            disclosures: &mut vec![],
        },
    );
    // Decimal strings preserve the entire integer range across the JS boundary.
    let mut settings = Vec::new();
    for gear in &graph.gears {
        for control in &gear.controls {
            if let Some((value, input_mode)) = settings::display(&control.value) {
                settings.push(json!({"gear":gear.identity,"key":control.key,"value":value,"input_mode":input_mode}));
            }
        }
    }
    let palette = entries
        .iter()
        .map(|e| json!({"id":e.kind_id,"name":e.plain_name,"summary":e.summary,"tags":e.tags,
            "requires_data_label": e.configuration.iter().any(|field| matches!(field.rule, KindConfigurationRule::DataLabel { .. }))}))
        .collect::<Vec<_>>();
    encode(
        &json!({"schema":"conduit.workspace/checked-draft@1","source":source,"revision":revision,
        "source_document_id":graph.source_document_id,"checked_plot_id":graph.checked_plot_id,
        "expanded_plot_id":graph.expanded_plot_id,"palette":palette,"settings":settings,
        "subjects":subjects,"relationships":relationships,"properties":properties}),
    )
}

#[cfg(test)]
#[path = "patchbay_draft_tests.rs"]
mod tests;
