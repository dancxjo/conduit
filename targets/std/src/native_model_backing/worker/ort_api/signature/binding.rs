//! Resolve one verified port against the specialization selected for this Run.
//! All ports in a specialization share the same symbol assignments.
use super::super::storage;
use super::{check, Axis, NativeBackingRefusal as R};
use ort_sys::{ONNXTensorElementDataType as Element, OrtApi, OrtMemoryInfo, OrtValue};
use std::{
    ffi::{c_void, CStr},
    ptr,
};

pub(in super::super) struct Binding<'a> {
    pub(in super::super) symbols: &'a [(&'a CStr, i64)],
}

impl Binding<'_> {
    fn resolve(
        &self,
        kind: Element,
        axes: &[Axis],
        bytes: usize,
        dimensions: &mut [i64],
    ) -> Result<(), R> {
        if self.resolve_bytes(kind, axes, dimensions)? != bytes {
            return Err(R::BackingPreparation);
        }
        Ok(())
    }

    // A byte budget never supplies a missing symbol assignment.
    pub(in super::super) fn resolve_bytes(
        &self,
        kind: Element,
        axes: &[Axis],
        dimensions: &mut [i64],
    ) -> Result<usize, R> {
        let mut size: usize = match kind {
            Element::ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64 => 8,
            Element::ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT => 4,
            _ => return Err(R::UnsupportedProfile),
        };
        if axes.len() > conduit_data::MAXIMUM_TENSOR_RANK || dimensions.len() != axes.len() {
            return Err(R::UnsupportedProfile);
        }
        for (dst, axis) in dimensions.iter_mut().zip(axes) {
            *dst = match *axis {
                Axis::Fixed(n) => n,
                Axis::Named(name) => {
                    let mut matches = self.symbols.iter().filter(|(k, _)| *k == name);
                    let n = matches.next().ok_or(R::UnsupportedProfile)?.1;
                    if matches.next().is_some() {
                        return Err(R::UnsupportedProfile);
                    }
                    n
                }
            };
            if *dst <= 0 {
                return Err(R::UnsupportedProfile);
            }
            size = size
                .checked_mul(usize::try_from(*dst).map_err(|_| R::Capacity)?)
                .ok_or(R::Capacity)?;
        }
        if size > isize::MAX as usize {
            return Err(R::Capacity);
        }
        Ok(size)
    }

    // SAFETY: the caller retains a live API and memory descriptor, a verified
    // port index, and exclusive aligned storage for bytes through value release.
    pub(in super::super) unsafe fn create(
        &self,
        api: &OrtApi,
        memory: *const OrtMemoryInfo,
        port: (Element, &'static [Axis]),
        region: *mut c_void,
        bytes: usize,
    ) -> Result<*mut OrtValue, R> {
        let (kind, axes) = port;
        let mut dimensions = [0; conduit_data::MAXIMUM_TENSOR_RANK];
        let shape = dimensions
            .get_mut(..axes.len())
            .ok_or(R::UnsupportedProfile)?;
        self.resolve(kind, axes, bytes, shape)?;
        let mut value = ptr::null_mut();
        unsafe {
            check(
                api,
                (api.CreateTensorWithDataAsOrtValue)(
                    memory,
                    region,
                    bytes,
                    shape.as_ptr(),
                    shape.len(),
                    kind,
                    &mut value,
                ),
            )?;
            if let Err(error) = storage::verify(api, value, region, bytes, kind, shape) {
                if !value.is_null() {
                    (api.ReleaseValue)(value);
                }
                return Err(error);
            }
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn result_bytes_respect_rank_repeated_symbols_and_addressable_storage() {
        let binding = Binding {
            symbols: &[(c"width", 3)],
        };
        let width = Axis::Named(c"width");
        let float = Element::ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT;
        let mut dimensions = [0; 2];
        assert_eq!(
            binding.resolve_bytes(float, &[width, width], &mut dimensions),
            Ok(36)
        );
        assert_eq!(dimensions, [3, 3]);
        const OVER: usize = conduit_data::MAXIMUM_TENSOR_RANK + 1;
        assert_eq!(
            binding.resolve_bytes(float, &[Axis::Fixed(1); OVER], &mut [0; OVER]),
            Err(R::UnsupportedProfile)
        );
        let too_many = Axis::Fixed((isize::MAX / 4 + 1) as i64);
        assert_eq!(
            binding.resolve_bytes(float, &[too_many], &mut [0]),
            Err(R::Capacity)
        );
    }

    #[test]
    fn independent_ports_share_only_their_named_extents() {
        let binding = Binding {
            symbols: &[(c"batch", 2), (c"time", 3)],
        };
        let batch = Axis::Named(c"batch");
        let time = Axis::Named(c"time");
        let int = Element::ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64;
        let mut dims = [0; 2];
        binding.resolve(int, &[batch, time], 48, &mut dims).unwrap();
        assert_eq!(dims, [2, 3]);
        binding.resolve(int, &[batch], 16, &mut dims[..1]).unwrap();
        assert_eq!(dims[0], 2);
        assert_eq!(
            binding.resolve(int, &[batch], 24, &mut dims[..1]),
            Err(R::BackingPreparation)
        );
        assert_eq!(
            binding.resolve(int, &[Axis::Fixed(i64::MAX), time], 8, &mut dims),
            Err(R::Capacity)
        );
        for symbols in [
            &[][..],
            &[(c"batch", 0)],
            &[(c"batch", -1)],
            &[(c"batch", 2), (c"batch", 3)],
        ] {
            assert_eq!(
                Binding { symbols }.resolve(int, &[batch], 16, &mut dims[..1]),
                Err(R::UnsupportedProfile)
            );
        }
    }
}
