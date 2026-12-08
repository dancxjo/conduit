//! A borrowed image view requires both the local cache and the running Mask's
//! validated surface operation. The Face supplies an image key, never a grant.
use super::*;
use conduit_face::{Face, GraphicsImageKey, MaskShow};
use conduitos::{
    display::{DisplayError, ImageResolver, OpaqueRgbaImage},
    native_compositor::NativeCompositorError,
    native_face_scene::FaceFrame,
    product_bases::{ActiveNativeSurfacePossession, PreparedNativeMaskImages},
};

pub(in crate::selected_native_mask) struct NativeMaskImageRead {
    possession: ActiveNativeSurfacePossession,
}

impl NativeMaskImageRead {
    pub(in crate::selected_native_mask) fn admit(
        provider: &NativeSurfaceProvider,
        show: &MaskShow,
    ) -> Result<Self, DisplayError> {
        let mut possession = ActiveNativeSurfacePossession::begin(
            provider,
            &show.planned_mask.plan,
            show.show.active_play_id.clone(),
            &show.show.placement_id,
        )
        .map_err(|_| DisplayError::ImageAccessDenied)?;
        possession
            .authorize()
            .map_err(|_| DisplayError::ImageAccessDenied)?;
        Ok(Self { possession })
    }

    pub(in crate::selected_native_mask) fn retire(self) -> Result<(), DisplayError> {
        self.possession
            .complete_and_retire()
            .map_err(|_| DisplayError::ImageAccessDenied)?;
        Ok(())
    }
}

impl NativeMaskImages {
    pub(in crate::selected_native_mask) fn views<'a>(
        &'a self,
        face: &Face,
        show: &MaskShow,
        read: &'a NativeMaskImageRead,
    ) -> Result<NativeMaskImageViews<'a>, DisplayError> {
        let claim = read
            .possession
            .authorized_claim()
            .ok_or(DisplayError::ImageAccessDenied)?;
        if face.basis.body_id.as_ref() != Some(&self.body)
            || face.identity != show.face_id
            || face.revision != show.face_revision
            || show.show.active_play_id != claim.active_play_id
            || show.planned_mask.plan.plan_id != claim.plan_id
            || show.show.host_id != claim.host_id
            || show.show.boot_id != claim.boot_id
            || !self.reservation.matches_operation_provider(claim)
        {
            return Err(DisplayError::ImageAccessDenied);
        }
        Ok(NativeMaskImageViews {
            data: &self.data,
            _read: read,
        })
    }
}

pub(in crate::selected_native_mask) struct NativeMaskImageViews<'a> {
    data: &'a NativeMaskImageData,
    _read: &'a NativeMaskImageRead,
}
impl ImageResolver for NativeMaskImageViews<'_> {
    fn resolve(&self, key: GraphicsImageKey) -> Result<OpaqueRgbaImage<'_>, DisplayError> {
        let plane = self
            .data
            .planes
            .iter()
            .find(|plane| plane.original_sha256 == key.identity())
            .ok_or(DisplayError::ImageUnavailable)?;
        if plane.version_sha256 != key.version() {
            return Err(DisplayError::ImageStale);
        }
        OpaqueRgbaImage::prepare(plane.width, plane.height, &plane.rgba)
    }
}

pub(in crate::selected_native_mask) struct NativeMaskFrameImages<'a> {
    pub(in crate::selected_native_mask) data: Option<&'a NativeMaskImages>,
    pub(in crate::selected_native_mask) read: &'a mut Option<NativeMaskImageRead>,
    pub(in crate::selected_native_mask) prepare: Option<&'a NativeSurfaceProvider>,
}
impl PreparedNativeMaskImages for NativeMaskFrameImages<'_> {
    fn with_frame<R>(
        &mut self,
        face: &Face,
        show: &MaskShow,
        frame: &FaceFrame<'_>,
        render: impl FnOnce(Option<&dyn ImageResolver>) -> Result<R, NativeCompositorError>,
    ) -> Result<R, NativeCompositorError> {
        if let Some(provider) = self.prepare.take() {
            *self.read = Some(
                NativeMaskImageRead::admit(provider, show)
                    .map_err(NativeCompositorError::Display)?,
            );
        }
        if !frame
            .scene
            .commands()
            .iter()
            .any(|command| command.image_key().is_some())
        {
            return render(None);
        }
        let data = self.data.ok_or(NativeCompositorError::Display(
            DisplayError::ImageUnavailable,
        ))?;
        let read = self.read.as_ref().ok_or(NativeCompositorError::Display(
            DisplayError::ImageAccessDenied,
        ))?;
        let views = data
            .views(face, show, read)
            .map_err(NativeCompositorError::Display)?;
        render(Some(&views))
    }
}
