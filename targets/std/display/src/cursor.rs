//! Exclusive KMSDRM uses the compositor's pointer, not a second SDL cursor.
//! Keep SDL alive and restore the previous visibility before video teardown,
//! including callback errors and Rust unwinding.
pub(super) struct HiddenCursor {
    mouse: sdl2::mouse::MouseUtil,
    was_visible: bool,
}
impl HiddenCursor {
    pub(super) fn prepare(sdl: &sdl2::Sdl) -> Result<Self, String> {
        let mouse = sdl.mouse();
        let guard = Self {
            was_visible: mouse.is_cursor_showing(),
            mouse,
        };
        guard.mouse.show_cursor(false);
        if guard.mouse.is_cursor_showing() {
            return Err("kmsdrm-sdl-cursor-hide-refused".into());
        }
        Ok(guard)
    }
}
impl Drop for HiddenCursor {
    fn drop(&mut self) {
        self.mouse.show_cursor(self.was_visible);
    }
}

#[cfg(test)]
#[test]
fn restores_prior_visibility() {
    let _sdl_test = crate::SDL_TEST_LOCK.lock().unwrap();
    assert!(sdl2::hint::set("SDL_VIDEODRIVER", "dummy"));
    let sdl = sdl2::init().unwrap();
    let _video = sdl.video().unwrap();
    let mouse = sdl.mouse();
    for visible in [true, false] {
        mouse.show_cursor(visible);
        let guard = HiddenCursor::prepare(&sdl).unwrap();
        assert!(!mouse.is_cursor_showing());
        drop(guard);
        assert_eq!(mouse.is_cursor_showing(), visible);
    }
}
