//! Exercise the real manager, job objects, DPAPI, console helper and Windows
//! socket table. The test binary doubles as an ephemeral loopback server.

mod support;

use std::env;
use std::fs;
use std::io::Write;
use std::net::TcpListener;
use std::path::Path;
use std::process;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use support::Folder;
use switchboard::config::{Config, ExitPolicy, Project, Workspace};
use switchboard::engine::{self, Command, Event, Notice, Operation, Phase, Report, Target};
use switchboard::runtime::{Job, Stream, set_helper_executable};
use windows_sys::Win32::System::Console::{CTRL_C_EVENT, SetConsoleCtrlHandler};

const MODE: &str = "SWITCHBOARD_ENGINE_TEST_SERVER";
const WORKSPACE: Target = Target::Workspace(7);
const TIMEOUT: Duration = Duration::from_secs(12);
static STOP: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn on_signal(event: u32) -> i32 {
    if event == CTRL_C_EVENT {
        STOP.store(true, Ordering::Release);
        1
    } else {
        0
    }
}

fn serve(mode: &str) -> ! {
    assert!(Path::new("fixture").is_file());
    // SAFETY: Installed only in a managed child with its own console. The
    // handler writes one atomic flag and stays registered until process exit.
    unsafe { assert_ne!(SetConsoleCtrlHandler(Some(on_signal), 1), 0) };
    let mut starts = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("starts")
        .unwrap();
    writeln!(starts, "{}", process::id()).unwrap();
    drop(starts);
    let _a = TcpListener::bind("127.0.0.1:0").unwrap();
    let _b = TcpListener::bind("127.0.0.1:0").unwrap();
    println!("fixture ready");
    // Also bound the child lifetime if its parent or test harness fails.
    let deadline = Instant::now() + Duration::from_secs(45);
    while Instant::now() < deadline {
        if mode == "detachable" && Path::new("release").exists() {
            process::exit(0);
        }
        if mode == "crash" && Path::new("fail").exists() {
            eprintln!("fixture failure");
            process::exit(41);
        }
        if STOP.load(Ordering::Acquire) && (mode != "hold" || Path::new("release").exists()) {
            fs::write(format!("stopped-{}", process::id()), "Ctrl+C").unwrap();
            process::exit(0);
        }
        thread::sleep(Duration::from_millis(20));
    }
    process::exit(99)
}

fn recipes(folder: &Folder, modes: &[&str]) -> Config {
    let mut cfg = Config::default();
    cfg.settings.refresh = 1;
    cfg.settings.notify_ready = true;
    for (index, mode) in modes.iter().enumerate() {
        let id = (index + 1) as u64;
        folder.write(&format!("{id}/fixture"), "");
        cfg.projects.push(Project {
            id,
            name: format!("Server {id}"),
            directory: folder.path().join(id.to_string()),
            program: env::current_exe().unwrap().to_str().unwrap().into(),
            args: ["--exact", "workspace_lifecycle", "--nocapture"]
                .map(str::to_owned)
                .into(),
            env: [(MODE.to_owned(), mode.to_string())].into(),
            ..Project::default()
        });
    }
    cfg.workspaces.push(Workspace {
        id: 7,
        name: "Web".into(),
        projects: cfg.projects.iter().rev().map(|p| p.id).collect(),
    });
    cfg
}

struct Manager {
    tx: Option<Sender<Command>>,
    events: Receiver<Event>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Manager {
    fn new(folder: &Folder, cfg: Config, visible: bool) -> Self {
        cfg.validate().unwrap();
        let _ = set_helper_executable(env!("CARGO_BIN_EXE_switchboard").into());
        let (sender, events) = mpsc::channel();
        let (tx, worker) = engine::spawn(
            folder.path().join("settings.dat"),
            cfg,
            visible,
            move |event| {
                sender.send(event).unwrap();
            },
        )
        .unwrap();
        Self {
            tx: Some(tx),
            events,
            worker: Some(worker),
        }
    }

    fn send(&self, command: Command) {
        self.tx.as_ref().unwrap().send(command).unwrap();
    }

    fn wait(&self, what: &str, accept: impl Fn(&Event) -> bool) -> Event {
        let deadline = Instant::now() + TIMEOUT;
        let mut latest = Vec::new();
        loop {
            let event = self
                .events
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|error| {
                    panic!("Waiting for {what}: {error}. Last runs: {latest:?}")
                });
            if accept(&event) {
                return event;
            }
            if let Event::Update(r) = event {
                latest = r
                    .runs
                    .iter()
                    .map(|(id, run)| (*id, run.phase, run.message.clone()))
                    .collect();
            }
        }
    }

