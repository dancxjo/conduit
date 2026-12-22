//! Disposable installed proof. Keep graph-specific data out of the Back.
//! The process ceiling limits preparation. Seccomp denies address-space
//! growth during the repeated runs. Neither substitutes for a Plan grant.
use super::super::super::{open_cpu_session, storage};
use super::*;
use crate::native_model_backing::{protocol, NativeBackingGrant};
#[path = "admission_test.rs"]
mod admission_test;
#[path = "checkpoint_ledger_test.rs"]
mod ledger_test;
#[path = "named_request_test.rs"]
mod named_request;
#[path = "projection_test.rs"]
mod projection_test;
use crate::native_model_backing::worker::linux;
use std::os::fd::{AsFd, OwnedFd};
use NativeBackingRefusal::InvalidOutput;
#[path = "result_custody_test.rs"]
mod result_custody_test;

const LIMIT: usize = 661_500;
// Synthetic padded IDs from the pinned configuration, no captured audio.
const SHORT: &[i64] = &[1, 0, 20, 0, 59, 0, 24, 0, 120, 0, 27, 0, 100, 0, 10, 0, 2];
const LONG: &[i64] = &[
    1, 0, 20, 0, 59, 0, 24, 0, 120, 0, 27, 0, 100, 0, 3, 0, 35, 0, 120, 0, 62, 0, 88, 0, 24, 0, 17,
    0, 10, 0, 2,
];

fn extent(
    kind: ONNXTensorElementDataType,
    axes: &[i64],
    capacity: usize,
) -> Result<usize, NativeBackingRefusal> {
    let [1, 1, 1, n] = axes else {
        return Err(InvalidOutput);
    };
    let n = usize::try_from(*n).map_err(|_| InvalidOutput)?;
    if kind != ELEMENT || n == 0 || n > capacity {
        return Err(InvalidOutput);
    }
    Ok(n)
}

#[test]
fn reject_incorrect_result_geometry_before_accessing_samples() {
    for axes in [
        &[1, 1, 1, -1][..],
        &[1, 1, 1, 0],
        &[1, 1, 1, 9],
        &[1, 1, 8, 1],
        &[1, 1, 8],
    ] {
        assert_eq!(extent(ELEMENT, axes, 8), Err(InvalidOutput));
    }
    assert_eq!(extent(ELEMENT, &[1, 1, 1, 8], 8), Ok(8));
}

// SAFETY: caller owns a synchronous CPU Run result through this copy.
unsafe fn copy_result(
    api: &OrtApi,
    value: *mut OrtValue,
    dst: &mut [f32],
) -> Result<usize, NativeBackingRefusal> {
    if value.is_null() {
        return Err(InvalidOutput);
    }
    let mut bytes = 0;
    let mut data = ptr::null_mut();
    unsafe {
        let n = storage::with_shape(api, value, |kind, axes| extent(kind, axes, dst.len()))?;
        storage::require_cpu(api, value)?;
        check(api, (api.GetTensorSizeInBytes)(value, &mut bytes))?;
        if n.checked_mul(4) != Some(bytes) {
            return Err(InvalidOutput);
        }
        check(api, (api.GetTensorMutableData)(value, &mut data))?;
        let data = data.cast::<f32>();
        if data.is_null() || !data.is_aligned() {
            return Err(InvalidOutput);
        }
        let values = std::slice::from_raw_parts(data, n);
        if !values.iter().all(|v| v.is_finite()) {
            return Err(InvalidOutput);
        }
        dst[..n].copy_from_slice(values);
        Ok(n)
    }
}

