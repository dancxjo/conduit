use serde::Serialize;

use crate::installed_browser::FaceProfile;

const REVIEWED_SOURCES: [(&str, &str, &str, FaceProfile); 7] = [
    (
        "firefly-choir",
        "Firefly Choir",
        include_str!("../../../../../plots/firefly-choir/main.conduit"),
        FaceProfile::Annotation,
    ),
    (
        "morse_network",
        "Morse Network",
        include_str!("../../../../../plots/morse-network/main.conduit"),
        FaceProfile::Annotation,
    ),
    (
        "memory_lantern",
        "Memory Lantern",
        include_str!("../../../../../plots/memory-lantern/main.conduit"),
        FaceProfile::Annotation,
    ),
    (
        "desk_telegraph",
        "Desk Telegraph",
        include_str!("../../../../../plots/desk-telegraph/main.conduit"),
        FaceProfile::Annotation,
    ),
    (
        "night-radio",
        "Night Radio",
        include_str!("../../../../../plots/night-radio/main.conduit"),
        FaceProfile::Annotation,
    ),
    (
        "secret-knock-demo",
        "Secret Knock",
        include_str!("../../../../../plots/secret-knock/main.conduit"),
        FaceProfile::PatternComparison,
    ),
    (
        "button_across_room",
        "Button Across the Room",
        include_str!("../../../../../plots/button-across-room/main.conduit"),
        FaceProfile::Annotation,
    ),
];

#[derive(Serialize)]
pub(super) struct Gallery {
    schema: &'static str,
    maximum_plots: usize,
    plots: Vec<GalleryPlot>,
}

#[derive(Serialize)]
struct GalleryPlot {
    name: &'static str,
    title: &'static str,
    category: &'static str,
    description: &'static str,
    instruction: &'static str,
    note: &'static str,
    source: &'static str,
    source_document_id: String,
    checked_plot_id: String,
    face_profile: u8,
    required_kinds: Vec<String>,
    realizability: GalleryRealizability,
}

#[derive(Serialize)]
struct GalleryRealizability {
    status: &'static str,
    current_offer_count: usize,
    required_kind_count: usize,
    requirements: Vec<GalleryRequirement>,
}

#[derive(Serialize)]
struct GalleryRequirement {
    kind_id: String,
    offer_state: &'static str,
    realization_class: Option<&'static str>,
}

