//! Real loopback listeners in an isolated project. Both programs close their
//! sockets on stdin EOF so even a failed assertion does not leave a server.

mod support;

use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use support::Folder;
use switchboard::discovery::{Scanner, force_stop_external};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, GetCurrentProcess, GetProcessHandleCount,
};

const NODE: &str = r#"
const { spawn } = require('node:child_process');
const net = require('node:net');
process.stdin.resume();
setTimeout(() => process.exit(1), 20000).unref();
if (process.argv[2] === 'child') {
    const listeners = [net.createServer(), net.createServer()];
    let ready = 0;
    for (const socket of listeners) {
        socket.listen(0, '127.0.0.1', () => {
            if (++ready === listeners.length) {
                console.log(process.pid, ...listeners.map(s => s.address().port));
            }
        });
    }
    process.stdin.on('end', () => listeners.forEach(s => s.close()));
} else {
    const child = spawn(process.execPath, ['server.js', 'child', '--token', 'PRIVATE'], {
        stdio: ['pipe', 'pipe', 'inherit'], windowsHide: true
    });
    child.stdout.pipe(process.stdout);
    process.stdin.on('end', () => child.stdin.end());
}
"#;

const PYTHON: &str = r#"
import os, socket, sys
with socket.socket() as listener:
    listener.bind(('127.0.0.1', 0))
    listener.listen()
    print(os.getpid(), listener.getsockname()[1], flush=True)
    sys.stdin.buffer.read(1)
"#;

fn start(directory: &Path, executable: &str, args: &[&str]) -> (Child, Vec<u32>) {
    let mut child = Command::new(executable)
        .args(args)
        .env_remove("NODE_OPTIONS")
        .current_dir(directory)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let values = line
        .split_whitespace()
        .map(|n| n.parse().unwrap())
        .collect();
    (child, values)
}

