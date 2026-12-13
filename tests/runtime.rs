//! Windows integration tests. A second invocation of this test binary is the
//! console application, so the suite needs no installed development runtimes.

mod support;

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{self, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use support::Folder;
use switchboard::runtime::{Job, LaunchSpec, LogBuffer, Stream, set_helper_executable};
use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
use windows_sys::Win32::System::Console::{CTRL_C_EVENT, SetConsoleCtrlHandler};
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, OpenProcess, PROCESS_SYNCHRONIZE,
    WaitForSingleObject,
};

const MODE: &str = "SWITCHBOARD_RUNTIME_TEST_MODE";
const FIXTURE: [&str; 3] = ["--exact", "console_lifecycle", "--nocapture"];
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn ctrl_handler(event: u32) -> i32 {
    if event == CTRL_C_EVENT {
        INTERRUPTED.store(true, Ordering::Release);
        1
    } else {
        0
    }
}

fn folder() -> Folder {
    let project = Folder::new();
    project.write("fixture", "");
    project
}

fn spec(cwd: &Path, mode: &str) -> LaunchSpec {
    LaunchSpec {
        program: env::current_exe().unwrap().to_str().unwrap().to_owned(),
        args: FIXTURE.iter().map(|arg| arg.to_string()).collect(),
        cwd: cwd.to_owned(),
        env: BTreeMap::from([(MODE.to_owned(), mode.to_owned())]),
    }
}

fn launch(cwd: &Path, mode: &str, logs: &LogBuffer) -> Job {
    let _ = set_helper_executable(env!("CARGO_BIN_EXE_switchboard").into());
    Job::launch(&spec(cwd, mode), logs.clone()).unwrap()
}

