//! Selected IMAGE admission limits, distinct from Linux allocator/RSS limits.
use super::*;
use conduit_host_make::HostBounds;

#[derive(Default)]
struct Shape {
    instances: u64,
    operations: u64,
    queue_items: u64,
    buffered_bytes: u64,
    timer_slots: u64,
    line_sessions: u64,
    evidence_items: u64,
}
fn add(total: &mut u64, value: u64) -> Result<(), String> {
    *total = total
        .checked_add(value)
        .ok_or("selected IMAGE workset shape overflow")?;
    Ok(())
}
impl Shape {
    fn include(&mut self, fragment: &PlanFragment) -> Result<(), String> {
        add(&mut self.instances, fragment.placements.len() as u64)?;
        add(
            &mut self.evidence_items,
            u64::from(fragment.sign_storage_budget.item_capacity),
        )?;
        for placement in &fragment.placements {
            add(&mut self.operations, placement.host_calls.len() as u64)?;
            for resource in &placement.resources {
                if matches!(
                    resource.class_id.as_str(),
                    conduit_core::TIMER_RESOURCE_CLASS
                        | conduit_core::MONOTONIC_MILLISECOND_TIMER_RESOURCE_CLASS
                ) {
                    add(&mut self.timer_slots, u64::from(resource.units))?;
                }
            }
        }
        for connection in &fragment.connections {
            add(&mut self.queue_items, u64::from(connection.item_capacity))?;
            add(
                &mut self.buffered_bytes,
                u64::from(connection.byte_capacity),
            )?;
            add(
                &mut self.line_sessions,
                u64::from(connection.selected_line.is_some()),
            )?;
        }
        for port in &fragment.fore_ports {
            add(&mut self.queue_items, u64::from(port.item_capacity))?;
            add(&mut self.buffered_bytes, u64::from(port.byte_capacity))?;
            add(
                &mut self.line_sessions,
                u64::from(port.selected_line.is_some()),
            )?;
        }
        Ok(())
    }
    fn check(&self, bounds: &HostBounds) -> Result<(), String> {
        for (field, required, available) in [
            (
                "active_instances",
                self.instances,
                u64::from(bounds.active_instances),
            ),
            (
                "operation_slots",
                self.operations,
                u64::from(bounds.operation_slots),
            ),
            (
                "queue_items",
                self.queue_items,
                u64::from(bounds.queue_items),
            ),
            ("buffered_bytes", self.buffered_bytes, bounds.buffered_bytes),
            (
                "timer_slots",
                self.timer_slots,
                u64::from(bounds.timer_slots),
            ),
            (
                "line_sessions",
                self.line_sessions,
                u64::from(bounds.line_sessions),
            ),
            (
                "evidence_items",
                self.evidence_items,
                u64::from(bounds.evidence_items),
            ),
        ] {
            if required > available {
                return Err(format!(
                    "selected IMAGE aggregate {field} requires {required}, admitted {available}"
                ));
            }
        }
        Ok(())
    }
}

impl KernelResourceLedger {
    /// Initial construction only. Retain the exact declared capacities without
    /// changing initialized pools or claiming an OS-wide allocator restriction.
    pub(crate) fn bind_image_bounds(&mut self, bounds: &HostBounds) -> Result<(), String> {
        if self.image_bounds.is_some() || !self.is_idle() {
            return Err("selected IMAGE bounds require one fresh idle resource ledger".into());
        }
        let bytes = Self::counter_backing_bytes();
        if bytes as u64 > bounds.heap_arena_bytes {
            return Err("IMAGE cannot fund its original memory counter".into());
        }
        self.image_memory = Some(std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(
            bytes,
        )));
        self.image_bounds = Some(bounds.clone());
        Ok(())
    }

    /// A different offer/provider set requires another checked IMAGE/Boot.
    /// Reference profiles retain their existing explicit attachment lifecycle.
    pub(crate) fn require_reference_reconfiguration(&self) -> Result<(), String> {
        if self.image_bounds.is_some() {
            return Err(
                "selected IMAGE reconfiguration requires fresh checked construction".into(),
            );
        }
        Ok(())
    }
    pub(crate) fn replacement_for(
        &self,
        advertisement: &HostAdvertisement,
    ) -> Result<Self, String> {
        self.require_reference_reconfiguration()?;
        Self::new(advertisement)
    }

    /// Check the complete proposed workload before constructing its kernel or
    /// staging resource counters. These scalar checks are necessary, not a
    /// complete managed-memory receipt. In particular, slots are never bytes.
    pub(crate) fn preflight_image_shape<'a>(
        &self,
        fragments: impl IntoIterator<Item = &'a PlanFragment>,
    ) -> Result<(), String> {
        self.require_available()?;
        let Some(bounds) = &self.image_bounds else {
            return Ok(());
        };
        let mut shape = Shape::default();
        for fragment in fragments {
            if (
                &fragment.host_id,
                &fragment.boot_id,
                fragment.offer_generation,
            ) != (&self.identity.0, &self.identity.1, self.identity.2)
            {
                return Err("selected IMAGE workset targets stale Host/Boot/offer identity".into());
            }
            shape.include(fragment)?;
        }
        shape.check(bounds)?;
        Ok(())
    }

    pub(crate) fn preflight_remote_sign_retention(&self, required: u16) -> Result<(), String> {
        if self
            .image_bounds
            .as_ref()
            .is_some_and(|bounds| u32::from(required) > bounds.evidence_items)
        {
            return Err("remote Sign reservation exceeds selected IMAGE evidence capacity".into());
        }
        Ok(())
    }

    pub(crate) fn preflight_image_workset<'a>(
        &self,
        fragments: impl IntoIterator<Item = &'a PlanFragment>,
    ) -> Result<(), String> {
        self.preflight_image_shape(fragments)?;
        if self.image_bounds.is_none() {
            return Ok(());
        }
        // Ordinary installed Backs do not yet provide complete owned backing
        // receipts. Region receipts cannot be borrowed for a cooperative Body
        // kernel. Boot/current offers remain independent of Play admission.
        Err("selected IMAGE workset lacks complete ordinary managed-memory accounting; no Play admitted".into())
    }
}

#[cfg(test)]
#[path = "image_bounds/tests.rs"]
mod tests;
