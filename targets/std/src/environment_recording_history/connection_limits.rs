//! Pure queue admission for the exact captured-history Source's typed Cords.
use conduit_planner::{ConnectionEndpoints, ConnectionQueueLimits};
use conduit_plot::ExpandedCanonicalPlot;
use std::collections::BTreeMap;

pub fn environment_recording_history_connection_limits(
    plot: &ExpandedCanonicalPlot,
) -> Result<BTreeMap<ConnectionEndpoints, ConnectionQueueLimits>, String> {
    use conduit_dht11_observation::reported_generation;
    use conduit_semantic_catalog::{
        ENVIRONMENT_RECORDING_HISTORY_KIND as SINGLE,
        ENVIRONMENT_RECORDING_PAIR_HISTORY_KIND as PAIR,
    };
    let source = |id| {
        plot.gears
            .iter()
            .find(|gear| &gear.gear_id == id)
            .map(|gear| gear.kind_id.as_str())
    };
    let mut limits = BTreeMap::new();
    for connection in &plot.connections {
        let bytes = match (
            connection.source_port_id.as_str(),
            source(&connection.source_gear_id),
            connection.sink_port_id.as_str(),
            source(&connection.sink_gear_id),
        ) {
            ("observations", Some(SINGLE), _, _) => reported_generation::maximum_canonical_bytes(),
            ("observations", Some(PAIR), _, _) => {
                reported_generation::pair::maximum_canonical_bytes()
            }
            (_, _, "tick", Some(SINGLE | PAIR)) => Ok(conduit_time::TICK_ENCODED_LEN),
            _ => continue,
        }
        .map_err(|why| format!("captured history queue profile: {why:?}"))?;
        limits.insert(
            (
                connection.source_gear_id.clone(),
                connection.source_port_id.clone(),
                connection.sink_gear_id.clone(),
                connection.sink_port_id.clone(),
            ),
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: bytes,
            },
        );
    }
    Ok(limits)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_recording_source_uses_the_same_exact_typed_bounds() {
        use conduit_plot::*;
        let mut startup = StartupCatalog::new();
        let mut catalog = ProfileCatalog::new();
        conduit_time::install_time_every_catalog(&mut startup, &mut catalog).unwrap();
        conduit_semantic_catalog::install_environment_recording_history_kind(
            &mut startup,
            &mut catalog,
        )
        .unwrap();
        conduit_semantic_catalog::install_reported_generation_face_kind(&mut startup, &mut catalog)
            .unwrap();
        let checked = check_syntax_document(
            &parse_syntax_document(include_str!(
                "../../../../plots/environment-recording-history/main.conduit"
            )),
            &startup,
        )
        .unwrap();
        let plot = expand_canonical_plot_for_authoring(
            &checked,
            "environment-recording-history",
            &catalog,
        )
        .unwrap()
        .expanded;
        let limits = environment_recording_history_connection_limits(&plot).unwrap();
        assert_eq!(limits.len(), 2);
        let mut capacities = limits
            .values()
            .map(|limit| {
                assert_eq!(limit.item_capacity, 1);
                limit.byte_capacity
            })
            .collect::<Vec<_>>();
        let mut wrong_kind = plot.clone();
        wrong_kind
            .gears
            .iter_mut()
            .find(|gear| {
                gear.kind_id.as_str()
                    == conduit_semantic_catalog::ENVIRONMENT_RECORDING_HISTORY_KIND
            })
            .unwrap()
            .kind_id = "example/not-history".into();
        assert!(environment_recording_history_connection_limits(&wrong_kind)
            .unwrap()
            .is_empty());
        let mut wrong_ports = plot;
        for cord in &mut wrong_ports.connections {
            if cord.sink_port_id.as_str() == "tick" {
                cord.sink_port_id = "other-tick".into();
            }
            if cord.source_port_id.as_str() == "observations" {
                cord.source_port_id = "other-observations".into();
            }
        }
        assert!(
            environment_recording_history_connection_limits(&wrong_ports)
                .unwrap()
                .is_empty()
        );
        capacities.sort_unstable();
        assert_eq!(
            capacities,
            [
                conduit_time::TICK_ENCODED_LEN,
                conduit_dht11_observation::reported_generation::maximum_canonical_bytes().unwrap()
            ]
        );
    }
    #[test]
    fn paired_history_admits_one_exact_pair_without_changing_the_tick_cord() {
        use conduit_plot::*;
        let mut startup = StartupCatalog::new();
        let mut catalog = ProfileCatalog::new();
        conduit_time::install_time_every_catalog(&mut startup, &mut catalog).unwrap();
        conduit_semantic_catalog::install_environment_recording_history_kind(
            &mut startup,
            &mut catalog,
        )
        .unwrap();
        conduit_semantic_catalog::install_reported_generation_face_kind(&mut startup, &mut catalog)
            .unwrap();
        let source =
            include_str!("../../../../plots/environment-recording-pair-history/main.conduit");
        let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
        let plot = expand_canonical_plot_for_authoring(
            &checked,
            "environment-recording-pair-history",
            &catalog,
        )
        .unwrap()
        .expanded;
        let bounds = environment_recording_history_connection_limits(&plot).unwrap();
        assert_eq!(bounds.len(), 2);
        for ((_, port, _, _), limit) in bounds {
            assert_eq!(limit.item_capacity, 1);
            let expected = match port.as_str() {
                "observations" => {
                    conduit_dht11_observation::reported_generation::pair::maximum_canonical_bytes()
                        .unwrap()
                }
                "tick" => conduit_time::TICK_ENCODED_LEN,
                other => panic!("unexpected paired History output port: {other}"),
            };
            assert_eq!(limit.byte_capacity, expected);
        }
    }
}
