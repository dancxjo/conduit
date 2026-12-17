//! Decode and validate one Plot's bounded cohort placement and queue selections.

use conduit_core::{
    CapabilityId, CheckedPlotId, ConnectionTrack, GearId, HostId, LineId, LineOffer, PortDirection,
    PortId, RealizationAdvertisement, ResourceObservation,
};
use conduit_planner::{
    ConnectionEndpoints, ConnectionQueueLimits, ForeBoundaryKey, PlacementChoice, PlacementChoices,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PlotSelection {
    pub(super) checked_plot_id: CheckedPlotId,
    placements: Vec<SelectedPlacement>,
    lines: Vec<SelectedLine>,
    pub(super) queue_items: u16,
    pub(super) queue_bytes: u32,
    #[serde(default)]
    fore: Vec<SelectedFore>,
    #[serde(default)]
    cords: Vec<SelectedCord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) realizations: Vec<RealizationAdvertisement>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) resource_observations: Vec<ResourceObservation>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectedFore {
    direction: PortDirection,
    port: PortId,
    track: ConnectionTrack,
    queue_items: u16,
    queue_bytes: u32,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectedPlacement {
    gear: GearId,
    host: HostId,
    capability: CapabilityId,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectedLine {
    source: GearId,
    sink: GearId,
    offer: LineOffer,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectedCord {
    source_gear: GearId,
    source_port: PortId,
    sink_gear: GearId,
    sink_port: PortId,
    queue_items: u16,
    queue_bytes: u32,
}

pub(super) struct PlotChoices {
    pub(super) placements: PlacementChoices,
    pub(super) line_candidates: BTreeMap<(GearId, GearId), Vec<LineId>>,
    pub(super) line_offers: Vec<LineOffer>,
    pub(super) fore_limits: BTreeMap<ForeBoundaryKey, ConnectionQueueLimits>,
    pub(super) connection_limits: BTreeMap<ConnectionEndpoints, ConnectionQueueLimits>,
}

impl PlotSelection {
    pub(super) fn prepare(&self) -> Result<PlotChoices, String> {
        let mut placements = BTreeMap::new();
        for item in &self.placements {
            let choice = PlacementChoice {
                host_id: item.host.clone(),
                capability_id: item.capability.clone(),
            };
            if placements.insert(item.gear.clone(), choice).is_some() {
                return Err("startup member Plot repeats a Gear placement".into());
            }
        }
        let mut line_candidates = BTreeMap::<_, Vec<_>>::new();
        let mut line_offers = BTreeMap::new();
        for item in &self.lines {
            let id = item.offer.line_id.clone();
            if item.offer.binding.base.as_str()
                != conduit_std_host::remote_cord_sessions::MEMBER_PROTECTED_TCP_BASE
                || line_offers
                    .get(&id)
                    .is_some_and(|previous| previous != &item.offer)
            {
                return Err("startup member Plot requires exact protected TCP offers".into());
            }
            let candidates = line_candidates
                .entry((item.source.clone(), item.sink.clone()))
                .or_default();
            if candidates.contains(&id) {
                return Err("startup member Plot repeats a Line selection".into());
            }
            candidates.push(id.clone());
            line_offers.insert(id, item.offer.clone());
        }
        if self.queue_items == 0 || self.queue_bytes == 0 {
            return Err("startup member Plot requires finite nonzero queue bounds".into());
        }
        let mut fore_limits = BTreeMap::new();
        for binding in &self.fore {
            let key = ForeBoundaryKey {
                direction: binding.direction,
                front_port_id: binding.port.clone(),
                track: binding.track,
            };
            let limits = ConnectionQueueLimits {
                item_capacity: binding.queue_items,
                byte_capacity: binding.queue_bytes,
            };
            if limits.item_capacity == 0
                || limits.byte_capacity == 0
                || fore_limits.insert(key, limits).is_some()
            {
                return Err("startup member Plot requires unique nonzero Fore queue bounds".into());
            }
        }
        let mut connection_limits = BTreeMap::new();
        for cord in &self.cords {
            let endpoints = (
                cord.source_gear.clone(),
                cord.source_port.clone(),
                cord.sink_gear.clone(),
                cord.sink_port.clone(),
            );
            let limits = ConnectionQueueLimits {
                item_capacity: cord.queue_items,
                byte_capacity: cord.queue_bytes,
            };
            if limits.item_capacity == 0
                || limits.byte_capacity == 0
                || connection_limits.insert(endpoints, limits).is_some()
            {
                return Err("startup member Plot requires unique nonzero Cord queue bounds".into());
            }
        }
        Ok(PlotChoices {
            placements: PlacementChoices {
                by_gear: placements,
            },
            line_candidates,
            line_offers: line_offers.into_values().collect(),
            fore_limits,
            connection_limits,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cohort_selection_preserves_distinct_cord_bounds() {
        let mut plot: PlotSelection = serde_json::from_value(serde_json::json!({
            "checked_plot_id": "plot/checked",
            "placements": [],
            "lines": [],
            "queue_items": 1,
            "queue_bytes": 16_413,
            "cords": [{
                "source_gear": "listen/endpoint",
                "source_port": "clip",
                "sink_gear": "listen/recognizer",
                "sink_port": "clip",
                "queue_items": 1,
                "queue_bytes": 193_565
            }]
        }))
        .unwrap();
        let cord = (
            "listen/endpoint".into(),
            "clip".into(),
            "listen/recognizer".into(),
            "clip".into(),
        );
        assert_eq!(
            plot.prepare().unwrap().connection_limits[&cord].byte_capacity,
            193_565
        );
        assert_eq!(plot.queue_bytes, 16_413);
        plot.cords.push(plot.cords[0].clone());
        assert!(plot.prepare().is_err());
        plot.cords.pop();
        plot.cords[0].queue_bytes = 0;
        assert!(plot.prepare().is_err());
    }

    #[test]
    fn cohort_selection_preserves_distinct_payload_and_close_fore_bounds() {
        let mut plot: PlotSelection = serde_json::from_value(serde_json::json!({
            "checked_plot_id": "plot/checked",
            "placements": [],
            "lines": [],
            "queue_items": 1,
            "queue_bytes": 8,
            "fore": [
                {"direction": "Output", "port": "turn", "track": "payload", "queue_items": 2, "queue_bytes": 4096},
                {"direction": "Output", "port": "turn", "track": "normal-close", "queue_items": 1, "queue_bytes": 1}
            ]
        }))
        .unwrap();
        let key = |track| ForeBoundaryKey {
            direction: PortDirection::Output,
            front_port_id: "turn".into(),
            track,
        };
        let prepared = plot.prepare().unwrap();
        assert_eq!(
            prepared.fore_limits[&key(ConnectionTrack::Payload)].byte_capacity,
            4096
        );
        assert_eq!(
            prepared.fore_limits[&key(ConnectionTrack::NormalClose)].byte_capacity,
            1
        );

        plot.fore[1].track = ConnectionTrack::Payload;
        assert!(plot.prepare().is_err());
        plot.fore[1].track = ConnectionTrack::NormalClose;
        plot.fore[1].queue_bytes = 0;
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
        plot.placements.push(SelectedPlacement {
            gear: "clock/source".into(),
            host: "host/b".into(),
            capability: "back/foreign".into(),
        });
        assert!(plot.prepare().is_err());
    }
}
