//! Scoped resident Source custody while the Host drives other assignments.
use super::{InitializedNativeSource, return_slot::NativeSourceReturnSlot};
use crate::StdHost;
use crate::kernel_preparation::ImageMemoryLease;

struct ResidentSourceCustody<'a> {
    host: &'a mut StdHost,
    sources: [Option<InitializedNativeSource>; 2],
    retained: Option<ResidentSourceReturn>,
}

pub(crate) struct ResidentSourceReturn {
    slots: [NativeSourceReturnSlot; 2],
    lease: ImageMemoryLease,
}

pub(crate) fn resident_source_return_bytes() -> usize {
    2 * NativeSourceReturnSlot::BACKING_BYTES + ImageMemoryLease::owned_backing_bytes()
}

#[allow(dead_code)] // Used by the retained resident preparation lifecycle.
impl StdHost {
    pub(crate) fn stage_resident_source_custody<R>(
        &mut self,
        run: impl FnOnce(
            &mut StdHost,
            &mut [Option<InitializedNativeSource>; 2],
            &[NativeSourceReturnSlot; 2],
        ) -> Result<R, String>,
    ) -> Result<(R, ImageMemoryLease), String> {
        if self.resident_source_custody.is_some() {
            return Err("Host already retains a resident preparation".into());
        }
        let lease = self
            .kernel_resources
            .fund_tick_preparation(resident_source_return_bytes())?;
        let lease_witness = lease.clone();
        let retained = ResidentSourceReturn {
            slots: std::array::from_fn(|_| NativeSourceReturnSlot::new()),
            lease,
        };
        let result = {
            let mut custody = ResidentSourceCustody {
                sources: [
                    self.native_source.take(),
                    self.native_source_compiler.take(),
                ],
                host: self,
                retained: Some(retained),
            };
            let retained = custody.retained.as_ref().expect("resident Source custody");
            run(custody.host, &mut custody.sources, &retained.slots)
        };
        match result {
            Ok(prepared) => Ok((prepared, lease_witness)),
            Err(error) => {
                self.release_resident_source_custody(&lease_witness)?;
                Err(error)
            }
        }
    }

    pub(crate) fn release_resident_source_custody(
        &mut self,
        witness: &ImageMemoryLease,
    ) -> Result<(), String> {
        let retained = self
            .resident_source_custody
            .as_ref()
            .filter(|retained| retained.lease.same_charge(witness))
            .ok_or("resident Source return differs from the original Host custody")?;
        let occupied = [
            self.native_source.is_some(),
            self.native_source_compiler.is_some(),
        ];
        for (occupied, slot) in occupied.into_iter().zip(&retained.slots) {
            if slot.in_use() || (occupied && slot.has_returned()) {
                return Err("resident Source return has outstanding or conflicting custody".into());
            }
        }
        let mut retained = self
            .resident_source_custody
            .take()
            .expect("checked resident custody");
        for (destination, slot) in [&mut self.native_source, &mut self.native_source_compiler]
            .into_iter()
            .zip(&mut retained.slots)
        {
            if let Some(provider) = slot.take_returned() {
                *destination = Some(provider);
            }
        }
        Ok(())
    }
}

impl Drop for ResidentSourceCustody<'_> {
    fn drop(&mut self) {
        assert!(
            self.host.native_source.is_none() && self.host.native_source_compiler.is_none(),
            "resident Source slots changed while original custody was retained"
        );
        if self.retained.is_some() {
            assert!(
                self.host.resident_source_custody.is_none(),
                "resident return slots changed during staging"
            );
            self.host.resident_source_custody = self.retained.take();
        }
        self.host.native_source = self.sources[0].take();
        self.host.native_source_compiler = self.sources[1].take();
    }
}
