//! One registered installed Source Back inventory and conservative checked
//! dependency proof. Unknown/synthesized/recursive forms retain the original
//! full preparation; no offer, authority or realization selection is inferred.
use conduit_plot::{
    CanonicalBackCatalog, CanonicalStartupValue, CheckedCanonicalGear, CheckedCordStage,
    CheckedSyntaxDocument, ProfileCatalog, StartupCatalog,
};

type Installer =
    fn(&StartupCatalog, &ProfileCatalog, &mut CanonicalBackCatalog) -> Result<(), String>;

struct BackFamily {
    kinds: &'static [&'static str],
    install: Installer,
}

// Exactly the historical installed families, in their original order. The
// demand proof and full installation consume the same registration table.
const BACK_FAMILIES: &[BackFamily] = &[
    BackFamily {
        kinds: &[
            conduit_text::TEXT_MORSE_KIND,
            conduit_text::TEXT_MORSE_SYMBOLS_KIND,
            conduit_text::MORSE_TEXT_KIND,
        ],
        install: conduit_text::install_morse_backs,
    },
    BackFamily {
        kinds: &[conduit_data::MEASUREMENT_PLOT_SOURCE_KIND],
        install: conduit_data::install_measurement_plot_source_back,
    },
    BackFamily {
        kinds: &[conduit_semantic_catalog::GARDEN_ENRICHED_STEP_KIND],
        install: conduit_semantic_catalog::install_signal_garden_backs,
    },
    BackFamily {
        kinds: &[conduit_tongues::STREAMING_SPEECH_RECOGNIZE_KIND],
        install: conduit_tongues::install_single_shot_streaming_recognition_back,
    },
];

pub(crate) fn backs(
    startup: &StartupCatalog,
    profile: &ProfileCatalog,
) -> Result<CanonicalBackCatalog, String> {
    let mut backs = CanonicalBackCatalog::new();
    for family in BACK_FAMILIES {
        (family.install)(startup, profile, &mut backs)?;
    }
    let expected: Vec<_> = BACK_FAMILIES
        .iter()
        .flat_map(|family| family.kinds.iter().copied())
        .collect();
    if !backs.has_exact_kinds(&expected) {
        return Err(
            "installed browser Source Back registration does not match its exact demand inventory"
                .into(),
        );
    }
    Ok(backs)
}

fn registered_back(kind: &str) -> bool {
    BACK_FAMILIES
        .iter()
        .any(|family| family.kinds.contains(&kind))
}

/// Prove that expansion cannot ask for any registered Source Back. This is
/// deliberately a narrow *negative* proof, not a selector for partial
/// families. The ordinary compiler can synthesize/invoke Gears behind other
/// forms and a single demanded Back can invoke transitive Backs. Retain the
/// complete original inventory for those cases, not an incomplete closure.
pub(crate) fn checked_requires_full_backs(
    document: &CheckedSyntaxDocument,
    profile: &ProfileCatalog,
) -> bool {
    use CanonicalStartupValue::{Literal, Quantity, TemperatureDifference, Unit};
    let explicit_primitive = |gear: &CheckedCanonicalGear| {
        gear.activation.is_none()
            && gear.retained.is_none()
            && !registered_back(&gear.kind)
            && !document.plots.iter().any(|plot| plot.name == gear.kind)
            && profile.get(&conduit_core::kind_id(&gear.kind)).is_some()
            && gear.startup_bindings.iter().all(|binding| {
                matches!(
                    binding.value,
                    Literal(_) | Quantity(_) | Unit(_) | TemperatureDifference(_)
                )
            })
    };
    !document.native_types.is_empty()
        || !document.type_forms.is_empty()
        || !document.glyph_notations.is_empty()
        || !document.source_sugar_expansions.is_empty()
        || document.plots.iter().any(|plot| {
            !plot.startup_parameters.is_empty()
                || !plot.runtime_ports.is_empty()
                || !plot.local_values.is_empty()
                || !plot.pools.is_empty()
                || !plot.gears.iter().all(explicit_primitive)
                || plot
                    .cords
                    .iter()
                    .flat_map(|cord| &cord.stages)
                    .any(|stage| match stage {
                        CheckedCordStage::Reference(_) => false,
                        CheckedCordStage::InlineGear(gear)
                        | CheckedCordStage::RelationalGear { gear, .. } => {
                            !explicit_primitive(gear)
                        }
                        _ => true,
                    })
        })
}

#[cfg(test)]
#[path = "back_selection/tests.rs"]
mod tests;
