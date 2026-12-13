//! Best-effort native process parameters. Keep the optional Windows internal
//! layout here so discovery works even when Windows denies or changes it.

use std::ffi::{CStr, c_void};
use std::mem::{offset_of, size_of};
use std::path::{Component, PathBuf, Prefix};
use std::ptr::{self, null_mut};
use std::sync::OnceLock;

use windows_sys::Wdk::System::Threading::{PROCESSINFOCLASS, ProcessBasicInformation};
use windows_sys::Win32::Foundation::{
    FARPROC, HANDLE, NTSTATUS, STATUS_INFO_LENGTH_MISMATCH, UNICODE_STRING,
};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Threading::{
    IsWow64Process2, PEB, PROCESS_BASIC_INFORMATION, RTL_USER_PROCESS_PARAMETERS,
};
use windows_sys::core::w;

use super::{classify, native::Entry};

type Export = unsafe extern "system" fn() -> isize;
type QueryProcess =
    unsafe extern "system" fn(HANDLE, PROCESSINFOCLASS, *mut c_void, u32, *mut u32) -> NTSTATUS;
type QuerySystem = unsafe extern "system" fn(i32, *mut c_void, u32, *mut u32) -> NTSTATUS;

fn ntdll(name: &CStr) -> FARPROC {
    // SAFETY: both names are NUL-terminated. ntdll is already resident and
    // stays loaded for the life of this process. Never search the file system.
    unsafe {
        let library = GetModuleHandleW(w!("ntdll.dll"));
        if library.is_null() {
            return None;
        }
        GetProcAddress(library, name.as_ptr().cast())
    }
}

fn query_process() -> Option<QueryProcess> {
    static QUERY: OnceLock<Option<QueryProcess>> = OnceLock::new();
    *QUERY.get_or_init(|| {
        let function = ntdll(c"NtQueryInformationProcess")?;
        // SAFETY: QueryProcess matches the WDK ABI for this export.
        Some(unsafe { std::mem::transmute::<Export, QueryProcess>(function) })
    })
}

/// SystemBasicProcessInformation is available from Windows 11 build 26100.4770.
/// The class and layout are documented under NtQuerySystemInformation but
/// aren't present in the windows-sys bindings used by this project.
pub(super) fn basic_entries() -> Option<Vec<Entry>> {
    const SYSTEM_BASIC_PROCESS_INFORMATION: i32 = 252;
    let function = ntdll(c"NtQuerySystemInformation")?;
    // SAFETY: QuerySystem matches the WDK ABI for this export.
    let query = unsafe { std::mem::transmute::<Export, QuerySystem>(function) };
    let mut buffer = vec![0u64; 8192];
    for _ in 0..4 {
        let mut bytes = 0;
        let capacity = size_of_val(buffer.as_slice()) as u32;
        // SAFETY: the buffer is 64-bit aligned and capacity counts bytes.
        let status = unsafe {
            query(
                SYSTEM_BASIC_PROCESS_INFORMATION,
                buffer.as_mut_ptr().cast(),
                capacity,
                &mut bytes,
            )
        };
        if status == STATUS_INFO_LENGTH_MISMATCH && bytes > capacity && bytes < 8 * 1024 * 1024 {
            buffer.resize((bytes as usize).div_ceil(8) + 256, 0);
            continue;
        }
        if status != 0 || bytes > capacity {
            return None;
        }
        // SAFETY: the entire allocation is initialized. Never expose more
        // bytes to the parser than the API reported as valid.
        let data = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast(), bytes as usize) };
        return parse_entries(data);
    }
    None
}

fn parse_entries(data: &[u8]) -> Option<Vec<Entry>> {
    #[repr(C)]
    struct Row {
        next: u32,
        pid: usize,
        parent: usize,
        sequence: u64,
        image: UNICODE_STRING,
    }
    let mut entries = Vec::new();
    let mut offset = 0usize;
    loop {
        let header = data.get(offset..offset.checked_add(size_of::<Row>())?)?;
        // SAFETY: the checked header has exactly the required length. Row
        // contains integers and a raw pointer which is never dereferenced.
        let row = unsafe { header.as_ptr().cast::<Row>().read_unaligned() };
        let image = if row.image.Length == 0 {
            String::new()
        } else {
            let start = row.image.Buffer.addr().checked_sub(data.as_ptr().addr())?;
            let end = start.checked_add(row.image.Length as usize)?;
            // SAFETY: any two bytes form a valid u16. Reject a misaligned
            // pointer or odd length rather than accepting a truncated name.
            let (prefix, name, suffix) = unsafe { data.get(start..end)?.align_to::<u16>() };
            if !prefix.is_empty()
                || !suffix.is_empty()
                || row.image.Length > row.image.MaximumLength
            {
                return None;
            }
            String::from_utf16_lossy(name)
        };
        entries.push(Entry {
            pid: u32::try_from(row.pid).ok()?,
            parent: u32::try_from(row.parent).ok()?,
            image,
        });
        if row.next == 0 {
            return Some(entries);
        }
        if (row.next as usize) < size_of::<Row>() {
            return None;
        }
        offset = offset.checked_add(row.next as usize)?;
    }
}

