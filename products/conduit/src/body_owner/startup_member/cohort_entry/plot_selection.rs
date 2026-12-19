//! Exact placement and queue selections for one cohort Plot.
use conduit_core::{
    CapabilityId, CheckedPlotId, ConnectionTrack, GearId, HostId, LineId, LineOffer, PortDirection,
    PortId,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    cords: Vec<SelectedCord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    fore: Vec<SelectedFore>,
    lines: Vec<SelectedLine>,
    pub(super) queue_items: u16,
    pub(super) queue_bytes: u32,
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
struct SelectedCord {
    source_gear: GearId,
    source_port: PortId,
    sink_gear: GearId,
    sink_port: PortId,
    queue_items: u16,
    queue_bytes: u32,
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
struct SelectedFore {
    direction: PortDirection,
    port: PortId,
    track: ConnectionTrack,
    queue_items: u16,
    queue_bytes: u32,
}

pub(super) struct PlotChoices {
    pub(super) placements: PlacementChoices,
    pub(super) line_candidates: BTreeMap<(GearId, GearId), Vec<LineId>>,
    pub(super) line_offers: Vec<LineOffer>,
    pub(super) fore_limits: BTreeMap<ForeBoundaryKey, ConnectionQueueLimits>,
    pub(super) cord_limits: BTreeMap<ConnectionEndpoints, ConnectionQueueLimits>,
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
        let mut cord_limits = BTreeMap::new();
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
            if cord_limits.insert(endpoints, limits).is_some() {
                return Err("startup member Plot repeats a Cord queue selection".into());
            }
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
        Ok(PlotChoices {
            placements: PlacementChoices {
                by_gear: placements,
            },
            line_candidates,
            line_offers: line_offers.into_values().collect(),
            fore_limits,
            cord_limits,
        })
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
