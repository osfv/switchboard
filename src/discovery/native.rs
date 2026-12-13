//! Windows process queries. Handles live for one inspection only. Failure to
//! read another user's metadata leaves the listener visible, with fewer details.

use std::ffi::OsString;
use std::io;
use std::mem::size_of;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::ptr::{self, null_mut};

use windows_sys::Win32::Foundation::{
    ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_FILES, FILETIME, HANDLE, INVALID_HANDLE_VALUE,
    WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::{
    CopySid, GetTokenInformation, SECURITY_MAX_SID_SIZE, TOKEN_QUERY, TOKEN_USER, TokenSessionId,
    TokenUser,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2,
};
use windows_sys::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows_sys::Win32::System::Threading::{
    ALL_PROCESSOR_GROUPS, GetActiveProcessorCount, GetCurrentProcess, GetProcessTimes,
    IsProcessCritical, OpenProcess, OpenProcessToken, PROCESS_QUERY_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, PROCESS_VM_READ,
    QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};

use super::{Process, ProcessKey, classify, listeners, metadata};

pub(super) struct Entry {
    pub pid: u32,
    pub parent: u32,
    pub image: String,
}

pub(super) fn entries() -> io::Result<Vec<Entry>> {
    // Recent Windows builds can avoid waking processors to collect thread
    // timings. Use the documented Tool Help API on older systems or failures.
    if let Some(rows) = metadata::basic_entries() {
        return Ok(rows);
    }

    // SAFETY: TH32CS_SNAPPROCESS requests only the system process list. A
    // successful snapshot handle is owned here and closed by OwnedHandle.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut rows = Vec::new();
    // SAFETY: the snapshot stays open and the initialized size matches the
    // writable entry passed to First and Next.
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
    while more != 0 {
        let name = entry
            .szExeFile
            .split(|&c| c == 0)
            .next()
            .unwrap_or_default();
        rows.push(Entry {
            pid: entry.th32ProcessID,
            parent: entry.th32ParentProcessID,
            image: String::from_utf16_lossy(name),
        });
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() != Some(ERROR_NO_MORE_FILES as i32) {
        return Err(error);
    }
    Ok(rows)
}

fn open(pid: u32, access: u32) -> io::Result<OwnedHandle> {
    // SAFETY: request a non-inheritable process handle. OpenProcess returns
    // NULL on failure and transfers ownership to the caller on success.
    let raw = unsafe { OpenProcess(access, 0, pid) };
    if raw.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
    }
}

fn ticks(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

pub(super) fn now() -> u64 {
    let mut value = FILETIME::default();
    // SAFETY: value is writable for exactly one FILETIME.
    unsafe { GetSystemTimePreciseAsFileTime(&mut value) };
    ticks(value)
}

pub(super) fn processors() -> u32 {
    // SAFETY: this documented group value queries the entire machine.
    unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }
}

fn times(process: HANDLE) -> Option<(u64, u64)> {
    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: all four output buffers are valid and distinct.
    let ok = unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) };
    (ok != 0).then(|| (ticks(created), ticks(kernel).saturating_add(ticks(user))))
}

fn memory(process: HANDLE) -> Option<u64> {
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
    let mut counters = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: size,
        ..Default::default()
    };
    // SAFETY: K32GetProcessMemoryInfo accepts the extended layout when cb
    // names its full size. Private working set avoids counting shared DLL pages
    // repeatedly when a project spawns workers.
    let ok = unsafe { K32GetProcessMemoryInfo(process, ptr::from_mut(&mut counters).cast(), size) };
    (ok != 0).then_some(counters.PrivateWorkingSetSize as u64)
}

fn image(process: HANDLE) -> Option<PathBuf> {
    let mut path = vec![0u16; 512];
    loop {
        let mut length = path.len() as u32;
        // SAFETY: length counts writable wide characters, not bytes.
        if unsafe { QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut length) } != 0 {
            return Some(OsString::from_wide(path.get(..length as usize)?).into());
        }
        if path.len() >= 32768
            || io::Error::last_os_error().raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER as i32)
        {
            return None;
        }
        path.resize(32768, 0);
    }
}

#[derive(PartialEq, Eq)]
pub(super) struct Owner {
    session: u32,
    sid: [u32; (SECURITY_MAX_SID_SIZE / 4) as usize],
}

impl Owner {
    pub fn current() -> Option<Self> {
        // SAFETY: the pseudo-handle is borrowed only for this call.
        Self::read(unsafe { GetCurrentProcess() })
    }

