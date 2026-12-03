//! Decode a planned browser manifestation for the selected display.
use super::protocol::IndicatorSegment;

pub(super) struct DecodedManifestation {
    pub unit_millis: u16,
    pub segments: Vec<IndicatorSegment>,
    pub text: Option<String>,
    pub local_time: Option<String>,
}

pub(super) fn decode_manifestation(
    manifestation: &crate::installed_browser::BrowserManifestation,
) -> Result<DecodedManifestation, String> {
    if manifestation.kind_id == conduit_semantic_catalog::AMBIENT_CLOCK_FACE_KIND {
        let (time, text) =
            crate::installed_browser::ambient_clock_face::readout(&manifestation.canonical_value)?;
        return Ok(DecodedManifestation {
            unit_millis: 0,
            segments: Vec::new(),
            text: Some(text),
            local_time: Some(time),
        });
    }
    let (unit_millis, segments, text) = decode_value(manifestation)?;
    Ok(DecodedManifestation {
        unit_millis,
        segments,
        text,
        local_time: None,
    })
}

fn decode_value(
    manifestation: &crate::installed_browser::BrowserManifestation,
) -> Result<(u16, Vec<IndicatorSegment>, Option<String>), String> {
    match manifestation.kind_id {
        conduit_semantic_catalog::INDICATOR_FACE_KIND => {
            let pattern = conduit_text::MorsePattern::decode(&manifestation.canonical_value)
                .map_err(|error| format!("decode planned indicator effect: {error:?}"))?;
            Ok((
                pattern.unit_millis,
                pattern
                    .segments
                    .into_iter()
                    .map(|segment| IndicatorSegment {
                        level: *segment.level(),
                        units: *segment.units(),
                    })
                    .collect(),
                None,
            ))
        }
        conduit_semantic_catalog::TEXT_FACE_KIND => {
            let text = String::from_utf8(manifestation.canonical_value.clone())
                .map_err(|_| "planned text manifestation is not UTF-8")?;
            Ok((0, Vec::new(), Some(text)))
        }
        conduit_semantic_catalog::APPLICATION_VIEW_FACE_KIND => {
            conduit_face::ApplicationView::decode(&manifestation.canonical_value)
                .map_err(|error| format!("decode planned application view: {error:?}"))?;
            Ok((0, Vec::new(), None))
        }
        conduit_data::MEASUREMENT_PLOT_FACE_KIND => {
            let value = conduit_core::StructuredInfoValue::from_canonical_bytes(
                &manifestation.canonical_value,
            )
            .map_err(|error| format!("decode measurement plot manifestation: {error:?}"))?;
            if value.value_type() != &conduit_data::measurement_plot_series_type() {
                return Err("measurement plot manifestation has the wrong exact type".into());
            }
            let conduit_core::StructuredInfoValueShape::Leaf(payload) = value.shape() else {
                return Err("measurement plot manifestation is not an exact leaf".into());
            };
            let series = conduit_data::decode_measurement_plot_series(payload)
                .map_err(|error| format!("decode measurement plot manifestation: {error:?}"))?;
            Ok((
                0,
                Vec::new(),
                Some(format!(
                    "plot {} samples · {} omitted",
                    series.source_samples(),
                    series.omitted_samples()
                )),
            ))
        }
        conduit_face::GENERATED_MANIFESTATION_CANDIDATE_KIND => {
            serde_json::from_slice::<conduit_face::GeneratedManifestationCandidate>(
                &manifestation.canonical_value,
            )
            .map_err(|error| format!("decode generated manifestation candidate: {error}"))?;
            Err(
                "generated manifestation candidate requires semantic validation before browser face"
                    .into(),
            )
        }
        conduit_data::MEASUREMENT_THRESHOLD_FACE_KIND => {
            let value = conduit_core::StructuredInfoValue::from_canonical_bytes(
                &manifestation.canonical_value,
            )
            .map_err(|error| format!("decode measurement threshold manifestation: {error:?}"))?;
            if value.value_type() != &conduit_data::measurement_threshold_decision_type() {
                return Err("measurement threshold manifestation has the wrong exact type".into());
            }
            let conduit_core::StructuredInfoValueShape::Leaf(payload) = value.shape() else {
                return Err("measurement threshold manifestation is not an exact leaf".into());
            };
            let decision =
                conduit_data::decode_measurement_threshold_decision(payload).map_err(|error| {
                    format!("decode measurement threshold manifestation: {error:?}")
                })?;
            Ok((
                0,
                Vec::new(),
                Some(format!(
                    "threshold {:?} · {:?}",
                    decision.state, decision.transition
                )),
            ))
        }
        conduit_semantic_catalog::STRUCTURED_FACE_KIND => {
            let value = conduit_core::StructuredInfoValue::from_canonical_bytes(
                &manifestation.canonical_value,
            )
            .map_err(|error| format!("decode structured manifestation: {error:?}"))?;
            if value.value_type() == &conduit_semantic_catalog::pattern_comparison_type() {
                return Ok((
                    0,
                    Vec::new(),
                    Some(crate::installed_browser::comparison_face::text(
                        &manifestation.canonical_value,
                    )?),
                ));
            }
            if value.value_type() == &conduit_semantic_catalog::normalized_duration_sequence_type()
            {
                return Ok((
                    0,
                    Vec::new(),
                    Some(crate::installed_browser::normalized_face::text(
                        &manifestation.canonical_value,
                    )?),
                ));
            }
            if value.value_type() == &conduit_semantic_catalog::wrapped_quantity_type() {
                let quantity =
                    crate::installed_browser::decode_quantity_leaf(&manifestation.canonical_value)?;
                return Ok((0, Vec::new(), Some(quantity_text(quantity))));
            }
            if value.value_type() != &conduit_language::annotation_bundle_four_type() {
                return Err("structured manifestation has the wrong exact type".into());
            }
            Ok((
                0,
                Vec::new(),
                Some(format!(
                    "4 linguistic annotations · {} canonical bytes",
                    manifestation.canonical_value.len()
                )),
            ))
        }
        conduit_semantic_catalog::QUANTITY_FACE_KIND => {
            let quantity =
                crate::installed_browser::decode_quantity_leaf(&manifestation.canonical_value)?;
            Ok((0, Vec::new(), Some(quantity_text(quantity))))
        }
        conduit_semantic_catalog::SCALAR_VALUE_FACE_KIND => {
            let scalar = conduit_core::Scalar::decode(&manifestation.canonical_value)
                .map_err(|error| format!("decode scalar manifestation: {error:?}"))?;
            Ok((0, Vec::new(), Some(format_scalar(scalar))))
        }
        conduit_semantic_catalog::BOOL_VALUE_FACE_KIND => {
            let value = conduit_core::InfoBool::decode(&manifestation.canonical_value)
                .map_err(|error| format!("decode Boolean manifestation: {error:?}"))?;
            Ok((0, Vec::new(), Some(value.get().to_string())))
        }
        conduit_semantic_catalog::BOOL_FACE_KIND => {
            let value = conduit_core::InfoBool::decode(&manifestation.canonical_value)
                .map_err(|error| format!("decode current Boolean manifestation: {error:?}"))?;
            Ok((0, Vec::new(), Some(value.get().to_string())))
        }
        conduit_semantic_catalog::INDICATOR_STATE_FACE_KIND => {
            let value = conduit_core::InfoBool::decode(&manifestation.canonical_value)
                .map_err(|error| format!("decode indicator state manifestation: {error:?}"))?;
            Ok((0, Vec::new(), Some(value.get().to_string())))
        }
        conduit_semantic_catalog::COUNT_FACE_KIND => {
            let encoded: [u8; conduit_semantic_catalog::COUNT_ENCODED_LEN as usize] = manifestation
                .canonical_value
                .as_slice()
                .try_into()
                .map_err(|_| "planned count manifestation is not an exact Count")?;
            Ok((0, Vec::new(), Some(u64::from_le_bytes(encoded).to_string())))
        }
        conduit_semantic_catalog::RESIDENT_WALLPAPER_FACE_KIND => Ok((0, Vec::new(), None)),
        conduit_semantic_catalog::TICK_FACE_KIND => {
            let sequence = conduit_time::decode_tick(&manifestation.canonical_value)
                .map_err(|error| error.to_string())?;
            Ok((0, Vec::new(), Some(sequence.to_string())))
        }
        conduit_semantic_catalog::PULSE_FACE_KIND => {
            let pulse = conduit_time::decode_pulse_observation(&manifestation.canonical_value)
                .map_err(|error| format!("decode pulse manifestation: {error:?}"))?;
            Ok((
                u16::try_from(*pulse.sequence())
                    .map_err(|_| "pulse manifestation sequence exceeds face bound")?,
                Vec::new(),
                Some(format!(
                    "pulse {} · {} ms",
                    pulse.sequence(),
                    pulse.period_ms()
                )),
            ))
        }
        conduit_semantic_catalog::RHYTHM_FACE_KIND => {
            let rhythm = conduit_time::decode_rhythm_state(&manifestation.canonical_value)
                .map_err(|error| format!("decode rhythm manifestation: {error:?}"))?;
            Ok((
                u16::try_from(rhythm.sequence)
                    .map_err(|_| "rhythm manifestation sequence exceeds face bound")?,
                Vec::new(),
                Some(format!(
                    "rhythm {} · next {} ms · period {} ms · peer {}",
                    rhythm.sequence,
                    rhythm.next_pulse_at_ms,
                    rhythm.period_ms,
                    rhythm.expected_peer_sequence
                )),
            ))
        }
        conduit_semantic_catalog::GARDEN_STATE_FACE_KIND => {
            let state =
                conduit_semantic_catalog::decode_garden_state(&manifestation.canonical_value)
                    .map_err(|_| "decode Garden state manifestation: malformed exact state")?;
            Ok((
                state.step,
                Vec::new(),
                Some(format!(
                    "garden step {} · vitality {} · activity {}",
                    state.step,
                    format_scalar(state.vitality),
                    format_scalar(state.activity)
                )),
            ))
        }
        _ => Err("browser manifestation Kind is not installed in the Tour surface".into()),
    }
}

fn format_scalar(value: conduit_core::Scalar) -> String {
    let raw = i128::from(value.raw_microunits());
    let magnitude = raw.abs();
    format!(
        "{}{}.{:06}",
        if raw < 0 { "-" } else { "" },
        magnitude / i128::from(conduit_core::Scalar::SCALE),
        magnitude % i128::from(conduit_core::Scalar::SCALE)
    )
}

fn quantity_text(quantity: conduit_core::Quantity) -> String {
    let magnitude = quantity
        .to_i64(quantity.unit())
        .map(|value| value.to_string())
        .unwrap_or_else(|_| format!("{}e{}", quantity.coefficient(), quantity.exponent()));
    format!("{magnitude} {}", quantity.unit().plot_suffix())
}
