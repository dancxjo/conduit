//! Synthetic cooperative framebuffer. No physical display is opened.
use conduit_body::{Body, BodyConversationContext, BodyConversationContextBasis};
use conduit_core::{CheckedPlotId, OfferGeneration, SignId, SourceDocumentId};
use conduit_face::Face;
use conduitos::{
    display::{DisplayError, DisplayFormat, PixelTarget},
    native_face_mask::NativeFaceMask,
    product_bases::{InitializedNativeOutput, NativeSurfaceProvider},
};
pub(super) fn context() -> BodyConversationContext {
    let body = Body::born(
        SourceDocumentId::from("source/window-scanout"),
        CheckedPlotId::from("checked/window-scanout"),
        1,
        SignId::from("sign/window-scanout/born"),
    )
    .unwrap();
    let (_, wake) = body
        .wake(2, SignId::from("sign/window-scanout/wake"))
        .unwrap();
    BodyConversationContext {
        schema: "conduit.body/conversation-context-value@2".into(),
        display_name: "Deterministic Body".into(),
        body_id: wake.body_id.clone(),
        wake_id: wake.wake_id.clone(),
        wake_sequence: 2,
        basis: BodyConversationContextBasis {
            body_id: wake.body_id,
            wake_id: wake.wake_id,
            wake_sequence: 2,
            revision: 3,
        },
        hosts: vec![],
        active_plots: vec!["plot/live-conversation".into()],
        current_plan_id: None,
        active_play_id: None,
        lines: vec![],
        recent_sign_ids: vec![],
    }
}
fn show_entry() -> conduit_core::BaseProviderEntry {
    use conduit_core::{BaseEnforcementClass, BaseLifecycle, BaseProviderEntry, ResourceOffer};
    BaseProviderEntry {
        base_id: "fixture/chat/display".into(),
        provider_instance_id: "fixture/chat/display/1".into(),
        provider_generation: 1,
        implementation_id: "fixture/chat/memory@1".into(),
        mechanism_family: "fixture/chat/display@1".into(),
        enforcement_class: BaseEnforcementClass::Cooperative,
        lifecycle: BaseLifecycle::Ready,
        capabilities: vec![],
        resources: vec![ResourceOffer {
            pool_id: "fixture/chat/display/surface".into(),
            class_id: conduit_face::SHOW_RESOURCE_CLASS.into(),
            capacity_units: 1,
            compute: None,
            content: None,
        }],
    }
}
struct Display(Vec<u32>, u64);
impl PixelTarget for Display {
    fn format(&self) -> DisplayFormat {
        DisplayFormat {
            width: 1280,
            height: 800,
            pitch: 5120,
            bits_per_pixel: 32,
            red_shift: 16,
            green_shift: 8,
            blue_shift: 0,
        }
    }
    fn write_pixel(&mut self, x: u32, y: u32, value: u32) -> Result<(), DisplayError> {
        assert!(x < 1280 && y < 800);
        self.0[(1280 * y + x) as usize] = value;
        Ok(())
    }
    fn commit_frame(&mut self) -> Result<(), DisplayError> {
        self.1 += 1;
        Ok(())
    }
}
impl InitializedNativeOutput for Display {
    fn require_live(&self) -> Result<(), DisplayError> {
        Ok(())
    }
}
pub(super) fn replace(shared: &Face, private: &Face) {
    let mut output = Display(vec![0; 1280 * 800], 0);
    let provider =
        NativeSurfaceProvider::from_initialized_output(show_entry(), [7; 32], &mut output).unwrap();
    let mut mask = NativeFaceMask::prepare(
        "host/window".into(),
        "boot/window".into(),
        OfferGeneration(1),
        "fixture",
        provider.entry.base_id.clone(),
        "surface/window",
        &provider,
    )
    .unwrap();
    let mut present = |face: &Face, sequence, output: &mut Display| {
        let commits = output.1;
        mask.present_read_only(face.clone(), sequence, sequence, output)
            .unwrap();
        assert!(output.1 > commits);
        assert_eq!(mask.scene().unwrap().face(), face);
        mask.show().unwrap().show.manifestation_id.clone()
    };
    let first = present(shared, 1, &mut output);
    let clean = output.0.clone();
    let named = present(private, 2, &mut output);
    assert_ne!(first, named);
    assert!(clean != output.0);
    let replacement =
        conduit_chat::prepare_shared_chat_successor(shared, &shared.identity, private.revision)
            .unwrap();
    let restored = present(&replacement, 3, &mut output);
    assert_ne!(restored, named);
    assert!(clean == output.0, "withdrawal left different pixels");
}