pub(super) fn reviewed_gallery() -> Result<Gallery, String> {
    let mut plots = Vec::with_capacity(REVIEWED_SOURCES.len());
    for (name, title, source, face) in REVIEWED_SOURCES {
        let (startup, mut profile) = crate::installed_browser::catalogs_for_face(face)?;
        let host = crate::installed_browser::advertisement_for_face(
            "browser/gallery".into(),
            "browser/gallery-boot".into(),
            face,
        );
        let syntax = conduit_plot::parse_syntax_document_with_glyph_notations(source, &startup);
        if let Some(diagnostic) = syntax.diagnostics.first() {
            return Err(format!(
                "parse reviewed Gallery Plot {name}: {}",
                diagnostic.message
            ));
        }
        let checked = conduit_plot::check_syntax_document_with_literal_constructors(
            &syntax, &startup, &profile,
        )
        .map_err(|error| format!("check reviewed Gallery Plot {name}: {error:?}"))?;
        let selector_offers =
            crate::installed_browser::catalogs::install_checked_structured_selectors(
                &checked,
                &mut profile,
            )?;
        let plot = checked
            .plots
            .iter()
            .find(|plot| plot.name == name)
            .ok_or_else(|| format!("reviewed Gallery source does not define {name}"))?;
        let expanded = conduit_plot::expand_canonical_plot(&checked, name, &profile)
            .map_err(|error| format!("expand reviewed Gallery Plot {name}: {error:?}"))?;
        // Dynamic Back offers are derived from the exact checked expansion,
        // just as in the executable tour. A typed KEEP is not a blanket
        // advertised capability and cannot be inferred from Kind alone.
        let dynamic_offers =
            crate::installed_browser::catalogs::offers_for_expanded_pure_expressions(&expanded)?;
        let state_class = checked_state_class(&expanded, &host, &dynamic_offers)?;
        let mut required_kinds = expanded
            .gears
            .iter()
            .map(|gear| gear.kind_id.as_str().to_owned())
            .collect::<Vec<_>>();
        required_kinds.sort();
        required_kinds.dedup();
        let requirements = required_kinds
            .iter()
            .map(|kind| {
                let offer = host
                    .capabilities
                    .iter()
                    .find(|entry| entry.kind_id.as_str() == kind);
                let selector_offer = selector_offers
                    .iter()
                    .find(|entry| entry.kind_id.as_str() == kind);
                let realization_class = if kind == conduit_core::STATE_VALUE_KIND {
                    state_class
                } else {
                    offer
                        .map(|entry| {
                            if entry.host_calls.is_empty() {
                                "pure-kernel-or-local"
                            } else {
                                "bounded-browser-host-call"
                            }
                        })
                        .or_else(|| selector_offer.map(|_| "kernel-transform"))
                };
                GalleryRequirement {
                    kind_id: kind.clone(),
                    offer_state: if realization_class.is_some() {
                        "current-host-offer"
                    } else {
                        "not-currently-offered"
                    },
                    realization_class,
                }
            })
            .collect::<Vec<_>>();
        let current_offer_count = requirements
            .iter()
            .filter(|requirement| requirement.offer_state == "current-host-offer")
            .count();
        let (category, description, instruction, note) =
            conduit_tour_model::gallery_experience(name);
        plots.push(GalleryPlot {
            name,
            title,
            category,
            description,
            instruction,
            note,
            source,
            source_document_id: checked.source_document_id.as_str().into(),
            checked_plot_id: plot.checked_plot_id.as_str().into(),
            face_profile: match face {
                FaceProfile::Annotation => 0,
                FaceProfile::Quantity => 1,
                FaceProfile::NormalizedDurations => 2,
                FaceProfile::PatternComparison => 3,
            },
            required_kinds,
            realizability: GalleryRealizability {
                status: if current_offer_count == requirements.len() {
                    "runnable-on-current-browser-host"
                } else {
                    "missing-current-host-offer"
                },
                current_offer_count,
                required_kind_count: requirements.len(),
                requirements,
            },
        });
    }
    Ok(Gallery {
        schema: "conduit.tour/reviewed-plot-gallery@2",
        maximum_plots: REVIEWED_SOURCES.len(),
        plots,
    })
}

/// Report offer compatibility, not acquisition. State offers must be the exact
/// checked type/lifetime Backs and fit the actual browser residence profile and
/// Host pool; an arbitrary same-Kind capability cannot make KEEP available.
fn checked_state_class(
    expanded: &conduit_plot::ExpandedCanonicalPlot,
    host: &conduit_core::HostAdvertisement,
    dynamic_offers: &[conduit_core::CapabilityOffer],
) -> Result<Option<&'static str>, String> {
    let profile = crate::installed_browser::typed_state::storage_profile();
    let Some((cells, _)) = profile.state_storage() else {
        return Ok(None);
    };
    let mut state_count = 0_u16;
    let mut required_slots = 0_u64;
    let mut host_call = false;
    let mut instances = std::collections::BTreeMap::new();
    for gear in expanded
        .gears
        .iter()
        .filter(|gear| gear.kind_id.as_str() == conduit_core::STATE_VALUE_KIND)
    {
        let expected = crate::installed_browser::typed_state::offer_for_expanded(gear)?
            .ok_or("checked Gallery State has no installed Back")?;
        if !gear.accepts_realization(&expected) || !dynamic_offers.contains(&expected) {
            return Ok(None);
        }
        let count = instances
            .entry(expected.capability_id.clone())
            .or_insert(0_u16);
        *count = count
            .checked_add(1)
            .ok_or("Gallery State instance count overflow")?;
        if *count > expected.limits.max_active_instances {
            return Ok(None);
        }
        let Some(retention) = expected.state_retention else {
            return Ok(None);
        };
        match retention.maximum_lifetime {
            conduit_core::StateLifetime::Body if !profile.supports_body_state_residence() => {
                return Ok(None)
            }
            conduit_core::StateLifetime::Wake | conduit_core::StateLifetime::Boot
                if !profile.supports_wake_boot_state_residence() =>
            {
                return Ok(None)
            }
            _ => (),
        }
        state_count = state_count
            .checked_add(1)
            .ok_or("Gallery State count overflow")?;
        required_slots += expected
            .resource_requirements
            .iter()
            .filter(|requirement| {
                requirement.class_id.as_str()
                    == crate::installed_browser::body_state::RESOURCE_CLASS
            })
            .map(|requirement| u64::from(requirement.units))
            .sum::<u64>();
        host_call |= !expected.host_calls.is_empty();
    }
    let available_slots: u64 = host
        .resources
        .iter()
        .filter(|resource| {
            resource.class_id.as_str() == crate::installed_browser::body_state::RESOURCE_CLASS
        })
        .map(|resource| u64::from(resource.capacity_units))
        .sum();
    if state_count == 0 || state_count > cells || required_slots > available_slots {
        return Ok(None);
    }
    Ok(Some(if host_call {
        "bounded-browser-host-call"
    } else {
        "pure-kernel-or-local"
    }))
}

