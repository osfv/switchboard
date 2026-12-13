use std::{
    cell::Cell,
    ptr::{null, null_mut},
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{Controls::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use windows_sys::core::w;

use super::{draw::Scale, shell::wide};
use crate::ui::{
    Focus,
    scene::{ButtonHit, Widget},
};

thread_local! {
    pub static SYNCING: Cell<bool> = const { Cell::new(false) };
}

// Standard EDIT controls choose the system gray for cue text even on a
// custom dark background. Keep the native cue for accessibility and repaint
// only its text when empty, leaving the caret, selection and IME native.
unsafe extern "system" fn edit_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _data: usize,
) -> LRESULT {
    // SAFETY: this subclass is installed only on a live EDIT on the UI thread.
    // The local UTF-16 buffer and borrowed control font outlive drawing.
    unsafe {
        if msg == WM_NCDESTROY {
            RemoveWindowSubclass(hwnd, Some(edit_proc), id);
        }
        let result = DefSubclassProc(hwnd, msg, wp, lp);
        if msg == WM_PAINT && GetWindowTextLengthW(hwnd) == 0 {
            let mut cue = [0u16; 160];
            if SendMessageW(
                hwnd,
                EM_GETCUEBANNER,
                cue.as_mut_ptr() as usize,
                cue.len() as isize,
            ) != 0
                && cue[0] != 0
            {
                let dc = GetDC(hwnd);
                if !dc.is_null() {
                    let old = SelectObject(dc, SendMessageW(hwnd, WM_GETFONT, 0, 0) as HGDIOBJ);
                    let mut area = RECT::default();
                    GetClientRect(hwnd, &mut area);
                    super::draw::cue(dc, &mut area, &cue);
                    SelectObject(dc, old);
                    ReleaseDC(hwnd, dc);
                }
            }
        }
        result
    }
}

pub struct Child {
    pub hwnd: HWND,
    pub spec: Widget,
    dpi: i32,
    tooltip: Vec<u16>,
}

impl Child {
    fn create(parent: HWND, spec: &Widget) -> Result<HWND, String> {
        let (class, style) = if let Some(edit) = &spec.edit {
            let base = if edit.multiline {
                ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | WS_VSCROLL as i32
            } else {
                ES_AUTOHSCROLL
            };
            (w!("EDIT"), base | if edit.secret { ES_PASSWORD } else { 0 })
        } else {
            (w!("BUTTON"), BS_OWNERDRAW)
        };
        // SAFETY: child lifetime is bounded by the parent. Strings are copied by CreateWindowExW.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class,
                null(),
                WS_TABSTOP | WS_CHILD | style as u32,
                0,
                0,
                0,
                0,
                parent,
                null_mut(),
                null_mut(),
                null(),
            )
        };
        if hwnd.is_null() {
            return Err(format!(
                "Can't create a Windows control. {}",
                std::io::Error::last_os_error()
            ));
        }
        if spec.edit.is_some() {
            // SAFETY: edit messages take scalar values and have no retained pointers.
            unsafe {
                SendMessageW(hwnd, EM_SETLIMITTEXT, 32767, 0);
                SendMessageW(
                    hwnd,
                    EM_SETMARGINS,
                    (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                    0,
                );
                if spec
                    .edit
                    .as_ref()
                    .is_some_and(|e| !e.multiline && !e.secret)
                    && SetWindowSubclass(hwnd, Some(edit_proc), 1, 0) == 0
                {
                    DestroyWindow(hwnd);
                    return Err("Windows couldn't initialize the text field.".into());
                }
            }
        }
        Ok(hwnd)
    }

    fn tip(&mut self, parent: HWND, tips: HWND, msg: u32) {
        if tips.is_null() {
            return;
        }
        let info = TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as u32,
            hwnd: parent,
            uFlags: TTF_IDISHWND | TTF_SUBCLASS,
            uId: self.hwnd as usize,
            lpszText: self.tooltip.as_mut_ptr(),
            ..Default::default()
        };
        // SAFETY: tooltip text is retained with the widget until TTM_DELTOOLW.
        unsafe {
            SendMessageW(tips, msg, 0, &raw const info as isize);
        }
    }

    pub fn read(&mut self) -> String {
        // SAFETY: get length and copy on the owning thread, reserving room for the terminator.
        unsafe {
            let len = GetWindowTextLengthW(self.hwnd);
            let mut text = vec![0; len as usize + 1];
            let got = GetWindowTextW(self.hwnd, text.as_mut_ptr(), len + 1);
            let s = String::from_utf16_lossy(&text[..got as usize]);
            if let Some(edit) = &mut self.spec.edit {
                edit.text.clone_from(&s);
            }
            s
        }
    }

    fn destroy(mut self, parent: HWND, tips: HWND) {
        self.tip(parent, tips, TTM_DELTOOLW);
        // SAFETY: the control is no longer in our set and will never be addressed again.
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

pub struct Controls {
    parent: HWND,
    tips: HWND,
    tracked: HWND,
    pub items: Vec<Child>,
}

// A row can have multiple clickable regions separated by another button.
// Tab visits each logical action once, in its first position in the frame.
fn next_focus(
    keys: impl Iterator<Item = Focus>,
    current: Option<Focus>,
    backwards: bool,
) -> Option<Focus> {
    let mut order = Vec::new();
    for key in keys {
        if !order.contains(&key) {
            order.push(key);
        }
    }
    let len = order.len();
    if len == 0 {
        return None;
    }
    let next = match order.iter().position(|&key| Some(key) == current) {
        Some(i) if backwards => (i + len - 1) % len,
        Some(i) => (i + 1) % len,
        None if backwards => len - 1,
        None => 0,
    };
    Some(order[next])
}

impl Controls {
    pub fn new(parent: HWND) -> Self {
        // SAFETY: tooltip is a common control owned by the main window.
        let tips = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST,
                TOOLTIPS_CLASSW,
                null(),
                WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
                0,
                0,
                0,
                0,
                parent,
                null_mut(),
                null_mut(),
                null(),
            )
        };
        if !tips.is_null() {
            unsafe {
                SendMessageW(tips, TTM_SETMAXTIPWIDTH, 0, 520);
            }
        }
        Self {
            parent,
            tips,
            tracked: null_mut(),
            items: vec![],
        }
    }

    pub fn key(&self, hwnd: HWND) -> Option<Focus> {
        self.items
            .iter()
            .find(|c| c.hwnd == hwnd)
            .map(|c| c.spec.key)
    }

    pub fn focused(&self) -> Option<Focus> {
        // SAFETY: GetFocus returns the current thread's focused window or null.
        self.key(unsafe { GetFocus() })
    }

    pub fn focus(&self, key: Focus) {
        if let Some(item) = self.items.iter().find(|w| w.spec.key == key) {
            // SAFETY: focus is only changed to live controls on the same thread.
            unsafe {
                SetFocus(item.hwnd);
                if item.spec.edit.is_some() {
                    SendMessageW(item.hwnd, EM_SETSEL, 0, -1);
                }
            }
        }
    }

    pub fn tab(&self, backwards: bool) {
        let keys = self.items.iter().map(|c| c.spec.key);
        if let Some(next) = next_focus(keys, self.focused(), backwards) {
            self.focus(next);
        }
    }

    pub fn button(&self, hwnd: HWND) -> Option<ButtonHit> {
        let spec = &self.items.iter().find(|child| child.hwnd == hwnd)?.spec;
        match spec.key {
            Focus::Button(action) => Some(ButtonHit {
                action,
                rect: spec.rect,
            }),
            Focus::Field(_) => None,
        }
    }

    pub fn hovered_button(&self) -> Option<ButtonHit> {
        self.button(self.tracked)
    }

    pub fn mouse_move(&mut self, hwnd: HWND) -> bool {
        if hwnd == self.tracked {
            return false;
        }
        let had_hover = !self.tracked.is_null();
        self.tracked = null_mut();
        if self.button(hwnd).is_none() {
            return had_hover;
        }
        // Leave notifications go to the child under the pointer. The
        // parent may never receive a move before the pointer exits.
        let mut track = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        };
        // SAFETY: this is a live button on our UI thread. If the OS cannot
        // track it, omit the hover highlight so it cannot get stuck.
        if unsafe { TrackMouseEvent(&mut track) } == 0 {
            return had_hover;
        }
        self.tracked = hwnd;
        true
    }

    pub fn mouse_leave(&mut self, hwnd: HWND) -> bool {
        // A delayed leave from A must not clear a newer hover over B.
        if self.tracked == hwnd && !hwnd.is_null() {
            self.tracked = null_mut();
            return true;
        }
        false
    }

    pub fn sync(&mut self, widgets: Vec<Widget>, font: HFONT, scale: Scale) -> Result<(), String> {
        SYNCING.set(true);
        let result = self.reconcile(widgets, font, scale);
        SYNCING.set(false);
        result
    }

    fn reconcile(&mut self, widgets: Vec<Widget>, font: HFONT, scale: Scale) -> Result<(), String> {
        let mut old = std::mem::take(&mut self.items);
        // Consume matching controls from the end. On a normal repaint the
        // next match is last, so removing it never shifts the rest.
        old.reverse();
        for spec in widgets {
            let found = old.iter().rposition(|c| {
                c.spec.key == spec.key
                    && c.spec.edit.as_ref().map(|e| e.secret)
                        == spec.edit.as_ref().map(|e| e.secret)
            });
            let (mut child, created) = if let Some(i) = found {
                // Multiple controls can invoke the same action, e.g. Add project
                // in the toolbar and the empty list. Preserve occurrence order
                // so a redraw never moves the captured HWND to the other button.
                (old.remove(i), false)
            } else {
                let hwnd = match Child::create(self.parent, &spec) {
                    Ok(hwnd) => hwnd,
                    Err(error) => {
                        for item in old {
                            item.destroy(self.parent, self.tips);
                        }
                        return Err(error);
                    }
                };
                let initial = Widget {
                    key: spec.key,
                    rect: Default::default(),
                    edit: None,
                    label: String::new(),
                };
                (
                    Child {
                        hwnd,
                        spec: initial,
                        tooltip: vec![],
                        dpi: 0,
                    },
                    true,
                )
            };
            let hwnd = child.hwnd;
            let name_changed = created || child.spec.label != spec.label;
            // SAFETY: all controls are owned by this UI thread. Native edit
            // selection and undo are preserved unless the model actually changed.
            unsafe {
                if let Some(edit) = &spec.edit {
                    let before = child.spec.edit.as_ref();
                    if child.dpi != scale.0 {
                        SendMessageW(hwnd, WM_SETFONT, font as usize, 0);
                    }
                    if before.is_none_or(|old| old.text != edit.text) {
                        SetWindowTextW(hwnd, wide(&edit.text).as_ptr());
                    }
                    if before.is_none_or(|old| old.hint != edit.hint) && !edit.multiline {
                        SendMessageW(hwnd, EM_SETCUEBANNER, 1, wide(&edit.hint).as_ptr() as isize);
                    }
                } else if name_changed {
                    SetWindowTextW(hwnd, wide(&spec.label).as_ptr());
                }
                if name_changed {
                    if !created {
                        child.tip(self.parent, self.tips, TTM_DELTOOLW);
                    }
                    child.tooltip = wide(&spec.label);
                    child.tip(self.parent, self.tips, TTM_ADDTOOLW);
                }
                if spec.rect != child.spec.rect || child.dpi != scale.0 {
                    let a = scale.area(spec.rect);
                    SetWindowPos(
                        hwnd,
                        null_mut(),
                        a.left,
                        a.top,
                        (a.right - a.left).max(1),
                        (a.bottom - a.top).max(1),
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW | SWP_SHOWWINDOW,
                    );
                }
            }
            child.dpi = scale.0;
            child.spec = spec;
            self.items.push(child);
        }
        for item in old {
            self.mouse_leave(item.hwnd);
            item.destroy(self.parent, self.tips);
        }
        Ok(())
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        // The tooltip borrows the text in each Child. Remove its registrations
        // while those buffers and the parent window are still alive.
        for item in self.items.drain(..) {
            item.destroy(self.parent, self.tips);
        }
        if !self.tips.is_null() {
            // SAFETY: this is our own common control on its creating thread.
            unsafe {
                DestroyWindow(self.tips);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Action;

    #[test]
    fn edit_removes_its_subclass_before_forwarding_destruction() {
        use crate::desktop::window::repaint::TestParent;
        use windows_sys::Win32::UI::Shell::GetWindowSubclass;
        const EDIT_ID: usize = 7;
        thread_local! {
            static REMOVED: Cell<Option<bool>> = const { Cell::new(None) };
        }

        unsafe extern "system" fn observe(
            hwnd: HWND,
            msg: u32,
            wp: WPARAM,
            lp: LPARAM,
            id: usize,
            _: usize,
        ) -> LRESULT {
            // SAFETY: this callback sits below edit_proc on our test control.
            unsafe {
                if msg == WM_NCDESTROY {
                    let mut data = 0;
                    REMOVED.set(Some(
                        GetWindowSubclass(hwnd, Some(edit_proc), EDIT_ID, &mut data) == 0,
                    ));
                    RemoveWindowSubclass(hwnd, Some(observe), id);
                }
                DefSubclassProc(hwnd, msg, wp, lp)
            }
        }

        let parent = TestParent::new();
        // SAFETY: the hidden child and both callbacks belong to this thread.
        // Check the result here so a failed assertion cannot unwind through Windows.
        unsafe {
            let edit = CreateWindowExW(
                0,
                w!("EDIT"),
                null(),
                WS_CHILD,
                0,
                0,
                80,
                20,
                parent.0,
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!edit.is_null());
            assert_ne!(SetWindowSubclass(edit, Some(observe), 1, 0), 0);
            assert_ne!(SetWindowSubclass(edit, Some(edit_proc), EDIT_ID, 0), 0);
            assert_ne!(DestroyWindow(edit), 0);
        }
        assert_eq!(REMOVED.get(), Some(true));
    }

    #[test]
    fn tab_skips_disconnected_regions_of_the_same_action_in_both_directions() {
        let a = Focus::Button(Action::Refresh);
        let b = Focus::Field(crate::ui::Field::Search);
        let c = Focus::Button(Action::Settings);
        let keys = [a, b, a, c, c];
        let tab = |start, reverse| next_focus(keys.into_iter(), start, reverse);
        assert_eq!(tab(None, false), Some(a));
        assert_eq!(tab(Some(b), false), Some(c));
        assert_eq!(tab(Some(c), false), Some(a));
        assert_eq!(tab(Some(a), true), Some(c));
        assert_eq!(tab(Some(c), true), Some(b));
        assert_eq!(next_focus(std::iter::empty(), None, false), None);
    }
}
