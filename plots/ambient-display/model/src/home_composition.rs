//! Finite canonical composition shared by Hosts that offer Ambient Home.
use alloc::{format, string::String};
use conduit_plot::{
    rust_binding::semantic_core::{
        PreparedStructuredComposer, StructuredInfoRefusal, StructuredInfoTypeShape,
        ValidatedCanonicalStructuredValue,
    },
    CheckedSyntaxDocument,
};

pub struct PreparedAmbientHomeComposition(PreparedStructuredComposer);

impl PreparedAmbientHomeComposition {
    pub fn prepare(types: &CheckedSyntaxDocument) -> Result<Self, String> {
        let ty = &types
            .native_types
            .iter()
            .find(|candidate| candidate.name == "AmbientHomeObservation")
            .ok_or("missing AmbientHomeObservation")?
            .value_type;
        let StructuredInfoTypeShape::Record {
            fields: [clock, wallpaper],
            ..
        } = ty.shape()
        else {
            return Err("unexpected Home observation fields".into());
        };
        if clock.name() != "clock_weather" || wallpaper.name() != "wallpaper" {
            return Err("unexpected Home observation field order".into());
        }
        PreparedStructuredComposer::new(ty, crate::AMBIENT_HOME_MAXIMUM_BYTES as usize)
            .map(Self)
            .map_err(|error| format!("prepare Home observation: {error:?}"))
    }

    pub fn compose(
        &mut self,
        clock: ValidatedCanonicalStructuredValue<'_>,
        wallpaper: ValidatedCanonicalStructuredValue<'_>,
    ) -> Result<&[u8], StructuredInfoRefusal> {
        self.0.record(&[clock, wallpaper])
    }

    pub fn encoded(&self) -> &[u8] {
        self.0.encoded()
    }

    pub fn prepared_heap_bytes(&self) -> usize {
        self.0.prepared_heap_bytes()
    }
}
