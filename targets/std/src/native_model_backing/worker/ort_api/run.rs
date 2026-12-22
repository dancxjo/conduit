//! Synchronous dispatch uses the exact port order verified at preparation.
//! Storage capacity belongs to each caller, independently of the graph arity.
use super::{check, NativeBackingRefusal as R, OrtApi, OrtSession, OrtValue, Signature};
use std::{
    ffi::{c_char, CStr},
    ptr,
};

fn names<const N: usize>(ports: &[&CStr]) -> Result<[*const c_char; N], R> {
    if ports.is_empty() || ports.len() > N {
        return Err(R::UnsupportedProfile);
    }
    let mut names = [ptr::null(); N];
    for (slot, name) in names.iter_mut().zip(ports) {
        *slot = name.as_ptr();
    }
    Ok(names)
}

// SAFETY: the verified session, API, and every active input and prebound
// output remain live through Run. A null active output requests ORT-owned
// storage. Its caller must release any returned value even on failure.
pub(super) unsafe fn bound<const I: usize, const O: usize>(
    api: &OrtApi,
    session: *mut OrtSession,
    signature: impl Signature,
    inputs: &[*mut OrtValue; I],
    outputs: &mut [*mut OrtValue; O],
) -> Result<(), R> {
    let input = signature.inputs();
    let output = signature.outputs();
    let input_names = names::<I>(input)?;
    let output_names = names::<O>(output)?;
    if inputs[..input.len()].iter().any(|p| p.is_null())
        || inputs[input.len()..].iter().any(|p| !p.is_null())
        || outputs[output.len()..].iter().any(|p| !p.is_null())
    {
        return Err(R::BackingPreparation);
    }
    let values = inputs.map(|p| p.cast_const());
    unsafe {
        check(
            api,
            (api.Run)(
                session,
                ptr::null(),
                input_names.as_ptr(),
                values.as_ptr(),
                input.len(),
                output_names.as_ptr(),
                output.len(),
                outputs.as_mut_ptr(),
            ),
        )?;
    }
    if outputs[..output.len()].iter().any(|p| p.is_null()) {
        return Err(R::InvalidOutput);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_truncate_names_or_dispatch_padding() {
        let ports = [c"tokens", c"length", c"scales"];
        assert_eq!(names::<2>(&ports), Err(R::UnsupportedProfile));
        assert_eq!(names::<2>(&[]), Err(R::UnsupportedProfile));
        assert_eq!(names::<3>(&ports).unwrap(), ports.map(CStr::as_ptr));
        assert_eq!(
            names::<2>(&ports[..1]).unwrap(),
            [ports[0].as_ptr(), ptr::null()]
        );
    }
}
