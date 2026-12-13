//! Windows delivers Ctrl+C to an entire console, not an individual PID. Use
//! this same binary briefly, without a console of its own, so attaching doesn't
//! affect the app or a terminal that launched it. Only inherited kernel handles
//! identify a managed job. No process ID or command is accepted on the CLI.

use super::{command::CommandLine, windows};
use std::env;
use std::fs::File;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, PipeReader};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType};
use windows_sys::Win32::System::Console::*;
use windows_sys::Win32::System::JobObjects::IsProcessInJob;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;

const SIGNAL: &str = "--switchboard-console-signal";
const DRAIN: &str = "--switchboard-drain-output";
static EXECUTABLE: OnceLock<PathBuf> = OnceLock::new();

/// Test hosts do not implement helper dispatch themselves. They can provide
/// the actual switchboard binary once, before starting their first project.
pub fn set_helper_executable(path: PathBuf) -> Result<(), PathBuf> {
    EXECUTABLE.set(path)
}

/// Call at process entry, before opening windows or acquiring the instance lock.
pub fn run_helper() -> Option<i32> {
    let mut args = env::args_os().skip(1);
    let flag = args.next()?;
    if flag != SIGNAL && flag != DRAIN {
        return None;
    }
    if args.next().is_some() {
        return Some(1);
    }
    let result = if flag == SIGNAL {
        signal_console()
    } else {
        drain_output()
    };
    Some(i32::from(result.is_err()))
}

fn helper(mode: &str, streams: [OwnedHandle; 3]) -> io::Result<OwnedHandle> {
    let path = match EXECUTABLE.get() {
        Some(path) => path.clone(),
        None => env::current_exe()?,
    };
    // Restrict helper inheritance too. Otherwise a detached helper can keep
    // unrelated pipes of a terminal or parent process open after app exit.
    windows::spawn(None, CommandLine::helper(&path, mode)?, streams)
}

fn cancel_helper(process: &OwnedHandle) -> io::Result<()> {
    // SAFETY: this is the exact handle returned by our own helper spawn,
    // never a job member or a process looked up by PID.
    unsafe {
        if WaitForSingleObject(process.as_raw_handle(), 0) != WAIT_OBJECT_0
            && TerminateProcess(process.as_raw_handle(), 1) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

pub(super) fn request_stop(job: &OwnedHandle) -> io::Result<()> {
    let null = File::create("NUL")?;
    let sender = helper(
        SIGNAL,
        [job.try_clone()?, null.try_clone()?.into(), null.into()],
    )?;
    // SAFETY: this is our own child process handle and the wait is bounded.
    if unsafe { WaitForSingleObject(sender.as_raw_handle(), 3000) } != WAIT_OBJECT_0 {
        cancel_helper(&sender)?;
        return Err(io::Error::other("The Ctrl+C helper did not respond"));
    }
    let mut code = 0;
    // SAFETY: sender has exited but its handle is still live.
    if unsafe { GetExitCodeProcess(sender.as_raw_handle(), &mut code) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if code != 0 {
        return Err(io::Error::other(
            "No private console could be verified for this project",
        ));
    }
    Ok(())
}

fn inherited(stream: STD_HANDLE) -> io::Result<OwnedHandle> {
    // SAFETY: std handles are borrowed and AttachConsole may replace them. Only
    // own the duplicate, which the OS validates and returns on success.
    unsafe {
        let handle = GetStdHandle(stream);
        let mut copy = null_mut();
        let process = GetCurrentProcess();
        if handle.is_null()
            || handle == INVALID_HANDLE_VALUE
            || DuplicateHandle(
                process,
                handle,
                process,
                &mut copy,
                0,
                0,
                DUPLICATE_SAME_ACCESS,
            ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedHandle::from_raw_handle(copy))
    }
}

fn signal_console() -> io::Result<()> {
    let job = inherited(STD_INPUT_HANDLE)?;
    // CreateProcess can return before the child is attached to its new
    // console. A Stop sent during startup must not require a second click.
    let started = Instant::now();
    loop {
        let members = windows::pids(&job)?;
        if members.is_empty() || try_signal(&job, &members) {
            return Ok(());
        }
        if started.elapsed() >= Duration::from_millis(350) {
            return Err(io::Error::other("No verified private console"));
        }
        thread::sleep(Duration::from_millis(15));
    }
}

fn try_signal(job: &OwnedHandle, members: &[u32]) -> bool {
    for &pid in members {
        let Some(_target) = member(job, pid) else {
            continue;
        };
        // SAFETY: _target pins the PID until we have finished with its console.
        // We may only attach here, never detach from an existing caller console.
        if unsafe { AttachConsole(pid) } == 0 {
            continue;
        }
        if private_console(job) {
            // SAFETY: only the verified project and this helper share this
            // hidden console. Ignore our own event before sending it.
            unsafe {
                if SetConsoleCtrlHandler(None, 1) != 0
                    && GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0) != 0
                {
                    return true;
                }
            }
        }
        // SAFETY: this helper attached to this console immediately above.
        unsafe { FreeConsole() };
    }
    false
}

fn member(job: &OwnedHandle, pid: u32) -> Option<OwnedHandle> {
    // SAFETY: no process data is read. Hold a verified kernel handle across
    // AttachConsole so a PID recycled after the first snapshot cannot qualify.
    unsafe {
        let raw = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if raw.is_null() {
            return None;
        }
        let process = OwnedHandle::from_raw_handle(raw);
        let mut yes = 0;
        (IsProcessInJob(process.as_raw_handle(), job.as_raw_handle(), &mut yes) != 0 && yes != 0)
            .then_some(process)
    }
}

fn private_console(job: &OwnedHandle) -> bool {
    let mut peers = [0; 1024];
    // SAFETY: callers attach only in the helper. Reject a visible, empty,
    // oversized or mixed-ownership console without delivering any signal.
    let count = unsafe {
        let window = GetConsoleWindow();
        if !window.is_null() && IsWindowVisible(window) != 0 {
            return false;
        }
        GetConsoleProcessList(peers.as_mut_ptr(), peers.len() as u32) as usize
    };
    count > 1
        && count <= peers.len()
        && peers[..count]
            .iter()
            .all(|&pid| pid == std::process::id() || member(job, pid).is_some())
}

fn marker_name(profile: &Path, id: u64) -> Vec<u16> {
    // Namespace this by settings location. No arguments or environment
    // variables are exposed to the Windows object manager.
    let mut hash = DefaultHasher::new();
    profile.hash(&mut hash);
    format!("Local\\switchboard.detached.{:016x}.{id}\0", hash.finish())
        .encode_utf16()
        .collect()
}

pub(super) fn detached_running(profile: &Path, id: u64) -> io::Result<bool> {
    let name = marker_name(profile, id);
    // SAFETY: name is NUL terminated. This probe cannot signal the event.
    let event = unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr()) };
    if event.is_null() {
        let err = io::Error::last_os_error();
        return if err.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32) {
            Ok(false)
        } else {
            Err(err)
        };
    }
    // SAFETY: OpenEventW succeeded and transferred a new handle.
    drop(unsafe { OwnedHandle::from_raw_handle(event) });
    Ok(true)
}

