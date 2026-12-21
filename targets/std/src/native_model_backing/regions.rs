//! Native tensor storage is independent of the request and reply envelopes.
//! Only a digest-selected layout supplies extents in production.
use super::{BackingRole, BackingSpan, Layout, NativeBackingRefusal as R};

const PAGE: usize = 4096;
const ALIGN: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TensorRegions {
    input_bytes: usize,
    output_start: usize,
    output_bytes: usize,
    mapping_bytes: usize,
}

impl Layout {
    pub(super) fn tensor_regions(self) -> Result<TensorRegions, R> {
        // The currently admitted identity and swap graphs have matching
        // packed extents. Use maximum shapes across all warm bindings.
        TensorRegions::new(self.bytes(), self.bytes())
    }
}

impl TensorRegions {
    fn new(input_bytes: usize, output_bytes: usize) -> Result<Self, R> {
        if input_bytes == 0 || output_bytes == 0 {
            return Err(R::UnsupportedProfile);
        }
        let output_start = input_bytes
            .checked_next_multiple_of(ALIGN)
            .ok_or(R::UnsupportedProfile)?;
        let mapping_bytes = output_start
            .checked_add(output_bytes)
            .and_then(|n| n.checked_next_multiple_of(PAGE))
            .filter(|&n| n <= isize::MAX as usize)
            .ok_or(R::UnsupportedProfile)?;
        Ok(Self {
            input_bytes,
            output_start,
            output_bytes,
            mapping_bytes,
        })
    }

    pub(super) fn mapping_bytes(self) -> usize {
        self.mapping_bytes
    }

    pub(super) fn output_start(self) -> usize {
        self.output_start
    }

    /// The dedicated worker retains this mapping through process exit,
    /// including after it seals the native execution boundary.
    pub(super) fn map_for_worker(self) -> Result<(*mut u8, BackingSpan), R> {
        // SAFETY: anonymous memory, no fixed address and a checked, nonzero length.
        let io = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                self.mapping_bytes,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        if io == libc::MAP_FAILED {
            return Err(R::BackingPreparation);
        }
        let span = self.span(io.addr()).inspect_err(|_| {
            // SAFETY: no bindings have been created for this mapping.
            unsafe {
                libc::munmap(io, self.mapping_bytes);
            }
        })?;
        Ok((io.cast(), span))
    }

    pub(super) fn span(self, base: usize) -> Result<BackingSpan, R> {
        if base == 0 || !base.is_multiple_of(PAGE) {
            return Err(R::BackingPreparation);
        }
        Ok(BackingSpan {
            start: base as u64,
            end: base
                .checked_add(self.mapping_bytes)
                .ok_or(R::BackingPreparation)? as u64,
            role: BackingRole::FixedIo,
        })
    }

    /// Padding is charged to the mapping, never to a tensor binding.
    pub(super) fn offset(
        self,
        output: bool,
        range: std::ops::Range<usize>,
        element_bytes: usize,
    ) -> Result<usize, R> {
        let (start, capacity) = if output {
            (self.output_start, self.output_bytes)
        } else {
            (0, self.input_bytes)
        };
        if range.is_empty()
            || range.end > capacity
            || !element_bytes.is_power_of_two()
            || element_bytes > ALIGN
            || !range.start.is_multiple_of(element_bytes)
            || !range.end.is_multiple_of(element_bytes)
        {
            return Err(R::BackingPreparation);
        }
        Ok(start + range.start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asymmetric_regions_charge_pages_but_exclude_padding_from_bindings() {
        let bytes = 29_696 * 4;
        let regions = TensorRegions::new(12, bytes).unwrap();
        assert_eq!(regions.mapping_bytes(), 30 * PAGE);
        assert_eq!(regions.offset(false, 8..12, 4), Ok(8));
        assert_eq!(regions.offset(true, 0..bytes, 4), Ok(64));
        assert_eq!(
            regions.offset(true, bytes - 4..bytes, 4),
            Ok(64 + bytes - 4)
        );
        for (output, range) in [
            (false, 8..16),
            (true, 0..bytes + 4),
            (true, 1..5),
            (true, 0..3),
            (true, 4..4),
        ] {
            assert_eq!(regions.offset(output, range, 4), Err(R::BackingPreparation));
        }
        let span = regions.span(0x1000).unwrap();
        assert_eq!(
            super::super::ledger::charge_private_spans(&[span]),
            Ok((0, (30 * PAGE) as u64, 0))
        );
        assert_eq!(regions.span(1), Err(R::BackingPreparation));
        assert_eq!(
            regions.span(usize::MAX - PAGE + 1),
            Err(R::BackingPreparation)
        );
    }

    #[test]
    fn mapped_output_can_fill_multiple_pages_without_touching_input_or_padding() {
        let bytes = 29_696 * 4;
        let regions = TensorRegions::new(12, bytes).unwrap();
        let (base, span) = regions.map_for_worker().unwrap();
        let offset = regions.offset(true, 0..bytes, 4).unwrap();
        let length = regions.mapping_bytes();
        assert_eq!(span.end - span.start, length as u64);
        // SAFETY: the test exclusively owns the entire anonymous mapping.
        let mapped = unsafe { std::slice::from_raw_parts_mut(base, length) };
        mapped[..12].fill(0x5a);
        mapped[offset..offset + bytes].fill(0xa5);
        assert_eq!(&mapped[..12], &[0x5a; 12]);
        assert!(mapped[12..offset].iter().all(|&b| b == 0));
        assert!(mapped[offset..offset + bytes].iter().all(|&b| b == 0xa5));
        assert!(mapped[offset + bytes..].iter().all(|&b| b == 0));
        // SAFETY: the mapping has no remaining users.
        assert_eq!(unsafe { libc::munmap(base.cast(), length) }, 0);
    }

    #[test]
    fn reject_empty_overflow_and_out_of_address_space_extents() {
        for (input, output) in [
            (0, 1),
            (1, 0),
            (usize::MAX, 1),
            (64, usize::MAX),
            (64, usize::MAX - 64),
            (1, isize::MAX as usize),
        ] {
            assert_eq!(
                TensorRegions::new(input, output),
                Err(R::UnsupportedProfile)
            );
        }
        assert_eq!(
            TensorRegions::new(64, PAGE - 64).unwrap().mapping_bytes(),
            PAGE
        );
        assert_eq!(
            TensorRegions::new(65, PAGE - 64).unwrap().mapping_bytes(),
            2 * PAGE
        );
    }
}
