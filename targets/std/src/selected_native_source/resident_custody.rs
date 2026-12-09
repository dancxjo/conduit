//! Scoped resident Source custody while the Host drives other assignments.
use super::{return_slot::NativeSourceReturnSlot, InitializedNativeSource};
use crate::kernel_preparation::ImageMemoryLease;
use crate::StdHost;

struct ResidentSourceCustody<'a> {
    host: &'a mut StdHost,
    sources: [Option<InitializedNativeSource>; 2],
    retained: Option<([NativeSourceReturnSlot; 2], ImageMemoryLease)>,
}

impl StdHost {
    /// Keep the original providers and backing outside the Host borrow for the
    /// duration of resident preparation and execution. Reservations stay in
    /// the Host ledger. Retire the kernel before returning and leave the
    /// provider slots unchanged during the callback.
    pub(crate) fn with_resident_source_custody<R>(
        &mut self,
        run: impl FnOnce(&mut StdHost, [Option<&mut InitializedNativeSource>; 2]) -> R,
    ) -> R {
        let sources = [
            self.native_source.take(),
            self.native_source_compiler.take(),
        ];
        let mut custody = ResidentSourceCustody {
            host: self,
            sources,
            retained: None,
        };
        let [ambient, compiler] = &mut custody.sources;
        run(custody.host, [ambient.as_mut(), compiler.as_mut()])
    }

    pub(crate) fn with_retained_resident_source_custody<R>(
        &mut self,
        run: impl FnOnce(
            &mut StdHost,
            &mut [Option<InitializedNativeSource>; 2],
            &[NativeSourceReturnSlot; 2],
        ) -> Result<R, String>,
    ) -> Result<R, String> {
        let lease = self.kernel_resources.fund_tick_preparation(
            2 * NativeSourceReturnSlot::BACKING_BYTES + ImageMemoryLease::owned_backing_bytes(),
        )?;
        let retained = std::array::from_fn(|_| NativeSourceReturnSlot::new());
        let mut custody = ResidentSourceCustody {
            sources: [
                self.native_source.take(),
                self.native_source_compiler.take(),
            ],
            host: self,
            retained: Some((retained, lease)),
        };
        let (slots, _) = custody.retained.as_ref().expect("resident Source custody");
        run(custody.host, &mut custody.sources, slots)
    }
}

impl Drop for ResidentSourceCustody<'_> {
    fn drop(&mut self) {
        assert!(
            self.host.native_source.is_none() && self.host.native_source_compiler.is_none(),
            "resident Source slots changed while original custody was retained"
        );
        if let Some((slots, _)) = self.retained.as_mut() {
            for (source, slot) in self.sources.iter_mut().zip(slots) {
                if let Some(provider) = slot.take_returned() {
                    assert!(
                        source.is_none(),
                        "resident Source custody changed before return"
                    );
                    *source = Some(provider);
                }
                assert!(
                    slot.require_available().is_ok(),
                    "resident Source escaped its scope"
                );
            }
        }
        self.host.native_source = self.sources[0].take();
        self.host.native_source_compiler = self.sources[1].take();
    }
}
