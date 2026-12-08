//! Fixed graphical font resources. Lookup and coverage sampling allocate nothing.
//!
//! Roles belong to the graphical Presenter, not authored Face identity.
//! Missing front coverage uses the pinned rescue subset; unsupported scalars use
//! its explicit replacement glyph. This is scalar rendering, not general shaping.

mod coverage;
mod look_metrics;
mod selection;
pub use look_metrics::LookTypographyRefusal;
mod glyph_scale;
use glyph_scale::GlyphScale;
pub use selection::{TextStyle, Typography, selected_metrics};
mod raster;
pub use raster::{render_glyph, render_text, render_text_scaled, render_text_selected};
mod preview;
pub use preview::single_line_preview;
mod ink;
mod intrinsic;
pub use intrinsic::{
    IntrinsicTextMetrics, intrinsic_item_text_metrics, intrinsic_text_metrics,
    resolve_em_sixteenths,
};
mod layout;
pub use layout::{PositionedGlyph, TextLayout};
mod scene;
pub use scene::{
    render_scene, render_scene_configured, render_scene_scaled, render_scene_selected,
    render_scene_selected_with_images,
};

/// Text purpose selects a fixed made profile, never an ambient font.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum TextRole {
    Label,
    Body,
    Heading,
    Title,
    Code,
    Value,
}

impl From<conduit_face::GraphicsTextRole> for TextRole {
    fn from(role: conduit_face::GraphicsTextRole) -> Self {
        use conduit_face::GraphicsTextRole;
        match role {
            GraphicsTextRole::Body => Self::Body,
            GraphicsTextRole::Label => Self::Label,
            GraphicsTextRole::Heading => Self::Heading,
            GraphicsTextRole::Title => Self::Title,
            GraphicsTextRole::Code => Self::Code,
            GraphicsTextRole::Value => Self::Value,
            GraphicsTextRole::Status | GraphicsTextRole::Warning | GraphicsTextRole::Action => {
                Self::Label
            }
            GraphicsTextRole::Muted => Self::Body,
        }
    }
}

pub(super) struct Glyph {
    profile: u8,
    codepoint: u32,
    x: i16,
    y: i16,
    width: u8,
    height: u8,
    advance: u16,
    offset: usize,
}

/// Vertical metrics in physical pixels for one fixed Presenter profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileMetrics {
    /// Actual rasterization size, distinct from ascent and line spacing.
    pub em_size: u16,
    pub ascent: i16,
    pub line_height: u16,
}

include!(concat!(env!("OUT_DIR"), "/native_typography.rs"));
static COVERAGE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/native_coverage.bin"));

enum Raster {
    Smooth(&'static Glyph),
    Rescue(&'static super::font::GlyphRecord),
}

/// Borrowed glyph with explicit unsupported-scalar reporting.
pub struct GlyphRaster {
    raster: Raster,
    scale: GlyphScale,
    pub unsupported: bool,
}

/// Per-render scale admission; no ambient or mutable font configuration.
#[derive(Clone, Copy)]
pub(super) struct TextScale(u16);
impl TextScale {
    pub(super) fn new(percent: u16) -> Result<Self, crate::display::DisplayError> {
        if !(100..=200).contains(&percent) {
            return Err(crate::display::DisplayError::InvalidExtent);
        }
        Ok(Self(percent))
    }
    pub(super) fn unsigned(self, value: u32) -> u32 {
        (value * u32::from(self.0)).div_ceil(100)
    }
}
pub(super) fn scaled_glyph(
    role: impl Into<TextStyle>,
    character: char,
    scale: TextScale,
) -> GlyphRaster {
    let role = role.into();
    let mut raster = selected_glyph(role, character);
    raster.scale = GlyphScale::selected(role, scale);
    raster
}

pub const fn metrics(role: TextRole) -> &'static ProfileMetrics {
    &PROFILES[match role {
        TextRole::Value => TextRole::Body as usize,
        _ => role as usize,
    }]
}

pub fn glyph(role: TextRole, character: char) -> GlyphRaster {
    selected_glyph(role.into(), character)
}

pub fn selected_glyph(style: TextStyle, character: char) -> GlyphRaster {
    let key = (style.profile, u32::from(character));
    match GLYPHS.binary_search_by_key(&key, |glyph| (glyph.profile, glyph.codepoint)) {
        Ok(index) => GlyphRaster {
            raster: Raster::Smooth(&GLYPHS[index]),
            scale: GlyphScale::selected(style, TextScale(100)),
            unsupported: false,
        },
        Err(_) => {
            let (glyph, unsupported) = super::font::glyph(character);
            GlyphRaster {
                raster: Raster::Rescue(glyph),
                scale: GlyphScale::selected(style, TextScale(100)),
                unsupported,
            }
        }
    }
}

impl GlyphRaster {
    /// Horizontal advance in 1/64 pixel units; zero-advance marks stay zero.
    pub fn advance(&self) -> u16 {
        self.scale.unsigned(u32::from(match self.raster {
            Raster::Smooth(glyph) => glyph.advance,
            Raster::Rescue(glyph) => u16::from(glyph.width) * 64,
        })) as u16
    }

    fn base_extent(&self) -> (u8, u8) {
        match self.raster {
            Raster::Smooth(glyph) => (glyph.width, glyph.height),
            Raster::Rescue(glyph) => (glyph.width, super::font::GLYPH_HEIGHT as u8),
        }
    }

    /// Top-left offset relative to the pen at the baseline; y grows downward.
    fn base_bearing(&self) -> (i16, i16) {
        match self.raster {
            Raster::Smooth(glyph) => (glyph.x, -glyph.y - i16::from(glyph.height)),
            Raster::Rescue(_) => (0, -14),
        }
    }