    fn read(process: HANDLE) -> Option<Self> {
        let mut raw = null_mut();
        // SAFETY: the access token handle is non-null and owned on success.
        if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut raw) } == 0 {
            return None;
        }
        let token = unsafe { OwnedHandle::from_raw_handle(raw) };
        #[repr(C)]
        struct UserBuffer {
            user: TOKEN_USER,
            tail: [u8; SECURITY_MAX_SID_SIZE as usize],
        }
        let mut data = UserBuffer {
            user: TOKEN_USER::default(),
            tail: [0; SECURITY_MAX_SID_SIZE as usize],
        };
        let mut owner = Self {
            session: 0,
            sid: [0; (SECURITY_MAX_SID_SIZE / 4) as usize],
        };
        let mut bytes = 0;
        // SAFETY: buffers match the requested token classes. Windows stores a
        // pointer into data, so copy the SID before that stack buffer moves.
        let ok = unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                ptr::from_mut(&mut data).cast(),
                size_of::<UserBuffer>() as u32,
                &mut bytes,
            ) != 0
                && CopySid(
                    SECURITY_MAX_SID_SIZE,
                    owner.sid.as_mut_ptr().cast(),
                    data.user.User.Sid,
                ) != 0
                && GetTokenInformation(
                    token.as_raw_handle(),
                    TokenSessionId,
                    ptr::from_mut(&mut owner.session).cast(),
                    size_of::<u32>() as u32,
                    &mut bytes,
                ) != 0
        };
        ok.then_some(owner)
    }
}

fn noncritical(process: HANDLE) -> bool {
    let mut critical = 1;
    // SAFETY: initialized output, validated handle with query access. A query
    // failure must not be interpreted as permission to terminate a process.
    unsafe { IsProcessCritical(process, &mut critical) != 0 && critical == 0 }
}

pub(super) fn inspect(entry: Entry, owner: Option<&Owner>, started: u64) -> Process {
    let mut summary = Process::from_entry(entry);
    let pid = summary.key.pid;
    let Ok(handle) = open(pid, PROCESS_QUERY_LIMITED_INFORMATION) else {
        return summary;
    };
    let raw = handle.as_raw_handle();
    let Some((created, cpu)) = times(raw) else {
        return summary;
    };
    if created == 0 || created > started {
        summary.exe.clear();
        return summary;
    }
    summary.key.created = created;
    summary.ticks = Some(cpu);
    summary.memory = memory(raw);
    let Some(exe) = image(raw) else {
        return summary;
    };
    summary.exe = exe;
    let runtime = classify::by_path(&summary.exe);
    if !runtime.known() || owner.is_none() || Owner::read(raw).as_ref() != owner {
        return summary;
    }
    summary.runtime = runtime;
    // Only read metadata from recognized development tools in our login
    // session. The user may still see a listener when that access is denied.
    if let Ok(details) = open(pid, PROCESS_QUERY_INFORMATION | PROCESS_VM_READ)
        && times(details.as_raw_handle()).is_some_and(|(start, _)| start == created)
    {
        let (directory, runtime) = metadata::parameters(details.as_raw_handle(), runtime);
        summary.directory = directory;
        summary.runtime = runtime;
        summary.force_allowed = runtime.stoppable && noncritical(raw);
    }
    summary
}

/// Called only after explicit user confirmation. Check the original creation
/// time, current listener, user, session and runtime on the exact handle used
/// to stop one process. Never send a console signal or follow a parent PID.
pub fn force_stop_external(key: ProcessKey) -> Result<(), String> {
    let denied = "This process cannot be safely stopped here. Use its original terminal.";
    let changed = "The original listener has gone away. Refresh and check its owner again.";
    if key.pid <= 4 || key.pid == std::process::id() || key.created == 0 {
        return Err(denied.into());
    }
    let handle = open(
        key.pid,
        PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
    )
    .map_err(|error| format!("Cannot open PID {}. {error}", key.pid))?;
    let raw = handle.as_raw_handle();
    if times(raw).is_none_or(|(created, _)| created != key.created) {
        return Err(changed.into());
    }
    let owner = Owner::current().ok_or(denied)?;
    if Owner::read(raw).as_ref() != Some(&owner) || !noncritical(raw) {
        return Err(denied.into());
    }
    let base = classify::by_path(&image(raw).ok_or(denied)?);
    if !base.known() || !metadata::parameters(raw, base).1.stoppable {
        return Err(denied.into());
    }
    if !listeners()?.iter().any(|ep| ep.pid == key.pid) {
        return Err(changed.into());
    }
    // SAFETY: the handle remains open throughout validation and termination.
    // Synchronize on the same handle since TerminateProcess is asynchronous.
    if unsafe { TerminateProcess(raw, 1) } == 0 {
        return Err(format!(
            "Windows could not stop PID {}. {}",
            key.pid,
            io::Error::last_os_error()
        ));
    }
    match unsafe { WaitForSingleObject(raw, 2000) } {
        WAIT_OBJECT_0 => Ok(()),
        WAIT_TIMEOUT => {
            Err("Windows is still stopping the process. Refresh to check its status.".into())
        }
        _ => Err(format!(
            "Could not confirm process exit. {}",
            io::Error::last_os_error()
        )),
    }
}
