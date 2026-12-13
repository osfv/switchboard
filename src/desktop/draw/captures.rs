//! Render the same client-area paint list into a private, in-memory bitmap.
//! No application window or desktop surface is captured. Empty single-line
//! fields normally paint their cues as child controls, so use the same cue()
//! routine here. Refuse captures with user text or masked credentials.

use super::*;
use crate::desktop::{controls::Controls, window::repaint::TestParent};
use std::io::Write;
use std::path::Path;

pub(crate) struct Surface {
    // Drop the controls before their parent, fonts and tooltip buffers.
    controls: Controls,
    parent: TestParent,
    canvas: Canvas,
}

impl Surface {
    pub fn new() -> Self {
        let parent = TestParent::new();
        let controls = Controls::new(parent.0);
        Self {
            parent,
            controls,
            canvas: Canvas::new().unwrap(),
        }
    }

    pub fn render(&mut self, frame: Frame, dpi: i32) {
        let scale = Scale(dpi);
        let size = (scale.px(frame.w), scale.px(frame.h));
        self.canvas
            .render(self.parent.0, &frame, size, scale)
            .unwrap();
        let font = self.canvas.font(scale, Font::Text);
        self.controls.sync(frame.controls, font, scale).unwrap();
    }

    pub fn save(&mut self, frame: Frame, dpi: i32, path: &Path) {
        self.render(frame, dpi);
        let scale = Scale(dpi);
        let dc = self.canvas.dc;
        for child in &self.controls.items {
            let widget = &child.spec;
            let Some(edit) = &widget.edit else { continue };
            assert!(edit.text.is_empty(), "Only capture blank edit controls");
            if edit.secret || edit.multiline || edit.hint.is_empty() {
                continue;
            }
            let hint: Vec<_> = edit.hint.encode_utf16().collect();
            // SAFETY: this test owns the memory DC and cached font.
            unsafe {
                SelectObject(dc, self.canvas.font(scale, Font::Text));
            }
            cue(dc, &mut scale.area(widget.rect), &hint);
        }

        let (w, h) = self.canvas.size;
        let mut pixels = vec![0_u8; w as usize * h as usize * 4];
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        // SAFETY: GetDIBits requires a deselected bitmap. Each scan line has
        // width * 4 bytes, DWORD aligned, matching the initialized buffer.
        let lines = unsafe {
            SelectObject(dc, self.canvas.original);
            let count = GetDIBits(
                dc,
                self.canvas.bitmap,
                0,
                h as u32,
                pixels.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            );
            SelectObject(dc, self.canvas.bitmap);
            count
        };
        assert_eq!(lines, h);
        let mut image = std::fs::File::create(path).unwrap();
        image.write_all(b"BM").unwrap();
        for word in [
            pixels.len() as u32 + 54,
            0,
            54,
            40,
            w as u32,
            h as u32,
            (32 << 16) | 1,
            BI_RGB,
            pixels.len() as u32,
            0,
            0,
            0,
            0,
        ] {
            image.write_all(&word.to_le_bytes()).unwrap();
        }
        image.write_all(&pixels).unwrap();
    }
}