pub(super) fn reviewed_gallery_view(
    query: &str,
    selected_checked_plot_id: Option<&str>,
    creche_url: &str,
    revision: u32,
) -> Result<Vec<u8>, String> {
    let gallery = reviewed_gallery()?;
    let entries = gallery
        .plots
        .iter()
        .map(|plot| {
            let requirements = plot
                .realizability
                .requirements
                .iter()
                .map(|requirement| {
                    let class = match requirement.realization_class {
                        Some("pure-kernel-or-local") => "local",
                        Some("bounded-browser-host-call") => "browser Host",
                        _ => "unrealized",
                    };
                    format!(
                        "{}={}/{}",
                        requirement.kind_id,
                        if requirement.offer_state == "current-host-offer" {
                            "current"
                        } else {
                            "missing"
                        },
                        class
                    )
                })
                .collect::<Vec<_>>();
            conduit_tour_model::TourGalleryEntry {
                title: plot.title.into(),
                category: plot.category.into(),
                description: plot.description.into(),
                checked_plot_id: plot.checked_plot_id.clone(),
                realization: bounded_realization_summary(
                    &requirements,
                    plot.realizability.current_offer_count,
                    plot.realizability.required_kind_count,
                    plot.realizability.status == "runnable-on-current-browser-host",
                ),
                search_terms: plot.required_kinds.join(" "),
                runnable: plot.realizability.status == "runnable-on-current-browser-host",
                handoff: plot_handoff(creche_url, plot),
            }
        })
        .collect();
    conduit_tour_model::TourGalleryState {
        revision,
        query: query.into(),
        selected_checked_plot_id: selected_checked_plot_id.map(Into::into),
        entries,
    }
    .face()
    .map_err(|error| format!("describe reviewed Gallery: {error:?}"))?
    .lower()
    .map_err(|error| format!("lower reviewed Gallery: {error:?}"))?
    .encode()
    .map_err(|error| format!("encode reviewed Gallery: {error:?}"))
}

fn bounded_realization_summary(
    requirements: &[String],
    current: usize,
    required: usize,
    runnable: bool,
) -> String {
    const REQUIREMENT_BYTES: usize = 160;
    let mut shown = String::new();
    let mut shown_count = 0;
    for requirement in requirements {
        let separator = if shown.is_empty() { "" } else { "; " };
        if shown.len() + separator.len() + requirement.len() > REQUIREMENT_BYTES {
            break;
        }
        shown.push_str(separator);
        shown.push_str(requirement);
        shown_count += 1;
    }
    let omitted = requirements.len() - shown_count;
    format!(
        "Kinds: {shown}{}. Offers {current}/{required}; {}.",
        if omitted == 0 {
            String::new()
        } else {
            format!("; +{omitted} more exact requirements")
        },
        if runnable {
            "runnable here"
        } else {
            "not runnable here"
        }
    )
}

fn plot_handoff(creche_url: &str, plot: &GalleryPlot) -> String {
    format!(
        "{}{}plot={}&source_document_id={}&checked_plot_id={}",
        creche_url,
        if creche_url.contains('?') { "&" } else { "?" },
        percent_encode(plot.name),
        percent_encode(&plot.source_document_id),
        percent_encode(&plot.checked_plot_id),
    )
}

