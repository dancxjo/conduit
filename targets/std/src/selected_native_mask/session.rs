//! Borrow only a current selected owner; no preparation or scheduler escape.
use super::*;
use conduit_face::{FaceInteraction, MaskInteractionCorrelation, MaskShow};
use conduit_human::KeyEvent;
use conduitos::{
    native_compositor::CompositionReceipt,
    native_face_mask::NativeFaceMaskError as Error,
    native_face_scene::{FaceSceneError, FaceSceneInput, NativeFaceScene},
};
pub struct SelectedNativeMaskSession<'a, 's> {
    owner: &'a mut PreparedNativeMask,
    output: &'a mut conduit_linux_display::Scanout<'s>,
    input: Option<&'a conduit_linux_display::NativeInputHostClaim>,
    failed: &'a mut bool,
    images: Option<&'a images::NativeMaskImages>,
    image_read: &'a mut Option<images::NativeMaskImageRead>,
}
impl SelectedNativeMaskSession<'_, '_> {
    fn input_ready(&self) -> Result<(), Error> {
        if *self.failed || !self.input.is_some_and(|input| input.is_live()) {
            Err(Error::InputUnavailable)
        } else {
            Ok(())
        }
    }
    pub fn show(&self) -> Option<&MaskShow> {
        if *self.failed {
            None
        } else {
            self.owner.show()
        }
    }
    pub fn scene(&self) -> Option<&NativeFaceScene> {
        self.owner.scene()
    }
    pub fn pointer_sample(
        &mut self,
        x: u32,
        y: u32,
        pressed: bool,
        press_edge: bool,
        sequence: u64,
    ) -> Result<FaceSceneInput, Error> {
        self.input_ready()?;
        self.owner
            .pointer_sample(x, y, pressed, press_edge, sequence)
    }
    pub fn hide_pointer(&mut self) -> Result<(), Error> {
        self.input_ready()?;
        self.owner.hide_pointer()
    }
    pub fn key(&mut self, event: KeyEvent, sequence: u64) -> Result<FaceSceneInput, Error> {
        self.input_ready()?;
        self.owner.key(event, sequence)
    }
    pub fn submit(
        &mut self,
        interaction: FaceInteraction,
    ) -> Result<MaskInteractionCorrelation, Error> {
        self.input_ready()?;
        self.owner.submit(interaction)
    }
    pub fn present_local_refusal(&mut self, reason: FaceSceneError) -> Result<bool, Error> {
        self.input_ready()?;
        self.owner.present_local_refusal(reason)
    }
    pub fn cancel_pointer_gesture(&mut self) -> Result<bool, Error> {
        self.owner.cancel_pointer_gesture()
    }
    pub fn repaint_pending(&self) -> bool {
        !*self.failed && self.owner.repaint_pending()
    }
    pub fn reading_settle_pending(&self) -> bool {
        !*self.failed && self.owner.reading_settle_pending()
    }
    pub fn advance_reading_settle(&mut self) -> Result<bool, Error> {
        if *self.failed {
            return Err(Error::InputUnavailable);
        }
        self.owner.advance_reading_settle()
    }
    pub fn flush(&mut self) -> Result<Option<CompositionReceipt>, Error> {
        if *self.failed {
            return Err(Error::InputUnavailable);
        }
        let mut images = images::NativeMaskFrameImages {
            data: self.images,
            read: self.image_read,
            prepare: None,
        };
        let result = self.owner.flush(&mut images, self.output);
        if result.is_err() {
            *self.failed = true;
            if let Some(read) = self.image_read.take() {
                let _ = read.retire();
            }
        }
        result
    }
}
impl StdHost {
    /// Current selected initialized display and original input claim are checked
    /// by Host. Product must check its live owner encounter before borrowing;
    /// this closure cannot create a Plan, Show, read lease or preparation budget.
    pub fn with_selected_native_mask<R>(
        &mut self,
        output: &mut conduit_linux_display::Scanout<'_>,
        action: impl FnOnce(&mut SelectedNativeMaskSession<'_, '_>) -> Result<R, String>,
    ) -> Result<R, String> {
        self.ready_selected_native_mask()
            .ok_or("selected native Mask unavailable")?;
        let initialized = output.initialized_display()?;
        if !self
            .ready_selected_scanout()
            .is_some_and(|s| s.initialized().same_instance(&initialized))
        {
            return Err("native Mask output is not the selected initialized display".into());
        }
        let scanout = self
            .selected_scanout
            .as_mut()
            .ok_or("selected scanout absent")?;
        let mask = scanout
            .native_mask
            .as_mut()
            .ok_or("selected native Mask absent")?;
        self.kernel_resources
            .require_input_memory_owner(&mask._heap)?;
        self.kernel_resources.require_input_memory_owner(
            mask.preparation_heap
                .as_ref()
                .ok_or("native Mask has no funded preparation")?,
        )?;
        self.kernel_resources.require_input_memory_owner(
            mask.admission_heap
                .as_ref()
                .ok_or("native Mask has no funded final-ledger reservation")?,
        )?;
        if mask
            .input
            .as_ref()
            .is_some_and(|claim| !claim.prepared().matches_display(&initialized))
        {
            return Err("native Mask input claim differs from initialized display".into());
        }
        let mut session = SelectedNativeMaskSession {
            owner: mask.owner.as_mut().ok_or("native Mask not yet presented")?,
            output,
            input: mask.input.as_ref(),
            failed: &mut mask.failed,
            images: mask.images.as_ref(),
            image_read: &mut mask.image_read,
        };
        action(&mut session)
    }
}
