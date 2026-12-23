//! Pure, bounded Workspace authoring. No installation, Host offer or mutation of the active Play.
use super::{encode, BodyLifecycleSession, Refusal};
use conduit_core::KindConfigurationRule;
use conduit_plot::{ProfileCatalog, StartupCatalog};
use conduit_semantic_catalog::GearPalette;
use patchbay_application::authoring::{self, PatchbayGraph, PatchbayPortCompatibility};
use serde::Deserialize;
use serde_json::json;

const SOURCE_BYTES: usize = 32 * 1024;
const ENTRY: &str = "making";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Draft {
    body_id: String,
    source: String,
    edit: Option<Edit>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    checked_plot_id: String,
    expanded_plot_id: String,
    operation: Operation,
}

#[derive(Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
enum Operation {
    Place { kind_id: String },
    Connect { source: String, sink: String },
    Disconnect { cord: String },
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
    PatchbayGraph::from_authoring(&expanded)
        .map_err(|error| Refusal::new("DraftGraph", error.to_string()))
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
    conduit_semantic_catalog::install_sound_catalogs(&mut startup, &mut profile)?;
    let palette =
        GearPalette::standard().map_err(|e| Refusal::new("DraftPalette", format!("{e:?}")))?;
    let entries = palette
        .entries()
        .iter()
        .filter(|entry| {
            authoring::accepts(entry, &startup, &profile)
                && !entry
                    .configuration
                    .iter()
                    .any(|field| matches!(field.rule, KindConfigurationRule::DataLabel { .. }))
        })
        .collect::<Vec<_>>();
    let mut source = draft.source;
    let mut graph = check(&source, &startup, &profile)?;
    if let Some(edit) = draft.edit {
        if graph.checked_plot_id.as_str() != edit.checked_plot_id
            || graph.expanded_plot_id.as_str() != edit.expanded_plot_id
        {
            return Err(Refusal::new("StaleDraft", "The offered graph has changed"));
        }
        let close = source.len() - 2;
        match edit.operation {
            Operation::Place { kind_id } => {
                let entry = entries
                    .iter()
                    .find(|e| e.kind_id.as_str() == kind_id)
                    .ok_or_else(|| Refusal::new("UnknownKind", "Kind unavailable for placement"))?;
                let stem = authoring::canonical_gear_stem(&kind_id).ok_or("Invalid Gear name")?;
                let name = (1..=graph.gears.len() + 1)
                    .map(|n| {
                        if n == 1 {
                            stem.clone()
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
                    .ok_or("No free Gear name")?;
                source.insert_str(close, &authoring::gear_statement(entry, &name, None));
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
    let palette = entries
        .iter()
        .map(|e| json!({"id":e.kind_id,"name":e.plain_name,"summary":e.summary}))
        .collect::<Vec<_>>();
    encode(
        &json!({"schema":"conduit.workspace/checked-draft@1","source":source,
        "source_document_id":graph.source_document_id,"checked_plot_id":graph.checked_plot_id,
        "expanded_plot_id":graph.expanded_plot_id,"palette":palette,
        "subjects":subjects,"relationships":relationships,"properties":properties}),
    )
}
