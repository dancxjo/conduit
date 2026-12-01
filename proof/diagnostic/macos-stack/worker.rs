unsafe extern "C" {
    fn measure_stack() -> i32;
    fn conduit_macos_stack_observation(stack: *mut usize, guard: *mut usize) -> i32;
}

fn main() {
    assert_eq!(std::env::consts::ARCH, "aarch64");
    for requested in [2 * 1024 * 1024, 16 * 1024 * 1024] {
        println!("requested_stack={requested}");
        std::thread::Builder::new()
            .stack_size(requested)
            .spawn(move || {
                // SAFETY: Both functions observe only this worker. The
                // adapter receives two distinct writable counters.
                assert_eq!(unsafe { measure_stack() }, 0);
                let mut stack = 0;
                let mut guard = 0;
                let result = unsafe { conduit_macos_stack_observation(&mut stack, &mut guard) };
                assert_eq!(result, 0);
                let total = stack.checked_add(guard).expect("observed backing overflow");
                assert!(stack >= requested && guard > 0);
                assert!(total > requested && total <= requested + 64 * 1024);
                println!("adapter_stack={stack} adapter_guard={guard} charged_mapping={total}");
            })
            .expect("start diagnostic worker")
            .join()
            .expect("join diagnostic worker");
    }
}