fn percent_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            use core::fmt::Write;
            write!(&mut encoded, "%{byte:02X}").expect("writing to a String cannot fail");
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallery_projects_exact_checked_canonical_sources() {
        let gallery = reviewed_gallery().unwrap();
        assert_eq!(gallery.maximum_plots, REVIEWED_SOURCES.len());
        assert_eq!(gallery.plots.len(), REVIEWED_SOURCES.len());
        let morse = gallery
            .plots
            .iter()
            .find(|plot| plot.name == "morse_network")
            .unwrap();
        assert_eq!(
            morse.source,
            include_str!("../../../../../plots/morse-network/main.conduit")
        );
        assert!(morse.required_kinds.contains(&"text/morse".to_owned()));
        assert!(morse.required_kinds.contains(&"face/indicator".to_owned()));
        assert_eq!(
            gallery
                .plots
                .iter()
                .find(|plot| plot.name == "secret-knock-demo")
                .unwrap()
                .face_profile,
            3
        );
        let lantern = gallery
            .plots
            .iter()
            .find(|plot| plot.name == "memory_lantern")
            .unwrap();
        let state = lantern
            .realizability
            .requirements
            .iter()
            .find(|requirement| requirement.kind_id == conduit_core::STATE_VALUE_KIND)
            .unwrap();
        assert_eq!(state.realization_class, Some("bounded-browser-host-call"));
        for plot in gallery.plots {
            assert!(!plot.source_document_id.is_empty());
            assert!(!plot.checked_plot_id.is_empty());
            assert!(plot.source.contains(&format!("plot {}", plot.name)));
            assert!(!plot.required_kinds.is_empty());
            assert_eq!(
                plot.realizability.status,
                "runnable-on-current-browser-host"
            );
            assert_eq!(
                plot.realizability.current_offer_count,
                plot.realizability.required_kind_count
            );
            assert!(plot.realizability.requirements.iter().all(|requirement| {
                requirement.offer_state == "current-host-offer"
                    && requirement.realization_class.is_some()
            }));
        }
    }

    #[test]
    fn gallery_state_requires_exact_keep_offer_and_advertised_residence() {
        let (startup, profile) =
            crate::installed_browser::catalogs_for_face(FaceProfile::Annotation).unwrap();
        let source = include_str!("../../../../../plots/memory-lantern/main.conduit");
        let syntax = conduit_plot::parse_syntax_document_with_glyph_notations(source, &startup);
        assert!(syntax.diagnostics.is_empty());
        let checked = conduit_plot::check_syntax_document_with_literal_constructors(
            &syntax, &startup, &profile,
        )
        .unwrap();
        let expanded =
            conduit_plot::expand_canonical_plot(&checked, "memory_lantern", &profile).unwrap();
        let offers =
            crate::installed_browser::catalogs::offers_for_expanded_pure_expressions(&expanded)
                .unwrap();
        let mut host = crate::installed_browser::advertisement_for_face(
            "browser/gallery".into(),
            "browser/gallery-boot".into(),
            FaceProfile::Annotation,
        );
        assert_eq!(
            checked_state_class(&expanded, &host, &offers).unwrap(),
            Some("bounded-browser-host-call")
        );
        assert_eq!(checked_state_class(&expanded, &host, &[]).unwrap(), None);
        host.resources.retain(|resource| {
            resource.class_id.as_str() != crate::installed_browser::body_state::RESOURCE_CLASS
        });
        assert_eq!(
            checked_state_class(&expanded, &host, &offers).unwrap(),
            None
        );
    }

    #[test]
    fn gallery_view_uses_the_product_semantic_model_and_exact_handoffs() {
        let encoded = reviewed_gallery_view("", None, "/conduit/workspace/", 4).unwrap();
        let view = conduit_face::ApplicationView::decode(&encoded).unwrap();
        assert_eq!(view.revision, 4);
        assert_eq!(
            view.nodes
                .iter()
                .filter(|node| node.component == conduit_face::ApplicationComponent::Panel)
                .count(),
            REVIEWED_SOURCES.len()
        );
        let handoff = view
            .nodes
            .iter()
            .filter(|node| node.component == conduit_face::ApplicationComponent::Link)
            .find(|node| node.value.contains("plot=memory_lantern"))
            .unwrap();
        assert!(handoff
            .value
            .starts_with("/conduit/workspace/?plot=memory_lantern"));
        assert!(handoff.value.contains("checked_plot_id="));
    }

    #[test]
    fn dense_gallery_requirements_remain_truthful_within_the_view_text_bound() {
        let summary = bounded_realization_summary(
            &(0..20)
                .map(|index| format!("semantic/requirement-{index}=current/local"))
                .collect::<Vec<_>>(),
            20,
            20,
            true,
        );
        assert!(summary.len() <= conduit_face::MAX_APPLICATION_VIEW_TEXT_BYTES - 20);
        assert!(summary.contains("more exact requirements"));
        assert!(summary.contains("Offers 20/20; runnable here"));
    }
}