    fn report(&self, what: &str, accept: impl Fn(&Report) -> bool) -> Report {
        let event = self.wait(what, |e| matches!(e, Event::Update(r) if accept(r)));
        let Event::Update(report) = event else {
            unreachable!()
        };
        report
    }

    fn save(&self, cfg: Config) -> Result<Box<Config>, String> {
        self.send(Command::Save(Box::new(cfg)));
        let event = self.wait("save result", |e| matches!(e, Event::Saved(_)));
        let Event::Saved(result) = event else {
            unreachable!()
        };
        result
    }

    fn exit(self) {
        self.send(Command::Exit(ExitPolicy::Stop));
        self.wait("graceful exit", |e| matches!(e, Event::ExitReady));
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        // On assertion failure, disconnect the worker. Returning from its
        // receive loop drops all owned jobs before the test folder is removed.
        drop(self.tx.take());
        if self.worker.take().unwrap().join().is_err() && !thread::panicking() {
            panic!("Manager panicked");
        }
    }
}

fn phase(r: &Report, id: u64, phase: Phase) -> bool {
    r.runs.get(&id).is_some_and(|run| run.phase == phase)
}

#[test]
fn workspace_lifecycle() {
    if let Ok(mode) = env::var(MODE) {
        serve(&mode);
    }
    let folder = Folder::new();
    let mut cfg = recipes(&folder, &["serve", "serve"]);
    cfg.projects.push(Project {
        id: 3,
        name: "Duplicate".into(),
        ..cfg.projects[0].clone()
    });
    cfg.projects.push(Project {
        id: 4,
        name: "Same folder, explicit working directory".into(),
        cwd: Some(".".into()),
        ..cfg.projects[0].clone()
    });
    let manager = Manager::new(&folder, cfg, true);
    thread::scope(|scope| {
        for _ in 0..3 {
            let tx = manager.tx.as_ref().unwrap().clone();
            scope.spawn(move || {
                tx.send(Command::Control(WORKSPACE, Operation::Launch))
                    .unwrap()
            });
        }
    });
    manager.wait("workspace summary", |event| {
        matches!(event, Event::Message(Notice::Workspace, _))
    });
    let listening = |r: &Report| {
        [1, 2].iter().all(|id| {
            phase(r, *id, Phase::Listening) && r.snapshot.managed[id].endpoints.len() == 2
        })
    };
    let initial = manager.report("four listeners", listening);
    assert_eq!(initial.managed_count(), 2);
    let old = &initial.snapshot.managed;
    assert!(old[&2].key.created > 0 && old[&2].key.created <= old[&1].key.created);
    for duplicate in [3, 4] {
        manager.send(Command::Control(
            Target::Project(duplicate),
            Operation::Launch,
        ));
        let response = manager.report("duplicate check", |r| r.runs.contains_key(&duplicate));
        assert_eq!(
            response.runs[&duplicate].phase,
            Phase::Failed,
            "duplicate {duplicate}"
        );
        assert!(response.runs[&duplicate].message.contains("Server 1"));
    }
    manager.send(Command::StopExternal(old[&1].key));
    manager.wait(
        "managed PID protection",
        |e| matches!(e, Event::Message(Notice::Error, msg) if msg.contains("managed")),
    );
    manager.send(Command::Control(WORKSPACE, Operation::Restart));
    let restarted = manager.report("fresh workspace listeners", |r| {
        listening(r)
            && [1, 2]
                .iter()
                .all(|id| r.snapshot.managed[id].key != old[id].key)
    });
    for id in [1, 2] {
        let dir = folder.path().join(id.to_string());
        assert!(dir.join(format!("stopped-{}", old[&id].key.pid)).exists());
        assert_eq!(
            fs::read_to_string(dir.join("starts"))
                .unwrap()
                .lines()
                .count(),
            2
        );
    }
    manager.send(Command::Control(WORKSPACE, Operation::Stop));
    manager.report("workspace stopped", |r| {
        phase(r, 1, Phase::Stopped) && phase(r, 2, Phase::Stopped)
    });
    for (id, server) in restarted.snapshot.managed {
        assert!(
            folder
                .path()
                .join(format!("{id}/stopped-{}", server.key.pid))
                .exists()
        );
    }
    manager.exit();
}

