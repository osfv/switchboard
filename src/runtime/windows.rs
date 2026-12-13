//! Windows owns the descendant set from process creation. Never recreate the
//! tree from parent PIDs when exiting, restarting or force-stopping a job.

use super::command::CommandLine;
use std::io;
use std::mem::{offset_of, size_of, size_of_val};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    ERROR_MORE_DATA, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

pub(super) fn new_job() -> io::Result<OwnedHandle> {
    // SAFETY: null arguments request an unnamed, non-inheritable job.
    let handle = unsafe { CreateJobObjectW(null(), null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful creation transfers a new kernel handle to the caller.
    let job = unsafe { OwnedHandle::from_raw_handle(handle) };
    set_cleanup(&job, true)?;
    Ok(job)
}

pub(super) fn set_cleanup(job: &OwnedHandle, enabled: bool) -> io::Result<()> {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    if enabled {
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    }
    // SAFETY: this is our private job and its sole limit. The class, structure
    // and size agree, and the OS copies the data during the call.
    check(unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of_val(&limits) as u32,
        )
    })
}

pub(super) fn terminate(job: &OwnedHandle) -> io::Result<()> {
    // SAFETY: our unnamed job cannot be redirected by a stale PID.
    check(unsafe { TerminateJobObject(job.as_raw_handle(), 1) })
}

pub(super) fn wait_for_wrapper(root: &OwnedHandle, delay: Duration) -> io::Result<()> {
    // SAFETY: this is our launcher's owned process handle. Return early if it
    // exits before the delay, since its workers may still need the signal.
    match unsafe { WaitForSingleObject(root.as_raw_handle(), delay.as_millis() as u32) } {
        WAIT_OBJECT_0 | WAIT_TIMEOUT => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

pub(super) fn pids(job: &OwnedHandle) -> io::Result<Vec<u32>> {
    // The Windows type ends in a flexible array of pointer-sized process IDs.
    const HEADER: usize =
        offset_of!(JOBOBJECT_BASIC_PROCESS_ID_LIST, ProcessIdList) / size_of::<usize>();
    let mut capacity = 16;
    while capacity <= 1 << 20 {
        let mut words = vec![0usize; HEADER + capacity];
        let raw = words.as_mut_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>();
        // SAFETY: words has pointer alignment, space for the header plus at
        // least one PID, and remains allocated until we finish reading it.
        let ok = unsafe {
            QueryInformationJobObject(
                job.as_raw_handle(),
                JobObjectBasicProcessIdList,
                raw.cast(),
                size_of_val(&words[..]) as u32,
                null_mut(),
            )
        };
        if ok == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_MORE_DATA as i32) {
                return Err(error);
            }
        } else {
            // SAFETY: a successful query initialized the header in words.
            let info = unsafe { &*raw };
            let count = info.NumberOfProcessIdsInList as usize;
            if count <= capacity && info.NumberOfAssignedProcesses as usize == count {
                return Ok(words[HEADER..HEADER + count]
                    .iter()
                    .map(|&pid| pid as u32)
                    .collect());
            }
        }
        capacity *= 2;
    }
    Err(io::Error::other("Too many processes in the project job"))
}

pub(super) fn exit_code(root: &OwnedHandle, job: &OwnedHandle) -> io::Result<Option<u32>> {
    // SAFETY: waiting for zero milliseconds on a live process handle does not
    // block. GetExitCodeProcess alone would mistake a real exit code 259 for STILL_ACTIVE.
    match unsafe { WaitForSingleObject(root.as_raw_handle(), 0) } {
        WAIT_TIMEOUT => return Ok(None),
        WAIT_OBJECT_0 => {}
        _ => return Err(io::Error::last_os_error()),
    }
    if !pids(job)?.is_empty() {
        return Ok(None);
    }
    let mut code = 0;
    // SAFETY: code is writable and root remains owned even after it exits.
    check(unsafe { GetExitCodeProcess(root.as_raw_handle(), &mut code) })?;
    Ok(Some(code))
}