// SAFETY: the caller retains the session and memory descriptor through Run.
// No input pointers escape, and only initialized samples leave this scope.
unsafe fn run(
    api: &OrtApi,
    session: *mut OrtSession,
    memory: *const OrtMemoryInfo,
    input: &mut ledger_test::Inputs,
    dst: &mut [f32],
) -> usize {
    let ledger_test::Inputs {
        tokens,
        length: lengths,
        scales,
    } = input;

    let mut inputs = [ptr::null_mut(); 3];
    let int = ONNXTensorElementDataType::ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64;
    let shape = [1, lengths[0]];
    let parts = [
        (
            tokens.as_mut_ptr().cast(),
            lengths[0] as usize * 8,
            int,
            &shape[..],
        ),
        (lengths.as_mut_ptr().cast(), 8, int, &[1][..]),
        (scales.as_mut_ptr().cast(), 12, ELEMENT, &[3][..]),
    ];
    let mut output = ptr::null_mut();
    unsafe {
        for (slot, (data, bytes, kind, dims)) in inputs.iter_mut().zip(parts) {
            check(
                api,
                (api.CreateTensorWithDataAsOrtValue)(
                    memory,
                    data,
                    bytes,
                    dims.as_ptr(),
                    dims.len(),
                    kind,
                    slot,
                ),
            )
            .unwrap();
            storage::verify(api, *slot, data, bytes, kind, dims).unwrap();
        }
        let names = [
            c"input".as_ptr(),
            c"input_lengths".as_ptr(),
            c"scales".as_ptr(),
        ];
        let values = inputs.map(|v| v.cast_const());
        check(
            api,
            (api.Run)(
                session,
                ptr::null(),
                names.as_ptr(),
                values.as_ptr(),
                3,
                [c"output".as_ptr()].as_ptr(),
                1,
                &mut output,
            ),
        )
        .unwrap();
        let result = copy_result(api, output, dst);
        for value in inputs.into_iter().chain([output]) {
            if !value.is_null() {
                (api.ReleaseValue)(value)
            }
        }
        result.unwrap()
    }
}

extern "C" fn child() {
    // SAFETY: limits and allocator settings apply only to the disposable child.
    unsafe {
        for (resource, cap) in [(libc::RLIMIT_CORE, 0), (libc::RLIMIT_AS, 768 * 1024 * 1024)] {
            assert_eq!(
                libc::setrlimit(
                    resource,
                    &libc::rlimit {
                        rlim_cur: cap,
                        rlim_max: cap
                    }
                ),
                0
            );
        }
        libc::mallopt(libc::M_ARENA_MAX, 1);
        libc::mallopt(libc::M_MMAP_MAX, 0);
        libc::mallopt(libc::M_TRIM_THRESHOLD, -1);
    }
    // The parent supplies a private full-duplex test socket as stdin.
    // File uses read/write, both already in the worker syscall set.
    let mut pipe = std::fs::File::from(std::io::stdin().as_fd().try_clone_to_owned().unwrap());
    let bootstrap: protocol::Bootstrap = protocol::receive(&mut pipe).unwrap();
    let profile = bootstrap.profile;
    profile.validate().unwrap();
    bootstrap.grant.validate().unwrap();
    assert_eq!(profile.maximum_calls, 6);
    assert_eq!(bootstrap.graph_sha256, GRAPH);
    let graph = protocol::read_exact_graph(&mut pipe, SIZE, GRAPH).unwrap();
    let (input, dst, io) = ledger_test::map();
    // SAFETY: this process owns all native handles until immediate exit.
    unsafe {
        let (api, session) = open_cpu_session(&profile, &graph).unwrap();
        verify_ports(api, session, Checkpoint::Exact).unwrap();
        let mut memory = ptr::null_mut();
        check(
            api,
            (api.CreateCpuMemoryInfo)(
                OrtAllocatorType::OrtArenaAllocator,
                OrtMemType::OrtMemTypeDefault,
                &mut memory,
            ),
        )
        .unwrap();
        let reader = named_request::Reader::prepare();
        let mut request = named_request::frame();
        for ids in [SHORT, LONG] {
            named_request::encode(&mut request, 1, ids);
            reader.bind(&request, 1, input).unwrap();
            run(api, session, memory, input, dst);
        }
        let mut reserve = vec![0u8; 32 * 1024 * 1024];
        for page in reserve.chunks_mut(4096) {
            ptr::write_volatile(page.as_mut_ptr(), 1);
        }
        drop(reserve);
        ledger_test::freeze(&mut pipe, bootstrap.grant, io);
        let mut sizes = [0usize; 4];
        for (sequence, slot) in sizes.iter_mut().enumerate() {
            pipe.read_exact(&mut request).unwrap();
            reader.bind(&request, sequence as u32 + 1, input).unwrap();
            dst.fill(f32::NAN);
            *slot = run(api, session, memory, input, dst);
            if !dst[..*slot].iter().any(|x| x.abs() > 0.0001)
                || !dst[*slot..].iter().all(|x| x.is_nan())
            {
                libc::_exit(43);
            }
            // SAFETY: only initialized, checked F32 elements are borrowed.
            // This worker profile is little-endian Linux x86-64.
            let bytes = std::slice::from_raw_parts(dst.as_ptr().cast::<u8>(), *slot * 4);
            crate::native_model_backing::protocol::reply::send(
                &mut pipe,
                sequence as u32 + 1,
                bytes,
                true,
            )
            .unwrap();
            let mut ack = [0];
            pipe.read_exact(&mut ack).unwrap();
            if ack != *b"C" {
                libc::_exit(45);
            }
        }
        if sizes.iter().all(|n| *n == sizes[0]) {
            libc::_exit(44);
        }
        eprintln!("checked sample counts {sizes:?}");
        libc::_exit(42)
    }
}

