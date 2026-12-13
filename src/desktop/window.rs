//! Windows may re-enter a WndProc during SetWindowText, a shell menu, or
//! focus changes. Queue application actions instead of lending those calls a
//! mutable reference to Rust state. Only painting and sizing reply immediately.
use super::{
    controls::SYNCING,
    draw::{self, Scale},
    shell::wide,
    tray,
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
use windows_sys::core::w;

#[cfg(test)]
pub(super) mod repaint;

pub const WAKE: u32 = WM_APP + 1;
const SHOW: u32 = WM_APP + 3;
const CLASS: *const u16 = w!("switchboard.MainWindow.1");
// 1080p at 200% scale leaves about 492 logical pixels above the taskbar.
const MIN_WIDTH: i32 = 792;
const MIN_HEIGHT: i32 = 492;

pub enum Input {
    Render,
    Close,
    Wake,
    Hotkey,
    Show,
    TrayMenu,
    Explorer,
    Theme,
    Tick,
    Click(HWND),
    Changed(HWND),
    Context(HWND),
    Down(i32, i32),
    Release,
    Drag(i32),
    Visible(bool),
    Placement,
}

thread_local! {
    static EVENTS: RefCell<VecDeque<Input>> = const { RefCell::new(VecDeque::new()) };
    static TASKBAR: Cell<u32> = const { Cell::new(0) };
}

fn queue(hwnd: HWND, event: Input) {
    EVENTS.with_borrow_mut(|queue| {
        if queue.is_empty() {
            // SAFETY: a posted message carries no pointers, just wakes GetMessage.
            unsafe {
                PostMessageW(hwnd, WM_NULL, 0, 0);
            }
        }
        queue.push_back(event);
    });
}

pub fn next_input() -> Option<Input> {
    EVENTS.with_borrow_mut(VecDeque::pop_front)
}

fn low(lp: LPARAM) -> i32 {
    lp as i16 as i32
}
fn high(lp: LPARAM) -> i32 {
    (lp >> 16) as i16 as i32
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: the OS calls this procedure on the owning UI thread. Message-specific
    // pointers below are interpreted only for the corresponding Win32 message.
    unsafe {
        match msg {
            WM_PAINT => draw::paint(hwnd),
            WM_ERASEBKGND => return 1,
            // BS_OWNERDRAW erases the entire child with COLOR_BTNFACE before
            // WM_DRAWITEM unless we provide a brush. Our back buffer already
            // contains every pixel, including each button's background.
            WM_CTLCOLORBTN => return GetStockObject(NULL_BRUSH) as LRESULT,
            WM_CTLCOLOREDIT => return draw::edit_brush(wp as HDC),
            WM_DRAWITEM if wp != usize::MAX && lp != 0 => {
                let item = &*(lp as *const DRAWITEMSTRUCT);
                if item.CtlType == ODT_BUTTON {
                    draw::button(hwnd, item);
                    return 1;
                }
            }
            WM_COMMAND if lp != 0 && !SYNCING.get() => match (wp >> 16) as u32 {
                BN_CLICKED => queue(hwnd, Input::Click(lp as HWND)),
                EN_CHANGE => queue(hwnd, Input::Changed(lp as HWND)),
                EN_SETFOCUS | EN_KILLFOCUS => queue(hwnd, Input::Render),
                _ => (),
            },
            WM_GETMINMAXINFO if lp != 0 => {
                let scale = Scale(GetDpiForWindow(hwnd).max(96) as i32);
                let info = &mut *(lp as *mut MINMAXINFO);
                info.ptMinTrackSize = POINT {
                    x: scale.px(MIN_WIDTH),
                    y: scale.px(MIN_HEIGHT),
                };
            }
            WM_DPICHANGED if lp != 0 => {
                let r = *(lp as *const RECT);
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                queue(hwnd, Input::Render);
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED => queue(hwnd, Input::Theme),
            WM_CONTEXTMENU => queue(hwnd, Input::Context(wp as HWND)),
            WM_SIZE => queue(
                hwnd,
                Input::Visible(wp != SIZE_MINIMIZED as usize && IsWindowVisible(hwnd) != 0),
            ),
            WM_EXITSIZEMOVE => queue(hwnd, Input::Placement),
            WM_LBUTTONDOWN => queue(hwnd, Input::Down(low(lp), high(lp))),
            WM_LBUTTONUP | WM_CAPTURECHANGED => queue(hwnd, Input::Release),
            WM_MOUSEMOVE if GetCapture() == hwnd => queue(hwnd, Input::Drag(high(lp))),
            WM_TIMER if wp == 1 => queue(hwnd, Input::Tick),
            WM_CLOSE => queue(hwnd, Input::Close),
            WM_DESTROY => PostQuitMessage(0),
            WM_HOTKEY if wp == 1 => queue(hwnd, Input::Hotkey),
            WAKE => queue(hwnd, Input::Wake),
            SHOW => queue(hwnd, Input::Show),
            tray::CALLBACK => match lp as u16 as u32 {
                WM_CONTEXTMENU | WM_RBUTTONUP => queue(hwnd, Input::TrayMenu),
                NIN_SELECT | NIN_BALLOONUSERCLICK | WM_LBUTTONUP => queue(hwnd, Input::Show),
                n if n == NIN_SELECT + 1 => queue(hwnd, Input::Show),
                _ => (),
            },
            _ if msg != 0 && msg == TASKBAR.get() => queue(hwnd, Input::Explorer),
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    }
}

pub struct Instance(HANDLE);
impl Instance {
    pub fn acquire() -> Result<Option<Self>, String> {
        // SAFETY: ownership of the mutex handle is tied to Instance. A second
        // launch only asks the existing window to show, never forwards commands.
        unsafe {
            let mutex = CreateMutexW(
                null(),
                0,
                w!("Local\\switchboard.6cf43dfe-0211-47fa-8e7c-5dbc96e98426"),
            );
            if mutex.is_null() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let guard = Self(mutex);
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let hwnd = FindWindowW(CLASS, null());
                if !hwnd.is_null() {
                    let mut pid = 0;
                    GetWindowThreadProcessId(hwnd, &mut pid);
                    if pid != 0 {
                        AllowSetForegroundWindow(pid);
                    }
                    PostMessageW(hwnd, SHOW, 0, 0);
                }
                Ok(None)
            } else {
                Ok(Some(guard))
            }
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: this is our mutex handle and is closed exactly once.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub fn create(bounds: Option<[i32; 4]>) -> Result<(HWND, HICON), String> {
    // SAFETY: all class strings and shared resource handles have process lifetime.
    unsafe {
        TASKBAR.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        InitCommonControls();
        let module = GetModuleHandleW(null());
        let load = |n| LoadImageW(module, 101 as *const u16, IMAGE_ICON, n, n, LR_SHARED);
        let icon = load(GetSystemMetrics(SM_CXSMICON));
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            hInstance: module,
            lpfnWndProc: Some(procedure),
            lpszClassName: CLASS,
            hIcon: load(GetSystemMetrics(SM_CXICON)),
            hIconSm: icon,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let [x, y, width, height] = placement(bounds);
        let hwnd = CreateWindowExW(
            0,
            CLASS,
            w!("switchboard"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            x,
            y,
            width,
            height,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if hwnd.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok((hwnd, icon))
    }
}

fn placement(bounds: Option<[i32; 4]>) -> [i32; 4] {
    let saved = bounds.filter(|[_, _, w, h]| *w >= 600 && *h >= 400 && *w <= 32000 && *h <= 32000);
    let [x, y, w, h] = saved.unwrap_or([0; 4]);
    let requested = RECT {
        left: x,
        top: y,
        right: x.saturating_add(w),
        bottom: y.saturating_add(h),
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: MonitorFromRect returns a borrowed display handle. The initialized
    // MONITORINFO has space for both the work rectangle and the monitor rectangle.
    unsafe {
        if GetMonitorInfoW(
            MonitorFromRect(&requested, MONITOR_DEFAULTTOPRIMARY),
            &mut info,
        ) == 0
        {
            return [CW_USEDEFAULT, CW_USEDEFAULT, 1060, 730];
        }
        let area = info.rcWork;
        let scale = Scale(GetDpiForSystem() as i32);
        let width = w
            .max(scale.px(if saved.is_some() { MIN_WIDTH } else { 1060 }))
            .min(area.right - area.left);
        let height = h
            .max(scale.px(if saved.is_some() { MIN_HEIGHT } else { 730 }))
            .min(area.bottom - area.top);
        let (x, y) = if saved.is_some() {
            (
                x.clamp(area.left, area.right - width),
                y.clamp(area.top, area.bottom - height),
            )
        } else {
            (
                (area.left + area.right - width) / 2,
                (area.top + area.bottom - height) / 2,
            )
        };
        [x, y, width, height]
    }
}

pub fn fatal(message: &str) {
    // SAFETY: used only when no usable application window is available.
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(message).as_ptr(),
            w!("switchboard"),
            MB_ICONERROR | MB_OK,
        );
    }
}
