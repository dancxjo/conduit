//! Reconcile each created tensor with its exact admitted slice before warmup.
use super::{check, NativeBackingRefusal, OrtApi, OrtValue};
use std::{ffi::c_void, ptr};

fn check_region(
    expected: *mut c_void,
    bytes: usize,
    actual: *mut c_void,
    reported: usize,
) -> Result<(), NativeBackingRefusal> {
    if expected.is_null() || actual != expected || bytes == 0 || reported != bytes {
        return Err(NativeBackingRefusal::BackingPreparation);
    }
    Ok(())
}

/// The value must be a live numeric tensor created by this API. Its backing
/// page remains owned by the worker. Neither query transfers ownership.
pub(super) unsafe fn verify(
    api: &OrtApi,
    value: *mut OrtValue,
    expected: *mut c_void,
    bytes: usize,
) -> Result<(), NativeBackingRefusal> {
    if value.is_null() {
        return Err(NativeBackingRefusal::BackingPreparation);
    }
    let mut actual = ptr::null_mut();
    let mut reported = 0;
    unsafe {
        check(api, (api.GetTensorMutableData)(value, &mut actual))?;
        check(api, (api.GetTensorSizeInBytes)(value, &mut reported))?;
    }
    check_region(expected, bytes, actual, reported)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_shape_must_use_its_exact_region_without_padding_or_relocation() {
        let mut page = [0_u64; 4];
        let input = page.as_mut_ptr().cast();
        let output = page.as_mut_ptr().wrapping_add(2).cast();
        assert_eq!(check_region(output, 8, output, 8), Ok(()));
        assert_eq!(check_region(output, 16, output, 16), Ok(()));
        for (actual, bytes) in [(input, 8), (ptr::null_mut(), 8), (output, 16), (output, 4)] {
            assert_eq!(
                check_region(output, 8, actual, bytes),
                Err(NativeBackingRefusal::BackingPreparation)
            );
        }
    }
}
