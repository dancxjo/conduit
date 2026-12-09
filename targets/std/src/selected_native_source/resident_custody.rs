//! Scoped resident Source custody while the Host drives other assignments.
use super::InitializedNativeSource;
use crate::StdHost;

struct ResidentSourceCustody<'a> {
    host: &'a mut StdHost,
    sources: [Option<InitializedNativeSource>; 2],
}

impl StdHost {
    /// Keep the original providers and backing outside the Host borrow for the
    /// duration of resident preparation and execution. Reservations stay in
    /// the Host ledger. Retire the kernel before returning and leave the
    /// provider slots unchanged during the callback.
    #[allow(dead_code)]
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
        };
        let [ambient, compiler] = &mut custody.sources;
        run(custody.host, [ambient.as_mut(), compiler.as_mut()])
    }
}

impl Drop for ResidentSourceCustody<'_> {
    fn drop(&mut self) {
        assert!(
            self.host.native_source.is_none() && self.host.native_source_compiler.is_none(),
            "resident Source slots changed while original custody was retained"
        );
        self.host.native_source = self.sources[0].take();
        self.host.native_source_compiler = self.sources[1].take();
    }
}