#[test]
fn failures_identify_the_occupied_port_and_preserve_unrelated_listeners() {
    let folder = Folder::new();
    let external = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = external.local_addr().unwrap().port();
    let mut cfg = recipes(&folder, &["serve", "serve", "serve", "crash"]);
    cfg.projects[0].env.insert("PORT".into(), port.to_string());
    cfg.projects[1].directory.push("missing");
    cfg.projects[2].program = r".\nonexistent.exe".into();
    // The browser can point at an already running gateway.
    cfg.projects[3].url = format!("http://localhost:{port}/preview");
    let manager = Manager::new(&folder, cfg, true);
    manager.send(Command::Control(WORKSPACE, Operation::Launch));
    let status = manager.report("partial startup", |r| {
        phase(r, 4, Phase::Listening) && (1..=3).all(|id| phase(r, id, Phase::Failed))
    });
    assert_eq!(status.managed_count(), 1);
    let conflict = &status.runs[&1].message;
    assert!(conflict.contains(&port.to_string()) && conflict.contains(&process::id().to_string()));
    assert!(
        status
            .snapshot
            .external
            .iter()
            .flat_map(|s| &s.endpoints)
            .any(|e| e.pid == process::id() && e.port == port)
    );
    assert!(!folder.path().join("1/starts").exists());
    folder.write("4/fail", "");
    let failure = manager.report("crash", |r| phase(r, 4, Phase::Failed));
    assert!(failure.runs[&4].message.contains("41"));
    assert!(
        failure.runs[&4]
            .logs
            .snapshot()
            .iter()
            .any(|line| { line.stream == Stream::Stderr && line.text.contains("fixture failure") })
    );
    manager.exit();
    assert_eq!(external.local_addr().unwrap().port(), port);
}

#[test]
fn saved_startup_preferences_apply_on_next_session_and_exit_is_graceful() {
    let folder = Folder::new();
    let mut cfg = recipes(&folder, &["serve", "serve"]);
    cfg.projects[0].auto_start = true;
    let manager = Manager::new(&folder, Config::default(), true);
    assert_eq!(*manager.save(cfg.clone()).unwrap(), cfg);
    manager.exit();
    assert!(!folder.path().join("1/starts").exists());
    let loaded = Config::load(&folder.path().join("settings.dat")).unwrap();
    let next = Manager::new(&folder, loaded, false);
    let started = next.report("auto-started server", |r| phase(r, 1, Phase::Listening));
    assert!(!started.active(2));
    let pid = started.snapshot.managed[&1].key.pid;
    assert!(next.save(Config::default()).is_err());
    next.exit();
    assert!(folder.path().join(format!("1/stopped-{pid}")).exists());
    assert!(!folder.path().join("2/starts").exists());
}

#[test]
fn pending_restart_blocks_recipe_changes_and_stop_cancels_the_restart() {
    let folder = Folder::new();
    let mut cfg = recipes(&folder, &["hold"]);
    let manager = Manager::new(&folder, cfg.clone(), true);
    manager.send(Command::Control(WORKSPACE, Operation::Launch));
    manager.report("server", |r| phase(r, 1, Phase::Listening));
    manager.send(Command::Control(WORKSPACE, Operation::Restart));
    manager.report("pending restart", |r| phase(r, 1, Phase::Stopping));
    cfg.projects[0].env.insert(MODE.into(), "serve".into());
    assert!(manager.save(cfg).is_err());
    manager.send(Command::Control(Target::Project(1), Operation::Stop));
    folder.write("1/release", "");
    manager.report("cancelled restart", |r| phase(r, 1, Phase::Stopped));
    manager.exit();
    assert_eq!(
        fs::read_to_string(folder.path().join("1/starts"))
            .unwrap()
            .lines()
            .count(),
        1
    );
}

#[test]
fn timeout_blocks_exit_until_an_explicit_force_stop() {
    let folder = Folder::new();
    let mut cfg = recipes(&folder, &["hold"]);
    cfg.settings.grace_seconds = 1;
    let manager = Manager::new(&folder, cfg, true);
    manager.send(Command::Control(WORKSPACE, Operation::Launch));
    let initial = manager.report("server", |r| phase(r, 1, Phase::Listening));
    manager.send(Command::Exit(ExitPolicy::Stop));
    manager.wait("blocked exit", |e| matches!(e, Event::ExitBlocked));
    let held = manager.report("unresponsive server", |r| phase(r, 1, Phase::Unresponsive));
    assert_eq!(
        held.snapshot.managed[&1].key,
        initial.snapshot.managed[&1].key
    );
    manager.send(Command::Control(
        Target::Project(1),
        Operation::Force(initial.runs[&1].instance),
    ));
    manager.report("explicit force stop", |r| phase(r, 1, Phase::Stopped));
    manager.exit();
}

