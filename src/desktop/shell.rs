//! Windows integrations which don't participate in painting or window dispatch.

use std::ffi::OsStr;
use std::io;
use std::num::NonZeroIsize;
use std::os::windows::{ffi::OsStrExt, process::CommandExt};
use std::path::PathBuf;
use std::process::Command;
use std::ptr::{null, null_mut};

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, Win32WindowHandle, WindowHandle,
};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::{
    Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize},
    DataExchange::*,
    Memory::*,
    Ole::CF_UNICODETEXT,
    Registry::*,
    Threading::CREATE_NO_WINDOW,
};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::*, Shell::ShellExecuteW, WindowsAndMessaging::*,
};
use windows_sys::core::w;

pub fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

pub fn system_dark() -> bool {
    let mut value = 1u32;
    let mut len = 4;
    // SAFETY: RegGetValueW only writes a DWORD into the supplied four-byte buffer.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut value).cast(),
            &mut len,
        ) == ERROR_SUCCESS
            && value == 0
    }
}

pub fn startup(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let line = wide(format!("\"{}\" --tray", exe.display()));
    if enabled && line.len() > 260 {
        return Err(
            "The startup path is too long. Move switchboard to a shorter path first.".into(),
        );
    }
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let name = w!("switchboard");
    let mut data = [0u16; 512];
    let mut len = size_of_val(&data) as u32;
    // SAFETY: strings are nul terminated. The input and output buffers live until each call returns.
    let result = unsafe {
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_SZ,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut len,
        );
        match status {
            ERROR_FILE_NOT_FOUND if !enabled => return Ok(()),
            ERROR_FILE_NOT_FOUND => (),
            ERROR_SUCCESS if data.get(..len as usize / 2) == Some(line.as_slice()) => {
                if enabled {
                    return Ok(());
                }
            }
            ERROR_SUCCESS => {
                return Err("Another copy uses the switchboard startup entry. Check Startup apps in Windows.".into());
            }
            _ => return Err(io::Error::from_raw_os_error(status as i32).to_string()),
        }
        if enabled {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key,
                name,
                REG_SZ,
                line.as_ptr().cast(),
                (2 * line.len()) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name)
        }
    };
    if result == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!(
            "Windows couldn't update Startup apps. {}",
            io::Error::from_raw_os_error(result as i32)
        ))
    }
}

pub fn set_shortcut(hwnd: HWND, old: &str, new: &str) -> Result<(), String> {
    let binding = parse_shortcut(new)?;
    let previous = parse_shortcut(old).ok().flatten();
    if binding == previous {
        return Ok(());
    }
    // SAFETY: the window and both registrations belong to the calling UI thread.
    unsafe {
        if previous.is_some() {
            UnregisterHotKey(hwnd, 1);
        }
        if let Some((mods, vk)) = binding
            && RegisterHotKey(hwnd, 1, mods | MOD_NOREPEAT, vk) == 0
        {
            if let Some((mods, vk)) = previous
                && RegisterHotKey(hwnd, 1, mods | MOD_NOREPEAT, vk) == 0
            {
                return Err("Neither shortcut is available. Use Ctrl+K inside switchboard and choose another global shortcut.".into());
            }
            return Err(format!(
                "Windows couldn't register {new}. Choose an unused shortcut in Settings. Ctrl+K still works here."
            ));
        }
    }
    Ok(())
}

pub fn parse_shortcut(text: &str) -> Result<Option<(u32, u32)>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let mut mods = 0;
    let mut key = None;
    for part in text.split('+').map(|s| s.trim().to_ascii_uppercase()) {
        match part.as_str() {
            "CTRL" if mods & MOD_CONTROL == 0 => mods |= MOD_CONTROL,
            "ALT" if mods & MOD_ALT == 0 => mods |= MOD_ALT,
            "SHIFT" if mods & MOD_SHIFT == 0 => mods |= MOD_SHIFT,
            "SPACE" if key.is_none() => key = Some(u32::from(VK_SPACE)),
            _ if key.is_none() && part.len() == 1 && part.as_bytes()[0].is_ascii_alphanumeric() => {
                key = Some(part.as_bytes()[0] as u32);
            }
            _ => return Err(
                "Use Ctrl, Alt or Shift plus one letter, digit or Space. Leave blank to disable."
                    .into(),
            ),
        }
    }
    if mods & (MOD_CONTROL | MOD_ALT) == 0 {
        return Err("Include Ctrl or Alt in the global shortcut.".into());
    }
    key.map(|vk| Some((mods, vk)))
        .ok_or_else(|| "Add a letter, digit or Space to the shortcut.".into())
}

