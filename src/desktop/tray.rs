use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::*};

pub const CALLBACK: u32 = WM_APP + 2;

pub struct Tray {
    hwnd: HWND,
    icon: HICON,
    count: Option<usize>,
    last_balloon: Option<Instant>,
}

fn copy_label<const N: usize>(output: &mut [u16; N], text: &str) {
    for (dst, src) in output[..N - 1].iter_mut().zip(text.encode_utf16()) {
        *dst = src;
    }
    if (0xD800..=0xDBFF).contains(&output[N - 2]) {
        output[N - 2] = 0;
    }
}

impl Tray {
    pub fn new(hwnd: HWND, icon: HICON) -> Self {
        Self {
            hwnd,
            icon,
            count: None,
            last_balloon: None,
        }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uCallbackMessage: CALLBACK,
            hIcon: self.icon,
            ..Default::default()
        }
    }

    pub fn present(&self) -> bool {
        self.count.is_some()
    }

    pub fn update(&mut self, count: usize, explorer_restarted: bool) -> Result<(), String> {
        if explorer_restarted {
            self.count = None;
        }
        if self.count == Some(count) {
            return Ok(());
        }
        let mut data = self.data();
        data.uFlags = NIF_TIP | NIF_SHOWTIP | NIF_ICON | NIF_MESSAGE;
        copy_label(&mut data.szTip, &format!("switchboard — {count} running"));
        // SAFETY: this live window owns the icon. The shell copies the data synchronously.
        unsafe {
            if self.present() && Shell_NotifyIconW(NIM_MODIFY, &data) != 0 {
                self.count = Some(count);
                return Ok(());
            }
            if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
                self.count = None;
                return Err("The tray icon is unavailable. Closing will ask to exit.".into());
            }
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            Shell_NotifyIconW(NIM_SETVERSION, &data);
        }
        self.count = Some(count);
        Ok(())
    }

    pub fn notify(&mut self, message: &str, error: bool) {
        if !self.present()
            || self
                .last_balloon
                .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
        {
            return;
        }
        let mut data = self.data();
        data.uFlags = NIF_INFO | NIF_REALTIME;
        data.dwInfoFlags = if error { NIIF_ERROR } else { NIIF_INFO };
        copy_label(&mut data.szInfoTitle, "switchboard");
        copy_label(&mut data.szInfo, message);
        // SAFETY: fixed-size buffers contain terminated UTF-16. Windows may suppress notifications.
        if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } != 0 {
            self.last_balloon = Some(Instant::now());
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: remove only the icon owned by this window.
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.data());
        }
    }
}
