//! One GDI back buffer for a complete client area. The native owner-drawn
//! buttons present their slices of the same image, including keyboard focus.

use crate::ui::scene::{Align, Color, Font, Frame, Paint, Rect};
use std::{cell::Cell, collections::HashMap, ptr::null_mut};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::Controls::DRAWITEMSTRUCT};
use windows_sys::core::w;

#[cfg(test)]
pub(crate) mod captures;

thread_local! {
    static IMAGE: Cell<HDC> = const { Cell::new(null_mut()) };
    static EDIT_COLORS: Cell<(u32,u32)> = const { Cell::new((0,0xffffff)) };
    static PLACEHOLDER: Cell<u32> = const { Cell::new(0) };
}

#[derive(Clone, Copy)]
pub struct Scale(pub i32);

impl Scale {
    pub fn px(self, n: i32) -> i32 {
        (n * self.0 + 48) / 96
    }
    pub fn dip(self, n: i32) -> i32 {
        (n * 96 + self.0 / 2) / self.0
    }

    pub fn area(self, r: Rect) -> RECT {
        RECT {
            left: self.px(r.x),
            top: self.px(r.y),
            right: self.px(r.right()),
            bottom: self.px(r.bottom()),
        }
    }
}

fn rgb(hex: Color) -> u32 {
    ((hex & 255) << 16) | (hex & 0xff00) | ((hex >> 16) & 255)
}

pub struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    original: HGDIOBJ,
    size: (i32, i32),
    fonts: HashMap<(i32, Font), HFONT>,
}

impl Canvas {
    pub fn new() -> Result<Self, String> {
        // SAFETY: a null reference DC creates a screen-compatible memory DC.
        let dc = unsafe { CreateCompatibleDC(null_mut()) };
        if dc.is_null() {
            return Err("Windows couldn't allocate a drawing surface.".into());
        }
        Ok(Self {
            dc,
            bitmap: null_mut(),
            original: null_mut(),
            size: (0, 0),
            fonts: HashMap::new(),
        })
    }

    pub fn font(&mut self, scale: Scale, font: Font) -> HFONT {
        *self.fonts.entry((scale.0, font)).or_insert_with(|| {
            let (face, size, weight) = match font {
                Font::Text => (w!("Segoe UI"), 14, FW_NORMAL),
                Font::Small => (w!("Segoe UI"), 13, FW_NORMAL),
                Font::Medium => (w!("Segoe UI"), 13, FW_SEMIBOLD),
                Font::Strong => (w!("Segoe UI"), 15, FW_SEMIBOLD),
                Font::Title => (w!("Segoe UI"), 21, FW_SEMIBOLD),
                Font::Mono => (w!("Consolas"), 14, FW_NORMAL),
                Font::Icon(size) => (w!("Segoe Fluent Icons"), size, FW_NORMAL),
            };
            // SAFETY: the face names are static NUL-terminated strings. Fonts live as long as all controls.
            unsafe {
                CreateFontW(
                    -scale.px(size),
                    0,
                    0,
                    0,
                    weight as i32,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET.into(),
                    0,
                    0,
                    CLEARTYPE_QUALITY.into(),
                    DEFAULT_PITCH.into(),
                    face,
                )
            }
        })
    }

