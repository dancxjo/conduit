unsafe extern "C" {
    fn measure_stack() -> i32;
}

fn main() {
    assert_eq!(std::env::consts::ARCH, "aarch64");
    for requested in [2 * 1024 * 1024, 16 * 1024 * 1024] {
        println!("requested_stack={requested}");
        let result = std::thread::Builder::new()
            .stack_size(requested)
            .spawn(|| unsafe { measure_stack() })
            .expect("start diagnostic worker")
            .join()
            .expect("join diagnostic worker");
        assert_eq!(result, 0, "worker mapping did not match the observed stack");
    }
}
