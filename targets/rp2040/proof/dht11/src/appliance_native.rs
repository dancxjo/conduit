//! Actual Pico attachment identity; possession remains independently issued.
use conduit_core as c;
use conduit_pulse_capture::installation::PulseNativeIdentity;
pub(super) fn identity(boot: &str) -> PulseNativeIdentity {
    PulseNativeIdentity {
        host_id: "fixture/environment".into(),
        boot_id: boot.into(),
        base_id: "fixture/pulse-base".into(),
        provider_instance_id: "fixture/pulse-provider".into(),
        provider_generation: 1,
        resource_pool_id: "fixture/pulse-resource".into(),
        resource_generation_id: c::ResourceGenerationId("fixture/attachment/1".into()),
        envelope_id: "fixture/pulse-envelope".into(),
        artifact_id: "fixture/pulse-artifact".into(),
        implementation_id: "fixture/pulse-read@1".into(),
        base_implementation_id: "fixture/pulse-base@1".into(),
    }
}