    pub fn render(
        &mut self,
        hwnd: HWND,
        frame: &Frame,
        size: (i32, i32),
        scale: Scale,
    ) -> Result<(), String> {
        if self.size != size {
            // SAFETY: replace the old bitmap before deleting it. Restore the initial object on drop.
            unsafe {
                let screen = GetDC(hwnd);
                let next = CreateCompatibleBitmap(screen, size.0, size.1);
                ReleaseDC(hwnd, screen);
                if next.is_null() {
                    return Err("Windows couldn't resize the drawing surface.".into());
                }
                let old = SelectObject(self.dc, next);
                if self.bitmap.is_null() {
                    self.original = old;
                } else {
                    DeleteObject(self.bitmap);
                }
                self.bitmap = next;
            }
            self.size = size;
        }
        let dc = self.dc;
        // SAFETY: painting is synchronous on the UI thread. Only owned or stock
        // objects are selected. Each text buffer lives through its DrawText call.
        unsafe {
            SetBkMode(dc, TRANSPARENT as i32);
            SelectObject(dc, GetStockObject(DC_BRUSH));
            SetDCBrushColor(dc, rgb(frame.c.bg));
            PatBlt(dc, 0, 0, size.0, size.1, PATCOPY);
            for op in &frame.paint {
                match op {
                    Paint::Box(r, radius, bg, outline) if r.w > 0 && r.h > 0 => {
                        let a = scale.area(*r);
                        SetDCBrushColor(dc, rgb(*bg));
                        if *radius == 0 {
                            PatBlt(
                                dc,
                                a.left,
                                a.top,
                                a.right - a.left,
                                a.bottom - a.top,
                                PATCOPY,
                            );
                        } else {
                            SelectObject(dc, GetStockObject(DC_PEN));
                            SetDCPenColor(dc, rgb(outline.unwrap_or(*bg)));
                            let diameter = scale.px(radius * 2);
                            RoundRect(dc, a.left, a.top, a.right, a.bottom, diameter, diameter);
                        }
                    }
                    Paint::Text(r, text, font, color, align)
                        if r.w > 0 && r.h > 0 && !text.is_empty() =>
                    {
                        let f = self.font(scale, *font);
                        SelectObject(dc, f);
                        SetTextColor(dc, rgb(*color));
                        let mut area = scale.area(*r);
                        let flags = match align {
                            Align::Wrap => DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS,
                            _ => {
                                DT_SINGLELINE
                                    | DT_VCENTER
                                    | match align {
                                        Align::Center => DT_CENTER | DT_END_ELLIPSIS,
                                        Align::Right => DT_RIGHT | DT_END_ELLIPSIS,
                                        Align::Path => DT_PATH_ELLIPSIS,
                                        _ => DT_LEFT | DT_END_ELLIPSIS,
                                    }
                            }
                        };
                        let wide: Vec<_> = text.encode_utf16().collect();
                        DrawTextW(
                            dc,
                            wide.as_ptr(),
                            wide.len() as i32,
                            &mut area,
                            flags | DT_NOPREFIX,
                        );
                    }
                    _ => (),
                }
            }
        }
        IMAGE.set(self.dc);
        EDIT_COLORS.set((rgb(frame.c.text), rgb(frame.c.input)));
        PLACEHOLDER.set(rgb(frame.c.soft));
        Ok(())
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        IMAGE.set(null_mut());
        // SAFETY: deleting the DC deselects any cached fonts before they are freed.
        unsafe {
            if !self.bitmap.is_null() {
                SelectObject(self.dc, self.original);
                DeleteObject(self.bitmap);
            }
            DeleteDC(self.dc);
            for &font in self.fonts.values() {
                DeleteObject(font);
            }
        }
    }
}

pub fn paint(hwnd: HWND) {
    // SAFETY: called from WM_PAINT for this live window. BeginPaint and EndPaint are paired.
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        if !IMAGE.get().is_null() {
            let r = ps.rcPaint;
            BitBlt(
                dc,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                IMAGE.get(),
                r.left,
                r.top,
                SRCCOPY,
            );
        }
        EndPaint(hwnd, &ps);
    }
}

pub fn button(hwnd: HWND, item: &DRAWITEMSTRUCT) {
    if IMAGE.get().is_null() {
        return;
    }
    // SAFETY: Windows supplies a valid child DC in WM_DRAWITEM. Map the
    // button's origin into the client coordinates of the shared buffer.
    unsafe {
        let mut point = POINT::default();
        MapWindowPoints(item.hwndItem, hwnd, &mut point, 1);
        BitBlt(
            item.hDC,
            0,
            0,
            item.rcItem.right,
            item.rcItem.bottom,
            IMAGE.get(),
            point.x,
            point.y,
            SRCCOPY,
        );
    }
}

pub fn edit_brush(dc: HDC) -> LRESULT {
    let (fg, bg) = EDIT_COLORS.get();
    // SAFETY: the edit control owns this DC and the brush is a stock DC brush.
    unsafe {
        SetTextColor(dc, fg);
        SetBkColor(dc, bg);
        SetDCBrushColor(dc, bg);
        GetStockObject(DC_BRUSH) as LRESULT
    }
}

pub fn cue(dc: HDC, r: &mut RECT, text: &[u16]) {
    let len = text.iter().position(|&v| v == 0).unwrap_or(text.len());
    // SAFETY: called with the edit's DC, client area, and a bounded cue string.
    unsafe {
        let brush = edit_brush(dc) as HBRUSH;
        FillRect(dc, r, brush);
        SetTextColor(dc, PLACEHOLDER.get());
        DrawTextW(
            dc,
            text.as_ptr(),
            len as i32,
            r,
            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
    }
}
