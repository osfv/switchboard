use super::shell::wide;
use crate::ui::Action;
use std::ptr::null;
use windows_sys::Win32::{Foundation::*, UI::WindowsAndMessaging::*};

pub enum Menu {
    Item(String, Action),
    Group(String, Vec<Menu>),
    Label(String),
    Rule,
}

impl Menu {
    pub fn item(text: impl Into<String>, action: Action) -> Self {
        Self::Item(text.into(), action)
    }

    fn build(items: &[Menu], commands: &mut Vec<Action>) -> HMENU {
        // SAFETY: strings are copied by AppendMenu. Command IDs index a private
        // vector, never an externally supplied process ID. The root owns submenus.
        unsafe {
            let menu = CreatePopupMenu();
            for item in items {
                let (flags, id, label) = match item {
                    Self::Item(name, action) => {
                        commands.push(*action);
                        (MF_STRING, commands.len(), name)
                    }
                    Self::Group(name, children) => {
                        (MF_POPUP, Self::build(children, commands) as usize, name)
                    }
                    Self::Label(name) => (MF_STRING | MF_DISABLED | MF_GRAYED, 0, name),
                    Self::Rule => {
                        AppendMenuW(menu, MF_SEPARATOR, 0, null());
                        continue;
                    }
                };
                AppendMenuW(menu, flags, id, wide(label.replace('&', "&&")).as_ptr());
            }
            menu
        }
    }

    pub fn choose(hwnd: HWND, items: &[Menu], anchor: Option<POINT>) -> Option<Action> {
        let mut actions = vec![];
        let menu = Self::build(items, &mut actions);
        // SAFETY: TrackPopupMenu runs a nested message loop on the owning thread.
        // TPM_RETURNCMD lets us verify the index before issuing an action.
        unsafe {
            let mut cursor = POINT::default();
            GetCursorPos(&mut cursor);
            let p = anchor.unwrap_or(cursor);
            SetForegroundWindow(hwnd);
            let index = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
                p.x,
                p.y,
                0,
                hwnd,
                null(),
            );
            PostMessageW(hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
            actions.get((index as usize).wrapping_sub(1)).copied()
        }
    }
}
