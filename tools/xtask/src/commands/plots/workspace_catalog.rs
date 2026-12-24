//! Bounded reviewed Workspace catalog and exact predecessor identities.
use super::{catalogs, load_inventory, WORKSPACE_CATALOG_BYTES};
use serde::Serialize;
use std::{fs, path::Path};

#[derive(Serialize)]
struct Previous {
    source_document_id: String,
    checked_plot_id: String,
}

pub(super) fn bundle_workspace_catalog(root: &Path, output: &Path) -> Result<(), String> {
    #[derive(Serialize)]
    struct CatalogPlot<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        previous: Option<Previous>,
        slug: &'a str,
        title: &'a str,
        entry: &'a str,
        source: String,
        source_document_id: String,
        checked_plot_id: String,
        face_profile: u8,
        required_kinds: Vec<String>,
        unavailable_hint: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        graceful_fallback: Option<CatalogFallback<'a>>,
    }
    #[derive(Serialize)]
    struct CatalogFallback<'a> {
        slug: &'a str,
        title: &'a str,
    }
    #[derive(Serialize)]
    struct WorkspaceCatalog<'a> {
        schema: &'static str,
        maximum_plots: usize,
        plots: Vec<CatalogPlot<'a>>,
    }

    let inventory = load_inventory(root)?;
    let catalogs = catalogs()?;
    let mut plots = Vec::with_capacity(inventory.plots.len());
    for plot in inventory.plots.iter().filter(|plot| plot.workspace_catalog) {
        let path = format!("plots/{}/main.conduit", plot.slug);
        let source =
            fs::read_to_string(root.join(&path)).map_err(|error| format!("{path}: {error}"))?;
        let syntax = conduit_plot::parse_syntax_document(&source);
        if let Some(diagnostic) = syntax.diagnostics.first() {
            return Err(format!(
                "{path}: {}: {}",
                diagnostic.code, diagnostic.message
            ));
        }
        let checked = conduit_plot::check_syntax_document(&syntax, &catalogs.0)
            .map_err(|error| format!("{path}: {}: {}", error.code, error.message))?;
        let entry = checked
            .plots
            .iter()
            .find(|candidate| candidate.name == plot.entry)
            .ok_or_else(|| format!("{path}: declared entry '{}' is absent", plot.entry))?;
        let mut required_kinds: Vec<_> = entry.gears.iter().map(|gear| gear.kind.clone()).collect();
        required_kinds.sort();
        required_kinds.dedup();
        let graceful_fallback = plot
            .graceful_fallback
            .as_deref()
            .map(|slug| {
                let fallback = inventory
                    .plots
                    .iter()
                    .find(|candidate| candidate.slug == slug)
                    .ok_or_else(|| {
                        format!(
                            "reviewed plot '{}' names missing graceful fallback '{slug}'",
                            plot.slug
                        )
                    })?;
                if fallback.graceful_fallback.as_deref() == Some(plot.slug.as_str()) {
                    return Err(format!(
                        "reviewed plots '{}' and '{slug}' plot a graceful fallback cycle",
                        plot.slug
                    ));
                }
                Ok(CatalogFallback {
                    slug: &fallback.slug,
                    title: &fallback.title,
                })
            })
            .transpose()?;
        let previous = plot
            .previous_source
            .as_deref()
            .map(|file| {
                if !file.ends_with(".conduit")
                    || file.contains(['/', '\\'])
                    || file == "main.conduit"
                {
                    return Err(format!("invalid previous Source for {}", plot.slug));
                }
                let path = root.join("plots").join(&plot.slug).join(file);
                let source = fs::read_to_string(&path)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
                let syntax = conduit_plot::parse_syntax_document(&source);
                let prior = conduit_plot::check_syntax_document(&syntax, &catalogs.0)
                    .map_err(|error| format!("{}: {}", path.display(), error.message))?;
                let prior_entry = prior
                    .plots
                    .iter()
                    .find(|candidate| candidate.name == plot.entry)
                    .ok_or_else(|| format!("previous Source lacks entry {}", plot.entry))?;
                if prior_entry.checked_plot_id == entry.checked_plot_id {
                    return Err(format!("unchanged predecessor for {}", plot.slug));
                }
                Ok(Previous {
                    source_document_id: prior.source_document_id.as_str().into(),
                    checked_plot_id: prior_entry.checked_plot_id.as_str().into(),
                })
            })
            .transpose()?;
        plots.push(CatalogPlot {
            previous,
            slug: &plot.slug,
            title: &plot.title,
            entry: &plot.entry,
            source,
            source_document_id: checked.source_document_id.as_str().into(),
            checked_plot_id: entry.checked_plot_id.as_str().into(),
            face_profile: plot.initial_body_face_profile,
            required_kinds,
            unavailable_hint: plot
                .browser_safe_not_applicable
                .as_deref()
                .unwrap_or("The current admitted hosts and Bases cannot realize this plot."),
            graceful_fallback,
        });
    }
    // The reviewed registry also counts reusable and non-browser subjects.
    // Workspace publication keeps the independent installed library bound.
    let maximum_plots = inventory
        .maximum_plots
        .min(conduit_plot_library::MAX_LIBRARY_PLOTS);
    if plots.len() > maximum_plots {
        return Err("reviewed Workspace Plot catalog exceeds its installed library bound".into());
    }
    let catalog = WorkspaceCatalog {
        schema: "conduit.workspace/reviewed-plot-catalog@3",
        maximum_plots,
        plots,
    };
    // Keep every exact Source and catalog field within the installed wire bound.
    let bytes = serde_json::to_vec(&catalog).map_err(|error| error.to_string())?;
    if bytes.len() > WORKSPACE_CATALOG_BYTES {
        return Err(format!(
            "reviewed Workspace Plot catalog is {} bytes, above its {WORKSPACE_CATALOG_BYTES}-byte bound",
            bytes.len()
        ));
    }
    fs::write(output, bytes).map_err(|error| error.to_string())
}