    pub fn extent(&self) -> (u8, u8) {
        let (width, height) = self.base_extent();
        (
            self.scale.unsigned(u32::from(width)) as u8,
            self.scale.unsigned(u32::from(height)) as u8,
        )
    }
    pub fn bearing(&self) -> (i16, i16) {
        let (x, y) = self.base_bearing();
        (self.scale.signed(x), self.scale.signed(y))
    }
    /// Coverage outside the glyph is transparent, including at clipped edges.
    pub fn coverage(&self, x: u8, y: u8) -> u8 {
        let (width, height) = self.extent();
        if x >= width || y >= height {
            return 0;
        }
        if self.scale.is_identity() {
            return self.base_coverage(x, y);
        }
        let (width, height) = self.base_extent();
        coverage::sample_ratio(
            x,
            y,
            width,
            height,
            self.scale.numerator,
            self.scale.denominator,
            |x, y| self.base_coverage(x, y),
        )
    }

    fn base_coverage(&self, x: u8, y: u8) -> u8 {
        let (width, height) = self.base_extent();
        if x >= width || y >= height {
            return 0;
        }
        match self.raster {
            Raster::Smooth(glyph) => {
                COVERAGE[glyph.offset + usize::from(y) * usize::from(width) + usize::from(x)]
            }
            Raster::Rescue(glyph) => {
                let index = usize::from(y) * usize::from(width / 8) + usize::from(x / 8);
                if glyph.bitmap[index] & (0x80 >> (x % 8)) != 0 {
                    255
                } else {
                    0
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_coverage_keeps_metrics_and_smooths_binary_fallback() {
        for character in ['W', 'i', 'ề', '\u{10ffff}'] {
            let original = glyph(TextRole::Body, character);
            let (width, height) = original.extent();
            for percent in [100, 125, 200] {
                let scale = TextScale::new(percent).unwrap();
                let scaled = scaled_glyph(TextRole::Body, character, scale);
                let extent = scaled.extent();
                assert_eq!(
                    extent,
                    (
                        scale.unsigned(u32::from(width)) as u8,
                        scale.unsigned(u32::from(height)) as u8
                    )
                );
                assert_eq!(
                    scaled.advance(),
                    scale.unsigned(u32::from(original.advance())) as u16
                );
                assert_eq!(scaled.unsupported, original.unsupported);
                assert_eq!(scaled.coverage(extent.0, 0), 0);
                assert_eq!(scaled.coverage(0, extent.1), 0);
                let mut gray = false;
                for y in 0..extent.1 {
                    for x in 0..extent.0 {
                        let coverage = scaled.coverage(x, y);
                        if percent == 100 {
                            assert_eq!(coverage, original.coverage(x, y));
                        }
                        gray |= coverage > 0 && coverage < 255;
                    }
                }
                if percent > 100 {
                    assert!(gray);
                }
            }
        }
    }

    #[test]
    fn fixed_tables_are_ordered_bounded_and_have_smooth_coverage() {
        assert!(COVERAGE.len() <= 4 * 1_048_576);
        assert!(GLYPHS.len() <= 6 * 1_024);
        assert!(GLYPHS.windows(2).all(
            |pair| (pair[0].profile, pair[0].codepoint) < (pair[1].profile, pair[1].codepoint)
        ));
        for glyph in GLYPHS {
            assert!(glyph.width <= 64 && glyph.height <= 64);
            assert!(
                glyph.offset + usize::from(glyph.width) * usize::from(glyph.height)
                    <= COVERAGE.len()
            );
        }
        assert!(COVERAGE.iter().any(|&value| value > 0 && value < 255));
    }

    #[test]
    fn prose_is_proportional_and_code_is_monospace() {
        assert_ne!(
            glyph(TextRole::Body, 'i').advance(),
            glyph(TextRole::Body, 'W').advance()
        );
        assert_eq!(
            glyph(TextRole::Code, 'i').advance(),
            glyph(TextRole::Code, 'W').advance()
        );
    }

    #[test]
    fn naming_catalog_and_uppercase_have_admitted_coverage() {
        let names = include_str!("../../../../plots/birth/names/catalog.mjs");
        for role in [
            TextRole::Label,
            TextRole::Body,
            TextRole::Heading,
            TextRole::Title,
            TextRole::Code,
        ] {
            for character in names
                .chars()
                .chain(names.chars().flat_map(char::to_uppercase))
                .filter(|character| !character.is_control())
            {
                let raster = glyph(role, character);
                assert!(!raster.unsupported, "{role:?} missing {character:?}");
                let (width, height) = raster.extent();
                for y in 0..height {
                    for x in 0..width {
                        let _ = raster.coverage(x, y);
                    }
                }
            }
        }
    }

    #[test]
    fn unknown_scalar_has_explicit_deterministic_replacement() {
        let unknown = glyph(TextRole::Body, '\u{10ffff}');
        let (_, expected_unknown) = super::super::font::glyph('\u{10ffff}');
        assert!(unknown.unsupported && expected_unknown);
        assert_eq!(unknown.coverage(255, 255), 0);
        let again = glyph(TextRole::Body, '\u{10ffff}');
        for y in 0..16 {
            for x in 0..16 {
                assert_eq!(unknown.coverage(x, y), again.coverage(x, y));
            }
        }
    }
}

#[cfg(test)]
#[path = "typography/ensemble_tests.rs"]
mod ensemble_tests;

#[cfg(test)]
#[test]
fn civil_offset_minus_has_native_glyph_coverage() {
    let minus = glyph(TextRole::Body, '−');
    assert!(!minus.unsupported);
    assert!(minus.extent().0 > 0);
}
