//! Regression test for native controls flashing the system brush between
//! WM_ERASEBKGND and WM_DRAWITEM. Keep every window hidden. Draw only into
//! the test's memory DC so transient erase colors are directly observable.

use super::*;
use crate::desktop::{controls::Controls, draw::Canvas};
use crate::ui::scene::{Font, Frame};

pub(crate) struct TestParent(pub HWND);

impl TestParent {
    pub fn new() -> Self {
        static CLASS_READY: std::sync::Once = std::sync::Once::new();
        let class = w!("switchboard.PrivatePaintTest");
        // SAFETY: private class on a test thread, never shown, no input, tray,
        // instance lock or hotkey. All child messages target test-owned handles.
        unsafe {
            let module = GetModuleHandleW(null());
            CLASS_READY.call_once(|| {
                InitCommonControls();
                let registration = WNDCLASSW {
                    hInstance: module,
                    lpszClassName: class,
                    lpfnWndProc: Some(procedure),
                    ..Default::default()
                };
                assert_ne!(RegisterClassW(&registration), 0);
            });
            let parent = CreateWindowExW(
                0,
                class,
                null(),
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                1044,
                691,
                null_mut(),
                null_mut(),
                module,
                null(),
            );
            assert!(!parent.is_null());
            assert_eq!(IsWindowVisible(parent), 0);
            Self(parent)
        }
    }
}

impl Drop for TestParent {
    fn drop(&mut self) {
        // SAFETY: the owner thread is finished with this private parent and its children.
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

pub(crate) fn check_transitions(frames: Vec<(&str, Frame)>) {
    let test = TestParent::new();
    let parent = test.0;
    // SAFETY: the DIB and DC belong to this test. All child paints are
    // synchronous and finish before either object is released.
    unsafe {
        let mut canvas = Canvas::new().unwrap();
        let mut controls = Controls::new(parent);
        let scale = Scale(96);
        let dc = CreateCompatibleDC(null_mut());
        assert!(!dc.is_null());
        let mut format = BITMAPINFO::default();
        format.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        format.bmiHeader.biWidth = 1044;
        format.bmiHeader.biHeight = 691;
        format.bmiHeader.biPlanes = 1;
        format.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &format, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        assert!(!bitmap.is_null());
        let old = SelectObject(dc, bitmap);
        let mut failures = Vec::new();
        for (page, frame) in frames {
            assert!(frame.dark);
            canvas.render(parent, &frame, (1044, 691), scale).unwrap();
            controls
                .sync(frame.controls, canvas.font(scale, Font::Text), scale)
                .unwrap();
            let mut flashes = 0;
            let mut colors = std::collections::BTreeSet::new();
            assert!(!controls.items.is_empty(), "{page} has no controls to test");
            for control in &controls.items {
                let rect = control.spec.rect;
                assert_ne!(PatBlt(dc, 0, 0, rect.w, rect.h, BLACKNESS), 0);
                SendMessageW(control.hwnd, WM_ERASEBKGND, dc as usize, 0);
                let brush = GetPixel(dc, rect.w / 2, rect.h / 2);
                assert_ne!(brush, CLR_INVALID);
                // Even on machines with a dark system theme the legacy
                // COLOR_BTNFACE brush can be an almost white shade of gray.
                if (brush & 255) > 168 && ((brush >> 8) & 255) > 168 && ((brush >> 16) & 255) > 168
                {
                    flashes += 1;
                    colors.insert(format!("#{brush:06x}"));
                }
            }
            if flashes > 0 {
                failures.push(format!("{page}: {flashes} control erases in {colors:?}"));
            }
            assert_eq!(IsWindowVisible(parent), 0);
        }
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        assert!(failures.is_empty(), "{}", failures.join(", "));
    }
}