pub fn copy(hwnd: HWND, text: &str) -> Result<(), String> {
    let text = wide(text);
    // SAFETY: allocate movable storage and transfer ownership only after a successful SetClipboardData.
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2);
        if block.is_null() {
            return Err("Not enough memory to copy this text.".into());
        }
        let dst = GlobalLock(block).cast::<u16>();
        if dst.is_null() {
            GlobalFree(block);
            return Err("Windows couldn't prepare the clipboard.".into());
        }
        std::ptr::copy_nonoverlapping(text.as_ptr(), dst, text.len());
        GlobalUnlock(block);
        if OpenClipboard(hwnd) == 0 {
            GlobalFree(block);
            return Err("The clipboard is busy. Try again.".into());
        }
        let ok = EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT.into(), block).is_null();
        CloseClipboard();
        if !ok {
            GlobalFree(block);
            return Err("Windows couldn't copy that text.".into());
        }
    }
    Ok(())
}

struct Owner(NonZeroIsize);

impl HasWindowHandle for Owner {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: Owner is created only on the UI thread during a synchronous modal dialog.
        Ok(unsafe { WindowHandle::borrow_raw(Win32WindowHandle::new(self.0).into()) })
    }
}

impl HasDisplayHandle for Owner {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}

pub fn pick_folder(hwnd: HWND) -> Option<PathBuf> {
    let owner = Owner(NonZeroIsize::new(hwnd as isize)?);
    rfd::FileDialog::new()
        .set_title("Choose a project folder")
        .set_parent(&owner)
        .pick_folder()
}

pub enum Open {
    Url(String),
    Folder(PathBuf),
    Editor(PathBuf, String),
    Terminal(PathBuf, String),
}

pub fn open(item: Open) -> Result<(), String> {
    let path = match &item {
        Open::Url(url) => {
            // A user-configured URL must be loopback. A specific LAN address is
            // allowed only for a socket verified on a local interface right now.
            if switchboard::config::validate_url(url).is_err()
                && !switchboard::discovery::listeners()?
                    .iter()
                    .any(|ep| ep.url() == *url)
            {
                return Err("Only local HTTP and HTTPS addresses can be opened.".into());
            }
            return shell_open(OsStr::new(url));
        }
        Open::Folder(path) | Open::Editor(path, _) | Open::Terminal(path, _) => path,
    };
    if !path.is_absolute() || !path.is_dir() {
        return Err("Folder missing or unavailable. Check the project path.".into());
    }
    match &item {
        Open::Editor(_, program) | Open::Terminal(_, program) => {
            let label = if matches!(item, Open::Editor(..)) {
                "editor"
            } else {
                "terminal"
            };
            let exe = find_program(program).ok_or_else(|| {
                format!("Cannot find the preferred {label}. Set its full .exe path in Settings.")
            })?;
            let mut command = Command::new(&exe);
            command.current_dir(path);
            if matches!(item, Open::Editor(..)) {
                command.arg(path).creation_flags(CREATE_NO_WINDOW);
            } else if exe
                .file_stem()
                .is_some_and(|s| s.eq_ignore_ascii_case("wt"))
            {
                // wt interprets semicolons in its arguments as command
                // separators. Resolve "." from the inherited working folder.
                command.args(["-d", "."]);
            }
            command
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("Can't open the preferred {label}. {e}"))
        }
        Open::Folder(_) => shell_open(path.as_os_str()),
        Open::Url(_) => unreachable!(),
    }
}