#[test]
#[ignore = "requires installed Ryan graph and CPU runtime in a disposable Linux process"]
fn installed_variable_results_under_worker_freeze() {
    exercise(false)
}

#[test]
#[ignore = "requires explicit projection-only Tongues fixture, pinned config, graph and runtime"]
fn installed_tongues_commit_to_frozen_waveforms() {
    exercise(true)
}

fn exercise(project: bool) {
    const CHILD: &str = "CONDUIT_TEST_BOUNDED_CPU_CHILD";
    if std::env::var_os(CHILD).is_some() {
        use crate::native_model_backing::worker::{enter_stack, guarded_stack};
        let stack = guarded_stack().unwrap();
        // SAFETY: this child exclusively owns the mapping and calls _exit.
        unsafe { enter_stack(stack, child) }.unwrap();
        unreachable!()
    }
    let (profile, graph) = checkpoint(6);
    let admitted = admission_test::admit(graph, &profile);
    let bootstrap = protocol::Bootstrap {
        reply_format: protocol::ReplyFormat::BoundedV1,
        profile,
        grant: NativeBackingGrant {
            maximum_private_bytes: 256 * 1024 * 1024,
            maximum_fixed_mapping_bytes: 512 * 1024 * 1024,
        },
        graph_sha256: admitted.metadata().sha256,
    };
    let (mut parent, peer) = std::os::unix::net::UnixStream::pair().unwrap();
    let timeout = Some(std::time::Duration::from_secs(30));
    parent.set_read_timeout(timeout).unwrap();
    parent.set_write_timeout(timeout).unwrap();
    peer.set_read_timeout(timeout).unwrap();
    let mut process = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            std::thread::current().name().unwrap(),
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        // The test harness creates a thread before child() can call mallopt.
        // Apply the worker settings before glibc creates a secondary arena.
        .env("MALLOC_ARENA_MAX", "1")
        .env("MALLOC_MMAP_MAX_", "0")
        .env("MALLOC_TRIM_THRESHOLD_", "-1")
        .env_remove("CONDUIT_TEST_RYAN_GRAPH")
        .env(CHILD, "1")
        .stdin(OwnedFd::from(peer))
        .spawn()
        .unwrap();
    protocol::send_bootstrap(&mut parent, &bootstrap, admitted.resource().bytes()).unwrap();
    let verify_mappings = ledger_test::verify(&mut parent, process.id(), bootstrap.grant);
    result_custody_test::receive(
        parent,
        admitted.resource().signature(),
        verify_mappings,
        project,
    );
    let status = process.wait().unwrap();
    assert_eq!(status.code(), Some(42), "{status}");
}
