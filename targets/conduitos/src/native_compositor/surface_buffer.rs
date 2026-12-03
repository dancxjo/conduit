use alloc::{vec, vec::Vec};

use crate::display::{DisplayError, DisplayFormat, PixelTarget, RetainedPixelTarget};

use super::{MAX_COMPOSITOR_PIXELS, MAX_COMPOSITOR_SURFACES, NativeCompositorError};
use conduit_face::LayoutRect;

pub(super) fn surface_pixels(bounds: LayoutRect) -> Result<usize, NativeCompositorError> {
    if bounds.width == 0 || bounds.height == 0 {
        return Err(NativeCompositorError::InvalidBounds);
    }
    usize::from(bounds.width)
        .checked_mul(usize::from(bounds.height))
        .ok_or(NativeCompositorError::InvalidBounds)
}

pub(super) struct SurfaceBuffer {
    format: DisplayFormat,
    pub(super) pixels: Vec<u32>,
}

pub(super) struct SurfaceBufferPool {
    allocated_pixels: usize,
    available: Vec<SurfaceBuffer>,
}

impl SurfaceBufferPool {
    pub(super) fn new() -> Self {
        Self {
            allocated_pixels: 0,
            available: Vec::with_capacity(MAX_COMPOSITOR_SURFACES),
        }
    }

    pub(super) fn metadata_backing_bytes(&self) -> usize {
        self.available.capacity() * core::mem::size_of::<SurfaceBuffer>()
    }

    pub(super) const fn allocated_pixels(&self) -> usize {
        self.allocated_pixels
    }

    pub(super) fn take(
        &mut self,
        bounds: LayoutRect,
    ) -> Result<SurfaceBuffer, NativeCompositorError> {
        if let Some(index) = self
            .available
            .iter()
            .position(|buffer| buffer.matches(bounds.width, bounds.height))
        {
            return Ok(self.available.swap_remove(index));
        }
        let pixels = surface_pixels(bounds)?;
        if let Some(mut buffer) = self.available.pop() {
            let previous = buffer.pixels.len();
            let allocated_pixels = self
                .allocated_pixels
                .checked_sub(previous)
                .and_then(|value| value.checked_add(pixels))
                .ok_or(NativeCompositorError::SurfaceCapacityExceeded)?;
            if allocated_pixels > MAX_COMPOSITOR_PIXELS {
                self.available.push(buffer);
                return Err(NativeCompositorError::SurfaceCapacityExceeded);
            }
            buffer.reconfigure(bounds.width, bounds.height)?;
            self.allocated_pixels = allocated_pixels;
            return Ok(buffer);
        }
        let allocated_pixels = self
            .allocated_pixels
            .checked_add(pixels)
            .ok_or(NativeCompositorError::SurfaceCapacityExceeded)?;
        if allocated_pixels > MAX_COMPOSITOR_PIXELS {
            return Err(NativeCompositorError::SurfaceCapacityExceeded);
        }
        let buffer = SurfaceBuffer::new(bounds.width, bounds.height)?;
        self.allocated_pixels = allocated_pixels;
        Ok(buffer)
    }

    pub(super) fn retain(&mut self, buffer: SurfaceBuffer) {
        if self.available.len() < MAX_COMPOSITOR_SURFACES {
            self.available.push(buffer);
        } else {
            self.allocated_pixels = self.allocated_pixels.saturating_sub(buffer.pixels.len());
        }
    }
}

impl SurfaceBuffer {
    pub(super) fn new(width: u16, height: u16) -> Result<Self, NativeCompositorError> {
        let len = usize::from(width)
            .checked_mul(usize::from(height))
            .ok_or(NativeCompositorError::InvalidBounds)?;
        let format = DisplayFormat {
            width: u32::from(width),
            height: u32::from(height),
            pitch: u32::from(width)
                .checked_mul(4)
                .ok_or(NativeCompositorError::InvalidBounds)?,
            bits_per_pixel: 32,
            red_shift: 16,
            green_shift: 8,
            blue_shift: 0,
        }
        .validate()?;
        Ok(Self {
            format,
            pixels: vec![0; len],
        })
    }

    fn reconfigure(&mut self, width: u16, height: u16) -> Result<(), NativeCompositorError> {
        let replacement = Self::new(width, height)?;
        *self = replacement;
        Ok(())
    }

    pub(super) fn clear(&mut self) {
        self.pixels.fill(0);
    }

    pub(super) fn matches(&self, width: u16, height: u16) -> bool {
        self.format.width == u32::from(width) && self.format.height == u32::from(height)
    }
}

impl PixelTarget for SurfaceBuffer {
    fn format(&self) -> DisplayFormat {
        self.format
    }

