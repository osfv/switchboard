//! The worker owns every job and serializes launch, persistence and discovery.
//! The window only receives snapshots. Slow disk and process calls never run in a paint handler.

mod lifecycle;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crate::config::{self, Config, Detection, ExitPolicy, Project};
use crate::discovery::{self, ProcessKey, Scanner, Snapshot};
use crate::runtime::{Job, LogBuffer};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Project(u64),
    Workspace(u64),
    All,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Operation {
    Launch,
    Stop,
    Restart,
    Force(Instance),
}

/// A confirmation belongs to one launch, even if a pending restart has
/// already replaced the job under the same saved project ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instance(u64);

pub enum Command {
    Control(Target, Operation),
    StopExternal(ProcessKey),
    Detect(PathBuf),
    Save(Box<Config>),
    Refresh,
    Visible(bool),
    Exit(ExitPolicy),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Starting,
    Running,
    Listening,
    Stopping,
    Unresponsive,
    Failed,
    Finished,
    Stopped,
}

impl Phase {
    pub fn active(self) -> bool {
        !matches!(self, Self::Failed | Self::Finished | Self::Stopped)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Starting => "Starting",
            Self::Running => "Running",
            Self::Listening => "Listening",
            Self::Stopping => "Stopping",
            Self::Unresponsive => "Still running",
            Self::Failed => "Failed",
            Self::Finished => "Finished",
            Self::Stopped => "Stopped",
        }
    }
}

#[derive(Clone)]
pub struct Run {
    pub instance: Instance,
    pub phase: Phase,
    pub message: String,
    pub logs: LogBuffer,
    pub directory: PathBuf,
    pub runtime: String,
    pub preview: String,
}

#[derive(Default)]
pub struct Report {
    pub snapshot: Snapshot,
    pub runs: HashMap<u64, Run>,
}

impl Report {
    pub fn active(&self, id: u64) -> bool {
        self.runs.get(&id).is_some_and(|r| r.phase.active())
    }

    pub fn managed_count(&self) -> usize {
        self.runs.values().filter(|r| r.phase.active()).count()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Error,
    Ready,
    Workspace,
    Info,
}

pub enum Event {
    Update(Report),
    Message(Notice, String),
    Saved(Result<Box<Config>, String>),
    Detected(Result<Box<Detection>, String>),
    ConfirmExit(usize),
    ExitBlocked,
    ExitReady,
}

struct Child {
    job: Job,
    project: Project,
    started: Instant,
    stop_deadline: Option<Instant>,
    stop_requested: bool,
    was_ready: bool,
}

struct Batch {
    ids: Vec<u64>,
    name: String,
    since: Instant,
}

struct Engine<F> {
    send: F,
    path: PathBuf,
    config: Config,
    scanner: Scanner,
    jobs: HashMap<u64, Child>,
    runs: HashMap<u64, Run>,
    restart: Option<Batch>,
    starting: Vec<Batch>,
    visible: bool,
    exiting: bool,
    next_scan: Instant,
    sequence: u64,
}

pub fn spawn(
    path: PathBuf,
    config: Config,
    visible: bool,
    send: impl Fn(Event) + Send + 'static,
) -> std::io::Result<(Sender<Command>, thread::JoinHandle<()>)> {
    let (tx, rx) = mpsc::channel();
    let worker = thread::Builder::new()
        .name("manager".into())
        .spawn(move || {
            let engine = Engine {
                send,
                path,
                config,
                visible,
                scanner: Scanner::default(),
                jobs: HashMap::new(),
                runs: HashMap::new(),
                restart: None,
                starting: Vec::new(),
                exiting: false,
                next_scan: Instant::now(),
                sequence: 0,
            };
            engine.run(rx);
        })?;
    Ok((tx, worker))
}

impl<F: Fn(Event)> Engine<F> {
    fn run(mut self, inbox: Receiver<Command>) {
        let auto = self
            .config
            .projects
            .iter()
            .filter(|p| p.auto_start)
            .map(|p| p.id)
            .collect();
        self.launch_batch(auto, String::new());
        self.scan();
        loop {
            let mut wait = self.next_scan.saturating_duration_since(Instant::now());
            if !self.jobs.is_empty() {
                let ms = if self.jobs.values().any(|j| j.stop_deadline.is_some()) {
                    120
                } else if self.visible {
                    700
                } else {
                    2000
                };
                wait = wait.min(Duration::from_millis(ms));
            }
            match inbox.recv_timeout(wait) {
                Ok(command) => self.handle(command),
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => (),
            }
            self.reap();
            if self.exiting && self.jobs.is_empty() {
                (self.send)(Event::ExitReady);
                return;
            }
            if self.exiting && self.runs.values().any(|r| r.phase == Phase::Unresponsive) {
                self.exiting = false;
                (self.send)(Event::ExitBlocked);
            }
            if Instant::now() >= self.next_scan {
                self.scan();
            }
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Control(target, op) if !self.exiting => self.control(target, op),
            Command::Control(..) => (),
            Command::StopExternal(key) => {
                match self.stop_external(key) {
                    Ok(()) => self.message(Notice::Info, "Stopped the external process."),
                    Err(e) => self.message(Notice::Error, e),
                }
                self.refresh();
            }
            Command::Detect(path) => {
                (self.send)(Event::Detected(config::detect(&path).map(Box::new)))
            }
            Command::Save(config) => {
                let result = self.save(config);
                (self.send)(Event::Saved(result));
            }
            Command::Visible(visible) => {
                self.visible = visible;
                if visible {
                    self.refresh();
                }
            }
            Command::Refresh => self.refresh(),
            Command::Exit(policy) => self.exit(policy),
        }
    }