#[test]
fn exit_during_launch_uses_live_job_ownership_and_keep_prevents_duplicate_auto_start() {
    let folder = Folder::new();
    let mut cfg = recipes(&folder, &["detachable"]);
    cfg.projects[0].auto_start = true;
    let manager = Manager::new(&folder, cfg.clone(), false);
    // Queue the request before reading the initial update.
    manager.send(Command::Exit(ExitPolicy::Ask));
    manager.wait("confirmation", |e| matches!(e, Event::ConfirmExit(1)));
    manager.send(Command::Refresh);
    manager.report("original session", |r| phase(r, 1, Phase::Listening));
    manager.send(Command::Exit(ExitPolicy::Keep));
    manager.wait("detach", |e| matches!(e, Event::ExitReady));
    drop(manager);
    let profile = folder.path().join("settings.dat");
    let reopened = Manager::new(&folder, cfg, true);
    let result = reopened.report("auto-start check", |_| true);
    folder.write("1/release", "");
    assert!(phase(&result, 1, Phase::Failed));
    assert!(result.runs[&1].message.contains("left running"));
    let deadline = Instant::now() + TIMEOUT;
    while Job::detached_running(&profile, 1).unwrap() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        fs::read_to_string(folder.path().join("1/starts"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    reopened.send(Command::Exit(ExitPolicy::Ask));
    reopened.wait("no remaining jobs", |e| matches!(e, Event::ExitReady));
}

#[test]
fn graceful_shutdown_that_finishes_after_deadline_is_still_user_requested() {
    let folder = Folder::new();
    let mut cfg = recipes(&folder, &["hold"]);
    cfg.settings.grace_seconds = 1;
    let manager = Manager::new(&folder, cfg, true);
    manager.send(Command::Control(WORKSPACE, Operation::Launch));
    manager.report("server", |r| phase(r, 1, Phase::Listening));
    manager.send(Command::Control(WORKSPACE, Operation::Stop));
    manager.report("slow shutdown", |r| phase(r, 1, Phase::Unresponsive));
    folder.write("1/release", "");
    let stopped = manager.report("late shutdown", |r| !r.active(1));
    assert!(phase(&stopped, 1, Phase::Stopped));
    manager.exit();
}

#[test]
fn launch_cannot_preempt_a_pending_workspace_restart() {
    let folder = Folder::new();
    let cfg = recipes(&folder, &["serve", "hold"]);
    let manager = Manager::new(&folder, cfg, true);
    manager.send(Command::Control(WORKSPACE, Operation::Launch));
    let initial = manager.report("both servers", |r| {
        phase(r, 1, Phase::Listening) && phase(r, 2, Phase::Listening)
    });
    manager.send(Command::Control(WORKSPACE, Operation::Restart));
    manager.report("second server holding up restart", |r| {
        phase(r, 1, Phase::Stopped) && phase(r, 2, Phase::Stopping)
    });
    // A project may appear stopped while a sibling is finishing, inviting a
    // second launch. It must not strand the other project's pending restart.
    manager.send(Command::Control(Target::Project(1), Operation::Launch));
    manager.send(Command::Refresh);
    let pending = manager.report("launch handled", |_| true);
    assert!(
        !pending.active(1),
        "server 1 started before its workspace could restart"
    );
    folder.write("2/release", "");
    let restarted = manager.report("workspace restarted", |r| {
        phase(r, 1, Phase::Listening) && phase(r, 2, Phase::Listening)
    });
    manager.send(Command::Control(
        Target::Project(1),
        Operation::Force(initial.runs[&1].instance),
    ));
    manager.wait("stale confirmation refused", |event| matches!(event, Event::Message(Notice::Error,text) if text.contains("original session")));
    for id in [1, 2] {
        assert_ne!(
            initial.snapshot.managed[&id].key,
            restarted.snapshot.managed[&id].key
        );
    }
    manager.exit();
}