pub(super) fn detach(
    job: &OwnedHandle,
    output: &PipeReader,
    error: &PipeReader,
    profile: &Path,
    id: u64,
) -> io::Result<()> {
    // The launcher normally owns and drains the pipes. Closing their last read
    // handle can crash a detached server on its next write. Hand the readers
    // to a discard-only helper, which exits at EOF on both streams.
    let name = marker_name(profile, id);
    // SAFETY: default security and a live, NUL-terminated name. Do not rely
    // on a previously created event to authorize a handoff.
    let event = unsafe { CreateEventW(null(), 1, 0, name.as_ptr()) };
    let status = io::Error::last_os_error();
    if event.is_null() {
        return Err(status);
    }
    // SAFETY: the successful call returned a new event owned by us.
    let ready = unsafe { OwnedHandle::from_raw_handle(event) };
    if status.raw_os_error() == Some(ERROR_ALREADY_EXISTS as i32) {
        return Err(io::Error::other(
            "A previous project session is still active",
        ));
    }
    let drainer = helper(
        DRAIN,
        [
            output.try_clone()?.into(),
            error.try_clone()?.into(),
            ready.try_clone()?,
        ],
    )?;
    if let Err(error) = handoff(job, &drainer, &ready) {
        cancel_helper(&drainer)?;
        return Err(error);
    }
    Ok(())
}

fn handoff(job: &OwnedHandle, drainer: &OwnedHandle, ready: &OwnedHandle) -> io::Result<()> {
    let wait = [ready.as_raw_handle(), drainer.as_raw_handle()];
    // SAFETY: both owned handles remain live until the wait returns.
    if unsafe { WaitForMultipleObjects(2, wait.as_ptr(), 0, 3000) } != WAIT_OBJECT_0 {
        return Err(io::Error::other("The background log reader did not start"));
    }
    windows::set_cleanup(job, false)
}

fn drain_output() -> io::Result<()> {
    let output = inherited(STD_INPUT_HANDLE)?;
    let error = inherited(STD_OUTPUT_HANDLE)?;
    let ready = inherited(STD_ERROR_HANDLE)?;
    // SAFETY: these are independent valid handles, verified as pipes before use.
    if unsafe {
        GetFileType(output.as_raw_handle()) != FILE_TYPE_PIPE
            || GetFileType(error.as_raw_handle()) != FILE_TYPE_PIPE
    } {
        return Err(io::Error::other("Expected project output pipes"));
    }
    let reader = thread::Builder::new()
        .name("discard-stderr".into())
        .spawn(move || io::copy(&mut File::from(error), &mut io::sink()))?;
    // SAFETY: signal only the privately inherited readiness event.
    if unsafe { SetEvent(ready.as_raw_handle()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let result = io::copy(&mut File::from(output), &mut io::sink());
    reader
        .join()
        .map_err(|_| io::Error::other("Log reader stopped unexpectedly"))??;
    result.map(|_| ())
}