    fn stop_external(&self, key: ProcessKey) -> Result<(), String> {
        for job in self.jobs.values() {
            if job.job.pids()?.contains(&key.pid) {
                return Err(
                    "This process belongs to a managed project. Stop it from Running.".into(),
                );
            }
        }
        discovery::force_stop_external(key)
    }

    fn save(&mut self, config: Box<Config>) -> Result<Box<Config>, String> {
        if self
            .jobs
            .keys()
            .any(|id| !config.projects.iter().any(|p| p.id == *id))
        {
            return Err("Stop the project before removing it.".into());
        }
        // A delayed restart is only authorized for the exact recipes the user saw.
        if self.restart.as_ref().is_some_and(|batch| {
            batch.ids.iter().any(|id| {
                self.config.projects.iter().find(|p| p.id == *id)
                    != config.projects.iter().find(|p| p.id == *id)
            })
        }) {
            return Err("Wait for the restart to finish before changing these projects.".into());
        }
        config.save(&self.path)?;
        self.starting.retain(|batch| {
            batch
                .ids
                .iter()
                .all(|id| config.projects.iter().any(|p| p.id == *id))
        });
        self.runs
            .retain(|id, _| config.projects.iter().any(|p| p.id == *id));
        for run in self.runs.values() {
            run.logs.set_limit(config.settings.log_lines);
        }
        self.config = (*config).clone();
        self.refresh();
        Ok(config)
    }

    fn message(&self, kind: Notice, text: impl Into<String>) {
        (self.send)(Event::Message(kind, text.into()));
    }

    fn refresh(&mut self) {
        self.next_scan = Instant::now();
    }

    fn scan(&mut self) {
        let mut groups = Vec::new();
        let mut warnings = Vec::new();
        for (&id, child) in &self.jobs {
            match child.job.pids() {
                Ok(pids) => groups.push((id, pids)),
                Err(error) => warnings.push(format!("{} — {error}", child.project.name)),
            }
        }
        let mut snapshot = match self.scanner.scan(&groups, self.config.settings.workers) {
            Ok(data) => data,
            Err(error) => {
                warnings.push(error);
                Snapshot::default()
            }
        };
        snapshot.warnings.extend(warnings);
        let mut warming = false;
        for (&id, child) in &mut self.jobs {
            let run = self.runs.get_mut(&id).expect("a job always has a run");
            if matches!(run.phase, Phase::Stopping | Phase::Unresponsive) {
                continue;
            }
            let listening = snapshot
                .managed
                .get(&id)
                .is_some_and(|s| !s.endpoints.is_empty());
            run.phase = if listening {
                if !child.was_ready {
                    child.was_ready = true;
                    if self.config.settings.notify_ready {
                        (self.send)(Event::Message(
                            Notice::Ready,
                            format!("{} is listening.", child.project.name),
                        ));
                    }
                }
                Phase::Listening
            } else if child.started.elapsed() < Duration::from_secs(2) {
                warming = true;
                Phase::Starting
            } else {
                Phase::Running
            };
        }
        self.finish_batches();
        (self.send)(Event::Update(Report {
            snapshot,
            runs: self.runs.clone(),
        }));
        let interval = if warming || !self.starting.is_empty() {
            Duration::from_millis(650)
        } else if self.visible {
            Duration::from_secs(self.config.settings.refresh.into())
        } else if self.jobs.is_empty() {
            Duration::from_secs(60)
        } else {
            Duration::from_secs(15)
        };
        self.next_scan = Instant::now() + interval;
    }
}
