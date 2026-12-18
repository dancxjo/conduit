use super::*;

#[test]
fn cohort_selection_preserves_exact_cord_limits_and_refuses_duplicates() {
    let mut plot: PlotSelection = serde_json::from_value(serde_json::json!({
        "checked_plot_id": "plot/checked",
        "placements": [],
        "lines": [],
        "queue_items": 4,
        "queue_bytes": 256,
        "cords": [{
            "source_gear": "capture/microphone",
            "source_port": "pcm",
            "sink_gear": "capture/window",
            "sink_port": "frames",
            "queue_items": 1,
            "queue_bytes": 1309
        }]
    }))
    .unwrap();
    let prepared = plot.prepare().unwrap();
    let limits = prepared
        .cord_limits
        .get(&(
            "capture/microphone".into(),
            "pcm".into(),
            "capture/window".into(),
            "frames".into(),
        ))
        .unwrap();
    assert_eq!((limits.item_capacity, limits.byte_capacity), (1, 1309));
    plot.cords.push(plot.cords[0].clone());
    assert!(plot.prepare().is_err());
}

#[test]
fn cohort_selection_preserves_exact_gear_host_and_back_choices() {
    let mut plot: PlotSelection = serde_json::from_value(serde_json::json!({
        "checked_plot_id": "plot/checked",
        "placements": [{"gear": "clock/source", "host": "host/a", "capability": "back/tick"}],
        "lines": [],
        "queue_items": 1,
        "queue_bytes": 8
    }))
    .unwrap();
    let choices = plot.prepare().unwrap();
    let selected = choices
        .placements
        .by_gear
        .get(&GearId::from("clock/source"))
        .unwrap();
    assert_eq!(selected.host_id, HostId::from("host/a"));
    assert_eq!(selected.capability_id, CapabilityId::from("back/tick"));
    assert!(choices.cord_limits.is_empty());
    plot.placements.push(SelectedPlacement {
        gear: "clock/source".into(),
        host: "host/b".into(),
        capability: "back/foreign".into(),
    });
    assert!(plot.prepare().is_err());
}