    fn write_span(&mut self, x: u32, y: u32, pixels: &[u32]) -> Result<(), DisplayError> {
        // Empty spans retain the PixelTarget contract even at unused coordinates.
        if pixels.is_empty() {
            return Ok(());
        }
        let count = u32::try_from(pixels.len()).map_err(|_| DisplayError::InvalidExtent)?;
        if y >= self.format.height
            || x.checked_add(count)
                .is_none_or(|end| end > self.format.width)
        {
            return Err(DisplayError::InvalidExtent);
        }
        let start = usize::try_from(u64::from(y) * u64::from(self.format.width) + u64::from(x))
            .map_err(|_| DisplayError::InvalidExtent)?;
        let end = start
            .checked_add(pixels.len())
            .ok_or(DisplayError::InvalidExtent)?;
        self.pixels
            .get_mut(start..end)
            .ok_or(DisplayError::BufferTooSmall)?
            .copy_from_slice(pixels);
        Ok(())
    }

    fn write_pixel(&mut self, x: u32, y: u32, pixel: u32) -> Result<(), DisplayError> {
        if x >= self.format.width || y >= self.format.height {
            return Err(DisplayError::InvalidExtent);
        }
        let index = usize::try_from(
            u64::from(y)
                .checked_mul(u64::from(self.format.width))
                .and_then(|row| row.checked_add(u64::from(x)))
                .ok_or(DisplayError::InvalidExtent)?,
        )
        .map_err(|_| DisplayError::InvalidExtent)?;
        *self
            .pixels
            .get_mut(index)
            .ok_or(DisplayError::BufferTooSmall)? = pixel;
        Ok(())
    }
}

impl RetainedPixelTarget for SurfaceBuffer {
    fn read_pixel(&self, x: u32, y: u32) -> Result<u32, DisplayError> {
        if x >= self.format.width || y >= self.format.height {
            return Err(DisplayError::InvalidExtent);
        }
        let index = usize::try_from(u64::from(y) * u64::from(self.format.width) + u64::from(x))
            .map_err(|_| DisplayError::InvalidExtent)?;
        self.pixels
            .get(index)
            .copied()
            .ok_or(DisplayError::BufferTooSmall)
    }
}

#[cfg(test)]
mod retained_tests {
    use super::*;

    #[test]
    fn reads_exact_stored_color_and_refuses_row_aliasing() {
        let mut surface = SurfaceBuffer::new(3, 2).unwrap();
        surface.write_pixel(0, 1, 0x123456).unwrap();
        assert_eq!(surface.read_pixel(0, 1), Ok(0x123456));
        assert_eq!(surface.read_pixel(3, 0), Err(DisplayError::InvalidExtent));
        assert_eq!(
            surface.write_pixel(3, 0, 0),
            Err(DisplayError::InvalidExtent)
        );
        assert_eq!(surface.read_pixel(0, 1), Ok(0x123456));
    }

    #[test]
    fn spans_match_scalar_pixels_at_full_rows_and_the_final_pixel() {
        let mut actual = SurfaceBuffer::new(5, 3).unwrap();
        let mut expected = SurfaceBuffer::new(5, 3).unwrap();
        for (x, y, pixels) in [
            (0, 0, &[1, 2, 3, 4, 5][..]),
            (1, 1, &[0x123456, 0xff00aa, 0x00aabb][..]),
            (4, 2, &[0xabcdef][..]),
        ] {
            actual.write_span(x, y, pixels).unwrap();
            for (offset, &pixel) in pixels.iter().enumerate() {
                expected.write_pixel(x + offset as u32, y, pixel).unwrap();
            }
        }
        assert_eq!(actual.pixels, expected.pixels);
    }

    #[test]
    fn invalid_spans_cannot_cross_rows_or_partially_mutate_the_surface() {
        let mut surface = SurfaceBuffer::new(3, 2).unwrap();
        surface.write_span(0, 1, &[7, 8, 9]).unwrap();
        let before = surface.pixels.clone();
        for (x, y, pixels) in [
            (2, 0, &[1, 2][..]),
            (3, 0, &[1][..]),
            (0, 2, &[1][..]),
            (u32::MAX, 0, &[1][..]),
        ] {
            assert_eq!(
                surface.write_span(x, y, pixels),
                Err(DisplayError::InvalidExtent)
            );
            assert_eq!(surface.pixels, before);
        }
        surface.write_span(u32::MAX, u32::MAX, &[]).unwrap();
        assert_eq!(surface.pixels, before);
        surface.pixels.truncate(4);
        assert_eq!(
            surface.write_span(1, 1, &[1]),
            Err(DisplayError::BufferTooSmall)
        );
    }
}
