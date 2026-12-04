//! Fixed-size reading placement and explicitly pumped finite settling.
use super::*;
use sha2::{Digest, Sha256};

const SETTLE_STEPS: u8 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadingPage {
    pub page: usize,
    pub x: i16,
}

/// At most two existing document pages; neither descriptor carries input hits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadingPresentation {
    pub base_page: usize,
    pub base_x: i16,
    pub adjacent: Option<ReadingPage>,
}

#[derive(Default)]
pub(super) struct ReadingMotion {
    enabled: bool,
    settle: Option<Settle>,
}

struct Settle {
    base_page: usize,
    initial: i16,
    target: i16,
    step: u8,
    show: [u8; 32],
    context: (usize, bool, bool),
}

impl Settle {
    fn offset(&self) -> i16 {
        let start = i32::from(self.initial);
        (start + (i32::from(self.target) - start) * i32::from(self.step) / i32::from(SETTLE_STEPS))
            as i16
    }
}

impl NativeFaceScene {
    /// Attach only when the caller owns an acknowledged presentation pump.
    /// Existing callers retain immediate release behavior by default.
    pub fn set_reading_settle_enabled(&mut self, enabled: bool) {
        self.reading_motion.enabled = enabled && self.screen.width <= i16::MAX as u16;
        if !self.reading_motion.enabled {
            self.reading_motion.settle = None;
        }
    }

    pub fn reading_settle_pending(&self) -> bool {
        self.reading_motion.settle.is_some()
    }

    pub fn reading_presentation(&self) -> ReadingPresentation {
        let (base_page, base_x) = self.reading_motion.settle.as_ref().map_or_else(
            || (self.page, self.page_drag_offset()),
            |settle| (settle.base_page, settle.offset()),
        );
        let adjacent = if base_x < 0 && base_page + 1 < self.pages() {
            i16::try_from(i32::from(base_x) + i32::from(self.screen.width))
                .ok()
                .map(|x| ReadingPage {
                    page: base_page + 1,
                    x,
                })
        } else if base_x > 0 && base_page > 0 {
            i16::try_from(i32::from(base_x) - i32::from(self.screen.width))
                .ok()
                .map(|x| ReadingPage {
                    page: base_page - 1,
                    x,
                })
        } else {
            None
        };
        ReadingPresentation {
            base_page,
            base_x,
            adjacent,
        }
    }

    /// One phase after the preceding presentation was acknowledged. No clock,
    /// synthetic input or semantic action is created. The eighth phase returns
    /// to the canonical logical page at zero offset, with identical final pixels.
    pub fn advance_reading_settle(&mut self, show: &MaskShow) -> Result<bool, FaceSceneError> {
        if let Err(error) = self.check_show(show) {
            self.cancel_pointer_gesture();
            return Err(error);
        }
        let Some(settle) = self.reading_motion.settle.as_ref() else {
            return Ok(false);
        };
        if settle.show != <[u8; 32]>::from(Sha256::digest(show.show_id.as_str().as_bytes()))
            || settle.context != (self.page, self.showing_details, self.showing_diagram)
        {
            self.cancel_pointer_gesture();
            return Err(FaceSceneError::StaleFace);
        }
        let settle = self.reading_motion.settle.as_mut().unwrap();
        settle.step += 1;
        if settle.step == SETTLE_STEPS {
            self.reading_motion.settle = None;
        }
        Ok(true)
    }

    pub(super) fn begin_reading_settle(&mut self, base_page: usize, offset: i16, show: [u8; 32]) {
        if !self.reading_motion.enabled || offset == 0 {
            return;
        }
        let target = if self.page > base_page {
            -(self.screen.width as i16)
        } else if self.page < base_page {
            self.screen.width as i16
        } else {
            0
        };
        self.reading_motion.settle = Some(Settle {
            base_page,
            initial: offset,
            target,
            step: 0,
            show,
            context: (self.page, self.showing_details, self.showing_diagram),
        });
    }

    pub(super) fn cancel_reading_settle(&mut self) -> bool {
        self.reading_motion.settle.take().is_some()
    }
    /// Bounded Mask-local outcome text. It never changes the owner's Face.
    pub fn set_local_notice(&mut self, notice: &str) -> Result<(), FaceSceneError> {
        if notice.is_empty()
            || notice.len() > 96
            || !notice.bytes().all(|byte| (32..=126).contains(&byte))
        {
            return Err(FaceSceneError::InputBound);
        }
        chrome::Chrome::prepare_selected(self.screen, self.text_scale_percent, self.typography)?
            .admit_footer(notice, self.text_scale_percent)?;
        self.cancel_pointer_gesture();
        self.local_notice = Some(notice.into());
        Ok(())
    }

    pub fn clear_local_notice(&mut self) -> bool {
        self.local_notice.take().is_some()
    }
}

#[cfg(test)]
#[path = "reading_presentation_tests.rs"]
mod tests;