fn check(result: i32) -> io::Result<()> {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

struct Attributes(Vec<usize>);

impl Attributes {
    fn new() -> io::Result<Self> {
        let mut bytes = 0;
        // SAFETY: Windows expects a failing size probe with a null list first.
        unsafe { InitializeProcThreadAttributeList(null_mut(), 2, 0, &mut bytes) };
        if bytes == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut storage = vec![0usize; bytes.div_ceil(size_of::<usize>())];
        // SAFETY: the aligned allocation is large enough for both attributes.
        check(unsafe {
            InitializeProcThreadAttributeList(storage.as_mut_ptr().cast(), 2, 0, &mut bytes)
        })?;
        Ok(Self(storage))
    }

    fn raw(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.0.as_mut_ptr().cast()
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: new() constructs Self only after successful initialization.
        unsafe { DeleteProcThreadAttributeList(self.raw()) };
    }
}

pub(super) fn spawn(
    job: Option<&OwnedHandle>,
    mut command: CommandLine,
    streams: [OwnedHandle; 3],
) -> io::Result<OwnedHandle> {
    let jobs = [job.map_or(null_mut(), AsRawHandle::as_raw_handle)];
    let console = if job.is_some() {
        // A launcher can disable Ctrl+C for its descendants. Even a fresh
        // console inherits that flag, so restore normal handling before
        // creating a managed project. The signal helper runs separately.
        // SAFETY: this changes only our process flag, without touching any
        // registered handler, existing project or the invoking terminal.
        check(unsafe { SetConsoleCtrlHandler(None, 0) })?;
        CREATE_NEW_CONSOLE
    } else {
        DETACHED_PROCESS
    };
    let handles = streams.each_ref().map(AsRawHandle::as_raw_handle);
    let mut attributes = Attributes::new()?;
    // SAFETY: both arrays and their owned handles outlive the attribute list.
    // Association at creation closes the orphan window between CreateProcess
    // and AssignProcessToJobObject, even if switchboard exits unexpectedly.
    unsafe {
        for (key, values) in [
            (PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs[..]),
            (PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &handles[..]),
        ] {
            if key == PROC_THREAD_ATTRIBUTE_JOB_LIST && job.is_none() {
                continue;
            }
            check(UpdateProcThreadAttribute(
                attributes.raw(),
                0,
                key as usize,
                values.as_ptr().cast(),
                size_of_val(values),
                null_mut(),
                null(),
            ))?;
        }
    }

    let startup = STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW {
            cb: size_of::<STARTUPINFOEXW>() as u32,
            dwFlags: STARTF_USESTDHANDLES | STARTF_USESHOWWINDOW | STARTF_FORCEOFFFEEDBACK,
            wShowWindow: SW_HIDE as u16,
            hStdInput: handles[0],
            hStdOutput: handles[1],
            hStdError: handles[2],
            ..Default::default()
        },
        lpAttributeList: attributes.raw(),
    };
    let mut info = PROCESS_INFORMATION::default();
    let env = if command.environment.is_empty() {
        null()
    } else {
        command.environment.as_ptr().cast()
    };
    // SAFETY: transfer only the three specified stdio endpoints. They are
    // private temporaries and close on both success and failure. Strings have
    // terminating NULs, the environment a double NUL, and command is writable.
    unsafe {
        for handle in handles {
            check(SetHandleInformation(
                handle,
                HANDLE_FLAG_INHERIT,
                HANDLE_FLAG_INHERIT,
            ))?;
        }
        check(CreateProcessW(
            command.image.as_ptr(),
            command.command.as_mut_ptr(),
            null(),
            null(),
            1,
            console | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT,
            env,
            command.cwd.as_ptr(),
            &startup.StartupInfo,
            &mut info,
        ))?;
        drop(OwnedHandle::from_raw_handle(info.hThread));
        Ok(OwnedHandle::from_raw_handle(info.hProcess))
    }
}
