//! Validate the exact Face and initialize local state before admitting reader rows.
use super::*;

impl NativeFaceScene {
    pub(super) fn empty_reader(
        face: Face,
        width: u16,
        height: u16,
        interaction_admitted: bool,
    ) -> Result<Self, FaceSceneError> {
        let face = checked_face::SceneFace::validate(face)?;
        if width < 320 || height < 240 || width > 16_384 || height > 16_384 {
            return Err(FaceSceneError::InvalidExtent);
        }
        let screen = LayoutRect {
            x: 0,
            y: 0,
            width,
            height,
        };
        Ok(Self {
            quantity_series: Vec::new(),
            picture_frame: None,
            primary: Vec::new(),
            details: Vec::new(),
            graph_reading: graph_reading::GraphReading::prepare(&face)?,
            face,
            screen,
            text_scale_percent: 100,
            header_top: layout::HEADER,
            focus_marker_width: 2,
            look_corners: None,
            typography: Typography::EDITORIAL,
            page: 0,
            focus: None,
            showing_details: false,
            showing_diagram: false,
            input: input::InputState::default(),
            reading_motion: reading_presentation::ReadingMotion::default(),
            interaction_admitted,
            local_input_available: true,
            touch_shelf_enabled: false,
            local_creche_preferences: false,
            local_notice: None,
        })
    }
}