fn wait_until(what: &str, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(
            start.elapsed() < Duration::from_secs(12),
            "Timed out waiting for {what}"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn ready(logs: &LogBuffer) -> bool {
    logs.shared_snapshot()
        .iter()
        .any(|entry| entry.text.contains("listening"))
}

fn run_fixture(mode: &str) -> ! {
    assert!(Path::new("fixture").is_file());
    // Even a broken test cannot leave a detached fixture waiting indefinitely.
    thread::spawn(|| {
        thread::sleep(Duration::from_secs(20));
        process::exit(99);
    });
    match mode {
        "bootstrap" if !Path::new("prepared").exists() => {
            fs::write("prepared", "").unwrap();
            thread::sleep(Duration::from_millis(100));
        }
        "server" | "bootstrap" => {
            // SAFETY: this runs inside the fixture's private child process.
            unsafe { assert_ne!(SetConsoleCtrlHandler(Some(ctrl_handler), 1), 0) };
            println!("\x1b[32mlistening\x1b[0m");
            eprintln!("diagnostic");
            wait_until("console Ctrl+C", || INTERRUPTED.load(Ordering::Acquire));
            fs::write("ctrl", "handled").unwrap();
        }
        "launcher" => {
            fs::write("launcher", process::id().to_string()).unwrap();
            let mut worker = Command::new(env::current_exe().unwrap())
                .args(FIXTURE)
                .env(MODE, "server")
                .spawn()
                .unwrap();
            thread::sleep(Duration::from_millis(400));
            assert!(worker.try_wait().unwrap().is_none());
            process::exit(17);
        }
        "flood" => {
            let mut out = io::BufWriter::new(io::stdout().lock());
            for i in 0..100_000 {
                writeln!(out, "\x1b[34mline {i}\x1b[0m").unwrap();
            }
            out.flush().unwrap();
            process::exit(259);
        }
        "detach-host" => {
            let logs = LogBuffer::new(50);
            let mut worker = launch(&env::current_dir().unwrap(), "writer", &logs);
            wait_until("detached worker startup", || ready(&logs));
            worker.detach(&env::current_dir().unwrap(), 1).unwrap();
            assert!(worker.force_stop().is_err());
        }
        "writer" => {
            println!("listening");
            wait_until("host exit", || Path::new("write").exists());
            let bytes = vec![b'x'; 1024 * 1024];
            io::stdout().write_all(&bytes).unwrap();
            io::stderr().write_all(&bytes).unwrap();
            fs::write("drained", "done").unwrap();
        }
        _ => panic!("Unknown test fixture mode"),
    }
    process::exit(0)
}

#[test]
fn console_lifecycle() {
    if let Ok(mode) = env::var(MODE) {
        run_fixture(&mode);
    }
    let project = folder();
    let other = folder();
    let logs = LogBuffer::new(100);
    let sibling_logs = LogBuffer::new(100);
    let mut job = launch(project.path(), "server", &logs);
    let mut sibling = launch(other.path(), "server", &sibling_logs);
    wait_until("both private console servers", || {
        ready(&logs) && ready(&sibling_logs)
    });
    job.request_stop().unwrap();
    wait_until("Ctrl+C handler", || job.exit_code().unwrap() == Some(0));
    assert!(project.path().join("ctrl").exists());
    assert!(
        logs.snapshot()
            .iter()
            .any(|line| { line.stream == Stream::Stderr && line.text.contains("diagnostic") })
    );
    assert_eq!(sibling.exit_code().unwrap(), None);
    assert!(!other.path().join("ctrl").exists());
    sibling.force_stop().unwrap();
    wait_until("force stop", || sibling.exit_code().unwrap().is_some());
}

#[test]
fn graceful_stop_from_a_launcher_that_ignores_ctrl_c() {
    // A group root starts with Ctrl+C disabled. Run the entire lifecycle
    // in that host so other tests never inherit a modified console flag.
    let result = Command::new(env::current_exe().unwrap())
        .args(FIXTURE)
        .creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}

#[test]
fn job_survives_launcher_exit_until_the_last_worker_stops() {
    let project = folder();
    let logs = LogBuffer::new(100);
    let mut job = launch(project.path(), "launcher", &logs);
    wait_until("worker", || ready(&logs));
    // Windows may also attach a private conhost.exe to the job.
    let launcher = fs::read_to_string(project.path().join("launcher"))
        .unwrap()
        .parse::<u32>()
        .unwrap();
    wait_until("launcher exit", || !job.pids().unwrap().contains(&launcher));
    assert_eq!(job.exit_code().unwrap(), None);
    job.request_stop().unwrap();
    wait_until("worker exit", || job.exit_code().unwrap() == Some(17));
    assert!(project.path().join("ctrl").exists());
}

#[test]
fn dropping_job_closes_a_running_project() {
    let project = folder();
    let logs = LogBuffer::new(100);
    let job = launch(project.path(), "server", &logs);
    wait_until("server startup", || ready(&logs));
    let pid = job.pids().unwrap()[0];
    // SAFETY: wait-only handle to the test process. No PID-based termination.
    let server = unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        assert!(!handle.is_null());
        OwnedHandle::from_raw_handle(handle)
    };
    drop(job);
    // SAFETY: server is still owned and the wait has a strict limit.
    assert_eq!(
        unsafe { WaitForSingleObject(server.as_raw_handle(), 3000) },
        WAIT_OBJECT_0
    );
}

#[test]
fn immediate_stop_waits_for_a_private_console_or_clean_exit() {
    let project = folder();
    for _ in 0..4 {
        let mut job = launch(project.path(), "server", &LogBuffer::new(10));
        job.request_stop().unwrap();
        wait_until("immediate stop", || job.exit_code().unwrap().is_some());
        // A queued request may arrive after a short-lived process has exited.
        job.request_stop().unwrap();
    }
}

#[test]
fn detached_server_can_write_both_streams_after_host_exit() {
    let project = folder();
    let host = Command::new(env::current_exe().unwrap())
        .creation_flags(CREATE_NO_WINDOW)
        .current_dir(project.path())
        .args(FIXTURE)
        .env(MODE, "detach-host")
        .output()
        .unwrap();
    assert!(
        host.status.success(),
        "{}",
        String::from_utf8_lossy(&host.stderr)
    );
    project.write("write", "go");
    wait_until("stdout and stderr after detach", || {
        project.path().join("drained").exists()
    });
}

#[test]
fn output_is_bounded_and_exit_code_259_is_not_still_active() {
    let project = folder();
    let logs = LogBuffer::new(37);
    let mut job = launch(project.path(), "flood", &logs);
    wait_until("high-volume process exit", || {
        job.exit_code().unwrap() == Some(259)
    });
    wait_until("last line", || {
        logs.shared_snapshot()
            .last()
            .is_some_and(|line| line.text == "line 99999")
    });
    let lines = logs.snapshot();
    assert_eq!(lines.len(), 37);
    assert!(lines.iter().all(|line| !line.text.contains('\x1b')));
}

#[test]
fn explicit_batch_command_handles_spaces_and_blocks_chaining() {
    let project = folder();
    let logs = LogBuffer::new(100);
    let mut recipe = spec(project.path(), "batch");
    recipe.program = r".\start script.cmd".into();
    recipe.args = vec!["hello world".into()];
    assert!(Job::launch(&recipe, logs.clone()).is_err());
    project.write("start script.cmd", "@echo %~1\r\n@exit /b 13\r\n");
    let mut job = Job::launch(&recipe, logs.clone()).unwrap();
    wait_until("batch exit", || job.exit_code().unwrap() == Some(13));
    wait_until("batch output", || {
        logs.snapshot()
            .iter()
            .any(|line| line.text == "hello world")
    });
    recipe.args = vec!["dev & echo unexpected".into()];
    assert!(Job::launch(&recipe, logs).is_err());
}

#[test]
fn early_stop_reaches_the_server_after_a_batch_bootstrap_step() {
    let project = folder();
    let _ = set_helper_executable(env!("CARGO_BIN_EXE_switchboard").into());
    let mut recipe = spec(project.path(), "bootstrap");
    recipe
        .env
        .insert("RUNTIME_TEST_BINARY".into(), recipe.program);
    recipe.program = r".\bootstrap.cmd".into();
    recipe.args.clear();
    project.write(
        "bootstrap.cmd",
        format!("@\"%RUNTIME_TEST_BINARY%\" {}\r\n", FIXTURE.join(" ")).repeat(2),
    );
    let mut job = Job::launch(&recipe, LogBuffer::new(30)).unwrap();
    job.request_stop().unwrap();
    wait_until("batch shutdown", || job.exit_code().unwrap().is_some());
    assert!(project.path().join("ctrl").exists());
}