/// Read only the current directory and command descriptors of a compatible
/// process. The PEB is an internal Windows layout. It is never required to
/// enumerate ports and a missing field disables features that depend on it.
pub(super) fn parameters(
    process: HANDLE,
    base: classify::Runtime,
) -> (Option<PathBuf>, classify::Runtime) {
    let Some(params) = parameter_address(process) else {
        return (None, base);
    };
    // In the native RTL_USER_PROCESS_PARAMETERS layout, CurrentDirectory follows
    // the console handle, padded console flags, and three standard handles.
    // The public SDK omits these names and groups them under Reserved2.
    let cwd = offset_of!(RTL_USER_PROCESS_PARAMETERS, Reserved2) + 5 * size_of::<usize>();
    let directory =
        read_text(process, params, cwd).and_then(|path| local_directory(PathBuf::from(path)));
    if base.path_hint {
        return (directory, base);
    }
    let command = read_text(
        process,
        params,
        offset_of!(RTL_USER_PROCESS_PARAMETERS, CommandLine),
    );
    let runtime = command
        .as_deref()
        .map_or(base, |text| classify::refine(base, text));
    (directory, runtime)
}

fn local_directory(path: PathBuf) -> Option<PathBuf> {
    // Remote process metadata is untrusted. Never turn a network or device path
    // into an Explorer/editor action, or follow it to look for project files.
    let mut parts = path.components();
    if !matches!(parts.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        || parts.next() != Some(Component::RootDir)
        || !parts.all(|part| matches!(part, Component::Normal(_)))
        || path.to_string_lossy().chars().skip(2).any(|c| {
            c.is_control()
                || matches!(c, ':' | '"' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return None;
    }
    Some(path)
}

fn parameter_address(process: HANDLE) -> Option<usize> {
    let query = query_process()?;
    let mut machine = 0;
    let mut info = PROCESS_BASIC_INFORMATION::default();
    let mut returned = 0;
    // SAFETY: use the native pointer layout only. The output structure is
    // sized for ProcessBasicInformation. No remote pointer is dereferenced.
    let compatible = unsafe {
        IsWow64Process2(process, &mut machine, null_mut()) != 0
            && machine == 0
            && query(
                process,
                ProcessBasicInformation,
                ptr::from_mut(&mut info).cast(),
                size_of::<PROCESS_BASIC_INFORMATION>() as u32,
                &mut returned,
            ) == 0
    };
    if !compatible
        || info.PebBaseAddress.is_null()
        || returned as usize != size_of::<PROCESS_BASIC_INFORMATION>()
    {
        return None;
    }
    let slot = info
        .PebBaseAddress
        .addr()
        .checked_add(offset_of!(PEB, ProcessParameters))?;
    let mut address = 0usize;
    // SAFETY: the destination is one writable pointer-sized integer.
    unsafe {
        read(
            process,
            slot,
            ptr::from_mut(&mut address).cast(),
            size_of::<usize>(),
        )
    }
    .then_some(address)
    .filter(|&value| value != 0)
}

fn read_text(process: HANDLE, params: usize, offset: usize) -> Option<String> {
    let mut descriptor = UNICODE_STRING::default();
    // SAFETY: the descriptor contains only integers and an opaque pointer.
    // Its bytes are copied into a writable, aligned local structure.
    let ok = unsafe {
        read(
            process,
            params.checked_add(offset)?,
            ptr::from_mut(&mut descriptor).cast(),
            size_of::<UNICODE_STRING>(),
        )
    };
    let length = descriptor.Length as usize;
    if !ok
        || length == 0
        || !length.is_multiple_of(2)
        || descriptor.Length > descriptor.MaximumLength
        || descriptor.Buffer.is_null()
    {
        return None;
    }
    let mut text = vec![0u16; length / 2];
    // SAFETY: the length was checked for evenness and is bounded by u16::MAX.
    // Windows checks the remote address and the read must complete in full.
    if !unsafe {
        read(
            process,
            descriptor.Buffer.addr(),
            text.as_mut_ptr().cast(),
            length,
        )
    } {
        return None;
    }
    String::from_utf16(&text).ok()
}

/// SAFETY: destination must be writable for length bytes and tolerate arbitrary
/// bit patterns. The OS validates the source address in the remote process.
unsafe fn read(process: HANDLE, address: usize, destination: *mut c_void, length: usize) -> bool {
    let mut copied = 0;
    // SAFETY: the caller provides a correctly sized local destination.
    unsafe {
        ReadProcessMemory(process, address as _, destination, length, &mut copied) != 0
            && copied == length
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_actions_require_an_unambiguous_drive_path() {
        assert!(local_directory(r"C:\dev spaces\árvíz\日本語\".into()).is_some());
        for path in [
            r"\\server\share",
            r"\\?\C:\dev",
            r"\\.\pipe\name",
            r"relative",
            r"C:relative",
            r"C:\folder\..\Windows",
            r"C:\folder:stream",
            "C:\\folder\nmore",
            "C:\\dev\u{202e}name",
        ] {
            assert!(local_directory(path.into()).is_none(), "{path:?}");
        }
    }

    #[test]
    fn reject_truncated_and_invalid_system_process_records() {
        assert!(parse_entries(&[]).is_none());
        let mut data = [0; 64];
        for offset in [1u32, 63, u32::MAX] {
            data[..4].copy_from_slice(&offset.to_ne_bytes());
            assert!(parse_entries(&data).is_none());
        }
    }
}