// Don't search the target project for an editor, or pass its path through cmd.exe.
// VS Code usually places only a .cmd shim in PATH with Code.exe one level up.
fn find_program(program: &str) -> Option<PathBuf> {
    let mut path = PathBuf::from(program);
    if path.extension().is_none() {
        path.set_extension("exe");
    }
    if !path.extension()?.eq_ignore_ascii_case("exe") {
        return None;
    }
    if path.is_absolute() {
        return path.is_file().then_some(path);
    }
    if path.components().count() != 1 {
        return None;
    }
    let mut dirs = std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|d| d.is_absolute())
        .collect::<Vec<_>>();
    if program.eq_ignore_ascii_case("code") || program.eq_ignore_ascii_case("code.exe") {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local).join("Programs\\Microsoft VS Code"));
        }
        if let Some(pf) = std::env::var_os("ProgramFiles") {
            dirs.push(PathBuf::from(pf).join("Microsoft VS Code"));
        }
    }
    for dir in dirs {
        let candidate = dir.join(&path);
        if candidate.is_file() {
            return Some(candidate);
        }
        if path.as_os_str().eq_ignore_ascii_case("code.exe")
            && dir.join("code.cmd").is_file()
            && let Some(parent) = dir.parent()
        {
            let code = parent.join("Code.exe");
            if code.is_file() {
                return Some(code);
            }
        }
    }
    None
}

// A registered folder or URL handler may be a COM shell extension. Its
// apartment must be initialized on the worker that calls ShellExecuteW.
fn with_shell_apartment<T>(run: impl FnOnce() -> T) -> Result<T, String> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: each successful initialization, including S_FALSE,
            // is balanced once on this same thread.
            unsafe { CoUninitialize() };
        }
    }

    let flags = COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE;
    // SAFETY: COM reserves the first argument and requires a null pointer.
    let status = unsafe { CoInitializeEx(null(), flags as u32) };
    if status < 0 {
        return Err(format!(
            "Windows couldn't initialize the shell (HRESULT 0x{status:08X})."
        ));
    }
    let _apartment = Apartment;
    Ok(run())
}

fn shell_open(target: &OsStr) -> Result<(), String> {
    // SAFETY: ShellExecute gets one NUL-terminated validated target and no command-line parameters.
    let result = with_shell_apartment(|| unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open"),
            wide(target).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    })?;
    if result as isize <= 32 {
        Err(format!(
            "Windows couldn't open this item (Shell error {}). Check your default application.",
            result as isize
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_worker_balances_nested_com_initialization() {
        use windows_sys::Win32::System::Com::{APTTYPE_MAINSTA, APTTYPE_STA, CoGetApartmentType};
        std::thread::spawn(|| {
            let check_sta = || {
                let mut kind = 0;
                let mut qualifier = 0;
                // SAFETY: both outputs are writable for the duration of the query.
                assert_eq!(
                    unsafe { CoGetApartmentType(&mut kind, &mut qualifier) },
                    S_OK
                );
                assert!(matches!(kind, APTTYPE_STA | APTTYPE_MAINSTA));
            };
            with_shell_apartment(|| {
                with_shell_apartment(check_sta).unwrap();
                check_sta();
            })
            .unwrap();
            // A fresh worker must be free to select a different threading
            // model once both shell calls have returned.
            // SAFETY: only this thread initializes and releases its apartment.
            unsafe {
                assert_eq!(CoInitializeEx(null(), 0), S_OK);
                CoUninitialize();
            }
        })
        .join()
        .unwrap();
    }

    #[test]
    fn shortcut_requires_a_single_key_and_nontrivial_modifiers() {
        assert_eq!(
            parse_shortcut("ctrl + Alt + space").unwrap(),
            Some((MOD_CONTROL | MOD_ALT, 32))
        );
        assert_eq!(parse_shortcut("").unwrap(), None);
        for bad in ["A", "Shift+Q", "Ctrl", "Alt+F1", "Ctrl+Ctrl+X", "Alt+X+Z"] {
            assert!(parse_shortcut(bad).is_err());
        }
    }
}