#[test]
#[ignore = "requires Node.js and Python on PATH"]
fn external_listener_identity_and_child_discovery() {
    let project = Folder::new();
    project.write("server.js", NODE);
    project.write("app.py", PYTHON);
    let directory = project.path();
    let (mut node, child) = start(directory, "node.exe", &["server.js"]);
    let (mut python, py) = start(
        directory,
        "python.exe",
        &["-I", "-S", "app.py", "--token", "PRIVATE"],
    );
    assert_eq!(child.len(), 3);
    assert_eq!(py.len(), 2);
    let mut scanner = Scanner::default();
    let start = Instant::now();
    let first = scanner.scan(&[], false).unwrap();
    let servers = first
        .external
        .iter()
        .filter(|s| s.key.pid == child[0] || s.key.pid == py[0]);
    assert_eq!(servers.count(), 2);
    eprintln!("Initial Windows scan took {:?}", start.elapsed());
    std::thread::sleep(Duration::from_millis(150));
    let report = scanner.scan(&[], true).unwrap();
    for (program, runtime) in [(&child, "Node.js"), (&py, "Python")] {
        let server = report
            .external
            .iter()
            .find(|s| s.key.pid == program[0])
            .unwrap();
        assert!(server.is_dev);
        assert_ne!(server.key.created, 0);
        assert_eq!(server.directory.as_deref(), Some(directory));
        assert_eq!(server.runtime, runtime);
        assert_eq!(server.owner_exe(program[0]), Some(server.exe.as_path()));
        assert_eq!(server.owner_command(program[0]), server.command.as_deref());
        assert_eq!(server.endpoints.len(), program.len() - 1);
        assert_eq!(
            server.name,
            directory.file_name().unwrap().to_string_lossy()
        );
        assert!(server.memory.is_some_and(|bytes| bytes > 0));
        assert!(server.cpu.is_some_and(|cpu| (0.0..=100.0).contains(&cpu)));
        assert!(server.uptime.is_some());
        assert!(!server.command.as_ref().unwrap().contains("PRIVATE"));
        assert!(server.can_force_stop());
        for &port in &program[1..] {
            assert!(
                server
                    .endpoints
                    .iter()
                    .any(|ep| ep.port as u32 == port && ep.pid == program[0])
            );
        }
        if runtime == "Node.js" {
            assert!(server.pids.contains(&node.id()));
        }
        let mut stale = server.key;
        stale.created += 1;
        assert!(force_stop_external(stale).is_err());
    }
    // Simulate one membership list using the two real listeners. This checks
    // port attribution across runtimes without changing either process's job.
    let grouped = scanner.scan(&[(1, vec![child[0], py[0]])], false).unwrap();
    let project = &grouped.managed[&1];
    assert_eq!(project.endpoints.len(), 3);
    for pid in [child[0], py[0]] {
        let actual = report.external.iter().find(|s| s.key.pid == pid).unwrap();
        assert_eq!(project.owner_exe(pid), Some(actual.exe.as_path()));
        assert_eq!(project.owner_command(pid), actual.command.as_deref());
        assert_eq!(project.owner_runtime(pid), Some(actual.runtime.as_str()));
        assert!(!grouped.external.iter().any(|s| s.pids.contains(&pid)));
    }
    assert!(!project.can_force_stop());
    // Measure the scanner in isolation. No threshold depends on the speed of
    // the machine, but repeatedly refreshing must not leak process handles.
    let before = handle_count();
    let mut scans = [Duration::ZERO; 100];
    for elapsed in &mut scans {
        let start = Instant::now();
        let result = scanner.scan(&[], false).unwrap();
        *elapsed = start.elapsed();
        assert!(
            result
                .external
                .iter()
                .any(|server| server.key.pid == child[0])
        );
    }
    let after = handle_count();
    scans.sort_unstable();
    eprintln!(
        "100 Windows scans, median {:?}, p95 {:?}, handles {before} -> {after}",
        (scans[49] + scans[50]) / 2,
        scans[94]
    );
    assert!(
        after <= before + 2,
        "Handle count increased from {before} to {after}"
    );
    // Drop both stdin writers to ask only these fixtures to exit naturally.
    assert!(node.wait().unwrap().success());
    assert!(python.wait().unwrap().success());
    let after = scanner.scan(&[], true).unwrap();
    assert!(
        !after
            .external
            .iter()
            .any(|s| s.key.pid == child[0] || s.key.pid == py[0])
    );
}

fn handle_count() -> u32 {
    let mut count = 0;
    // SAFETY: this reads the test process and writes one initialized DWORD.
    assert_ne!(
        unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) },
        0
    );
    count
}

#[test]
#[ignore = "force-stops only a direct, temporary Node.js test child"]
fn force_stop_is_limited_to_the_exact_external_test_listener() {
    let project = Folder::new();
    project.write("server.js", NODE);
    let spawn = || start(project.path(), "node.exe", &["server.js", "child"]);
    let (mut child, advertised) = spawn();
    let (mut other, _) = spawn();
    let snapshot = Scanner::default().scan(&[], false).unwrap();
    let target = snapshot
        .external
        .iter()
        .find(|s| s.key.pid == child.id())
        .unwrap();

    // Keep an open handle from spawn and prove PID, directory, ports and
    // liveness all agree before allowing the positive termination case.
    assert_eq!(advertised[0], child.id());
    assert_eq!(target.directory.as_deref(), Some(project.path()));
    assert!(target.can_force_stop());
    assert_eq!(target.endpoints.len(), 2);
    assert!(
        target
            .endpoints
            .iter()
            .all(|e| advertised[1..].contains(&u32::from(e.port)))
    );
    assert!(child.try_wait().unwrap().is_none());
    force_stop_external(target.key).unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(1));
    assert!(force_stop_external(target.key).is_err());
    assert!(other.try_wait().unwrap().is_none());
    assert!(other.wait().unwrap().success());
}
