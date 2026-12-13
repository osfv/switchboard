mod controls;
mod draw;
mod menu;
pub mod shell;
#[cfg(test)]
pub(crate) mod tests;
mod tray;
mod window;
#[cfg(test)]
pub(crate) use draw::captures::Surface;
#[cfg(test)]
pub(crate) use window::repaint::check_transitions;

use crate::ui::{
    Action, App, Focus,
    scene::{Font, Track},
};
use controls::Controls;
use draw::{Canvas, Scale};
pub use menu::Menu;
use std::ptr::null_mut;
use std::sync::mpsc::{self, Receiver, Sender};
use switchboard::{
    config::Config,
    engine::{self, Event, Notice},
};
use tray::Tray;
use window::Input;
pub use window::fatal;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    UI::{Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub struct Desktop {
    pub hwnd: HWND,
    pub tray: Tray,
    pub shortcut: String,
    controls: Controls,
    canvas: Canvas,
    dark: Option<bool>,
    tracks: Vec<Track>,
    drag: Option<(usize, i32)>,
    events: Receiver<Event>,
    sender: Sender<Event>,
    ticks: bool,
}

pub fn run() -> Result<(), String> {
    let Some(_instance) = window::Instance::acquire()? else {
        return Ok(());
    };
    let path = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or("Windows didn't provide a local application data folder.")?
        .join("switchboard")
        .join("settings.dat");
    let cfg = Config::load(&path).map_err(|e| {
        format!(
            "{e}\n\nSettings have been left untouched. Restore a backup or rename the file, \
             then reopen switchboard.\n\n{}",
            path.display()
        )
    })?;
    let (hwnd, icon) = window::create(cfg.window)?;
    let mut desktop = Desktop::new(hwnd, icon)?;
    let sender = desktop.sender.clone();
    let tray_result = desktop.tray.update(0, false);
    let hidden = std::env::args_os().nth(1).is_some_and(|s| s == "--tray") && tray_result.is_ok();
    let address = hwnd as usize;
    let (commands, worker) = engine::spawn(path, cfg.clone(), !hidden, move |event| {
        post(&sender, address, event)
    })
    .map_err(|e| format!("Can't start the process manager. {e}"))?;
    let hotkey = desktop.change_shortcut(&cfg.settings.shortcut);
    let mut app = App::new(cfg, commands, hidden);
    if let Err(e) = tray_result.and(hotkey) {
        app.error(e);
    }
    if !hidden {
        desktop.render(&mut app)?;
        desktop.show();
    }
    let outcome = desktop.pump(&mut app);
    drop(app);
    drop(desktop);
    // SAFETY: all application handlers have finished and the owning thread destroys the window once.
    unsafe {
        DestroyWindow(hwnd);
    }
    if worker.join().is_err() {
        return Err("The process manager stopped unexpectedly.".into());
    }
    outcome
}

fn post(tx: &Sender<Event>, address: usize, event: Event) {
    if tx.send(event).is_ok() {
        // SAFETY: no Rust pointer crosses the thread boundary via Windows messages.
        unsafe {
            PostMessageW(address as HWND, window::WAKE, 0, 0);
        }
    }
}

impl Desktop {
    fn new(hwnd: HWND, icon: HICON) -> Result<Self, String> {
        let (sender, events) = mpsc::channel();
        Ok(Self {
            hwnd,
            tray: Tray::new(hwnd, icon),
            shortcut: String::new(),
            controls: Controls::new(hwnd),
            canvas: Canvas::new()?,
            dark: None,
            tracks: vec![],
            drag: None,
            events,
            sender,
            ticks: false,
        })
    }

    pub fn change_shortcut(&mut self, shortcut: &str) -> Result<(), String> {
        shell::set_shortcut(self.hwnd, &self.shortcut, shortcut)?;
        self.shortcut = shortcut.into();
        Ok(())
    }

    pub fn open(&self, item: shell::Open) -> Result<(), String> {
        let tx = self.sender.clone();
        let address = self.hwnd as usize;
        std::thread::Builder::new()
            .name("shell".into())
            .spawn(move || {
                if let Err(e) = shell::open(item) {
                    post(&tx, address, Event::Message(Notice::Error, e));
                }
            })
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn menu(&self, entries: &[Menu]) -> Option<Action> {
        let point = self
            .controls
            .items
            .iter()
            .find(|c| Some(c.spec.key) == self.controls.focused())
            .map(|item| {
                let mut area = RECT::default();
                // SAFETY: the focused control is a live child of our window.
                unsafe {
                    GetWindowRect(item.hwnd, &mut area);
                }
                POINT {
                    x: area.left,
                    y: area.bottom,
                }
            });
        Menu::choose(self.hwnd, entries, point)
    }

    pub fn show(&self) {
        // SAFETY: these methods run only on the owning UI thread.
        unsafe {
            ShowWindow(
                self.hwnd,
                if IsIconic(self.hwnd) != 0 {
                    SW_RESTORE
                } else {
                    SW_SHOW
                },
            );
            SetForegroundWindow(self.hwnd);
        }
    }

    pub fn hide(&self) {
        // SAFETY: hide preserves the window and its notification icon.
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    pub fn placement(&self) -> Option<[i32; 4]> {
        let mut r = RECT::default();
        // SAFETY: GetWindowRect writes the supplied rectangle synchronously.
        unsafe {
            if IsIconic(self.hwnd) != 0
                || IsZoomed(self.hwnd) != 0
                || GetWindowRect(self.hwnd, &mut r) == 0
            {
                return None;
            }
        }
        Some([r.left, r.top, r.right - r.left, r.bottom - r.top])
    }

    fn scale(&self) -> Scale {
        // SAFETY: the window is valid throughout the event loop.
        Scale(unsafe { GetDpiForWindow(self.hwnd) }.max(96) as i32)
    }

    fn render(&mut self, app: &mut App) -> Result<(), String> {
        if app.hidden || app.done {
            return Ok(());
        }
        let mut r = RECT::default();
        // SAFETY: read the client size of our window on its owning thread.
        unsafe {
            GetClientRect(self.hwnd, &mut r);
        }
        if r.right <= 0 || r.bottom <= 0 {
            return Ok(());
        }
        let scale = self.scale();
        app.focus = app.set_focus.or(self.controls.focused());
        app.hover = self.controls.hovered_button();
        let frame = app.view(scale.dip(r.right), scale.dip(r.bottom));
        if self.dark != Some(frame.dark) {
            let dark = i32::from(frame.dark);
            // SAFETY: the DWM attribute expects a BOOL by pointer, valid during this synchronous call.
            unsafe {
                DwmSetWindowAttribute(
                    self.hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                    (&raw const dark).cast(),
                    4,
                );
            }
            self.dark = Some(frame.dark);
        }
        self.canvas
            .render(self.hwnd, &frame, (r.right, r.bottom), scale)?;
        let font = self.canvas.font(scale, Font::Text);
        self.tracks = frame.tracks;
        self.controls.sync(frame.controls, font, scale)?;
        if let Some(key) = app.set_focus.take() {
            self.controls.focus(key);
        }
        // SAFETY: buffers and children are ready before the invalidation.
        unsafe {
            RedrawWindow(
                self.hwnd,
                std::ptr::null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ALLCHILDREN,
            );
        }
        Ok(())
    }

    fn pump(&mut self, app: &mut App) -> Result<(), String> {
        let mut msg = MSG::default();
        let mut dirty = true;
        while !app.done {
            while let Some(input) = window::next_input() {
                dirty |= self.dispatch(app, input);
            }
            if app.done {
                break;
            }
            if dirty {
                self.render(app)?;
            }
            dirty = false;
            let tick = app.needs_timer() && !app.hidden;
            // SAFETY: this is the only message pump for our top-level window and controls.
            unsafe {
                if tick != self.ticks {
                    if tick {
                        SetTimer(self.hwnd, 1, 160, None);
                    } else {
                        KillTimer(self.hwnd, 1);
                    }
                    self.ticks = tick;
                }
                let res = GetMessageW(&mut msg, null_mut(), 0, 0);
                if res == -1 {
                    return Err(std::io::Error::last_os_error().to_string());
                }
                if res == 0 {
                    break;
                }
                let mut consumed = false;
                match msg.message {
                    WM_KEYDOWN => {
                        let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
                        let shift = GetKeyState(VK_SHIFT as i32) < 0;
                        let vk = msg.wParam as u16;
                        app.focus = self.controls.focused();
                        app.keyboard = true;
                        if vk == VK_TAB && !ctrl {
                            self.controls.tab(shift);
                            consumed = true;
                        } else if vk == b'A' as u16
                            && ctrl
                            && matches!(app.focus, Some(Focus::Field(_)))
                        {
                            SendMessageW(
                                msg.hwnd,
                                windows_sys::Win32::UI::Controls::EM_SETSEL,
                                0,
                                -1,
                            );
                            consumed = true;
                        } else {
                            consumed = app.key(vk, ctrl, shift, self);
                        }
                        dirty |= consumed;
                    }
                    WM_MOUSEMOVE => dirty |= self.controls.mouse_move(msg.hwnd),
                    WM_MOUSELEAVE => dirty |= self.controls.mouse_leave(msg.hwnd),
                    WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN => {
                        app.keyboard = false;
                        app.pressed = self.controls.button(msg.hwnd);
                        dirty = true;
                    }
                    WM_LBUTTONUP | WM_RBUTTONUP => {
                        dirty |= app.pressed.take().is_some();
                    }
                    WM_MOUSEWHEEL => {
                        if self.controls.key(msg.hwnd) == Some(Focus::Field(crate::ui::Field::Env))
                        {
                            DispatchMessageW(&msg);
                            continue;
                        }
                        let mut pt = msg.pt;
                        ScreenToClient(self.hwnd, &mut pt);
                        let scale = self.scale();
                        let x = scale.dip(pt.x);
                        let y = scale.dip(pt.y);
                        let delta = (msg.wParam >> 16) as i16 as i32;
                        if let Some(track) = self
                            .tracks
                            .iter()
                            .find(|t| t.area.contains(x, y))
                            .or(self.tracks.first())
                        {
                            let steps = (-delta / 40).clamp(-12, 12);
                            let offset = track
                                .offset
                                .saturating_add_signed(steps as isize)
                                .min(track.max);
                            app.scroll_to(track.kind, offset, track.visible);
                            dirty = true;
                            consumed = true;
                        }
                    }
                    _ => (),
                }
                if !consumed {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        Ok(())
    }

    pub fn track(&self, kind: crate::ui::scene::Scroll) -> Option<&Track> {
        self.tracks.iter().find(|t| t.kind == kind)
    }

    fn dispatch(&mut self, app: &mut App, input: Input) -> bool {
        match input {
            Input::Render => (),
            Input::Close => app.close(self),
            Input::Wake => {
                let mut any = false;
                while let Ok(event) = self.events.try_recv() {
                    app.event(event, self);
                    any = true;
                }
                return any;
            }
            Input::Hotkey => {
                app.reveal(self);
                app.action(Action::Palette, self);
            }
            Input::Show => app.reveal(self),
            Input::TrayMenu => {
                if let Some(a) = Menu::choose(self.hwnd, &app.tray_menu(), None) {
                    if !matches!(a, Action::Control(_, engine::Operation::Launch)) {
                        app.reveal(self);
                    }
                    app.action(a, self);
                }
            }
            Input::Explorer => app.update_tray(self, true),
            Input::Theme => app.system_dark = shell::system_dark(),
            Input::Tick => return app.tick(),
            Input::Click(hwnd) => {
                if let Some(Focus::Button(a)) = self.controls.key(hwnd) {
                    app.action(a, self);
                }
            }
            Input::Context(hwnd) => {
                if let Some(Focus::Button(a)) = self.controls.key(hwnd) {
                    app.context(a, self);
                }
            }
            Input::Changed(hwnd) => {
                if let Some(child) = self.controls.items.iter_mut().find(|c| c.hwnd == hwnd)
                    && let Focus::Field(field) = child.spec.key
                {
                    app.changed(field, child.read());
                }
            }
            Input::Down(x, y) => {
                let (x, y) = (self.scale().dip(x), self.scale().dip(y));
                if let Some(field) = self
                    .controls
                    .items
                    .iter()
                    .find(|c| c.spec.edit.is_some() && c.spec.rect.pad(-9, -7).contains(x, y))
                {
                    self.controls.focus(field.spec.key);
                    return true;
                }
                for (i, t) in self.tracks.iter().enumerate() {
                    if t.max > 0 && t.thumb.pad(-5, 0).contains(x, y) {
                        self.drag = Some((i, y - t.thumb.y));
                        // SAFETY: acquire capture only while dragging a scrollbar.
                        unsafe {
                            SetCapture(self.hwnd);
                        }
                        return false;
                    }
                }
                // SAFETY: clicking blank space returns focus to the parent.
                unsafe {
                    SetFocus(self.hwnd);
                }
                app.background_click(x, y);
            }
            Input::Drag(y) => {
                if let Some((i, d)) = self.drag
                    && let Some(t) = self.tracks.get(i)
                {
                    let top = self.scale().dip(y) - d - t.area.y;
                    let range = (t.area.h - t.thumb.h).max(1);
                    let offset = (top.clamp(0, range) as usize * t.max) / range as usize;
                    app.scroll_to(t.kind, offset, t.visible);
                }
            }
            Input::Release => {
                if self.drag.take().is_some() {
                    // SAFETY: release this thread's capture after a drag.
                    unsafe {
                        ReleaseCapture();
                    }
                }
            }
            Input::Visible(visible) => {
                // Initial creation can send WM_SIZE while the new window is still hidden.
                if unsafe { IsWindowVisible(self.hwnd) != 0 } {
                    app.visibility(visible);
                }
            }
            Input::Placement => app.remember(self),
        }
        true
    }
}
