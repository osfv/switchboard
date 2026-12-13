//! Window state and commands. The layout produces a frame of text, shapes and
//! named native controls, independent of the way Windows repaints the window.

mod actions;
mod editor;
mod forms;
mod inspector;
mod interaction;
mod items;
mod list;
mod menus;
mod palette;
mod rows;
pub mod scene;
mod session;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::{Arc, mpsc::Sender};
use std::time::Instant;

use switchboard::config::{Config, ExitPolicy, Project, Settings, Theme, Workspace};
use switchboard::discovery::{Endpoint, ProcessKey, Server};
use switchboard::engine::{Command, Event, Notice, Operation, Phase, Report, Target};
use switchboard::runtime::LogLine;

use crate::desktop::{Desktop, Menu, shell};
use scene::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Page {
    #[default]
    Running,
    Projects,
    Workspaces,
    Ports,
}

impl Page {
    const ALL: [Self; 4] = [Self::Running, Self::Projects, Self::Workspaces, Self::Ports];

    fn title(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Projects => "Projects",
            Self::Workspaces => "Workspaces",
            Self::Ports => "Ports",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Running => icon::PULSE,
            Self::Projects => icon::FOLDER,
            Self::Workspaces => icon::LAYERS,
            Self::Ports => icon::PORT,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Project(u64),
    External(ProcessKey),
    Workspace(u64),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Item {
    pub key: Key,
    pub endpoint: Option<Endpoint>,
}

impl From<Key> for Item {
    fn from(key: Key) -> Self {
        Self {
            key,
            endpoint: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Field {
    Search,
    Command,
    Logs,
    Name,
    Directory,
    Working,
    Program,
    Args,
    Url,
    Env,
    Editor,
    Terminal,
    Shortcut,
    Interval,
    Limit,
    Grace,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Toggle {
    Auto,
    Pin,
    Startup,
    Tray,
    Workers,
    Errors,
    Ready,
    Workspace,
    ShowEnv,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Browser,
    Folder,
    Editor,
    Terminal,
    CopyUrl,
    CopyPid,
    CopyPort,
    CopyPath,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    Name,
    Port,
    Memory,
    Cpu,
    Uptime,
    Pid,
    Runtime,
    Status,
}

impl Sort {
    const ALL: [Sort; 8] = [
        Self::Name,
        Self::Port,
        Self::Memory,
        Self::Cpu,
        Self::Uptime,
        Self::Pid,
        Self::Runtime,
        Self::Status,
    ];
    fn label(self) -> &'static str {
        match self {
            Self::Name => "Project",
            Self::Port => "Port",
            Self::Memory => "Memory",
            Self::Cpu => "CPU",
            Self::Uptime => "Uptime",
            Self::Pid => "PID",
            Self::Runtime => "Runtime",
            Self::Status => "Status",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Home,
    Reveal,
    Locate(Item),
    Page(Page),
    Palette,
    Settings,
    Refresh,
    NewProject,
    NewWorkspace,
    Tab(usize),
    Edit(Key),
    Duplicate(u64),
    Remove(Key),
    Pin(u64),
    Toggle(Toggle),
    ExitPolicy(usize),
    Theme(usize),
    Select(Item),
    More(Item),
    Control(Target, Operation),
    ForceExternal(ProcessKey),
    Tool(Item, Tool),
    CloseInspector,
    ShowLogs(bool),
    Pause,
    Latest,
    Clear,
    CopyLogs,
    CopyLine(u64),
    Expand,
    Sort(Sort),
    Browse(Field),
    Detect,
    UseCommand(usize),
    ChooseCommand,
    ChooseIcon,
    SetIcon(usize),
    ToggleMember(u64),
    MoveMember(u64, bool),
    Save,
    Cancel,
    Confirm,
    Quit,
    LeaveRunning,
    StopAndExit,
    PaletteResult(usize),
    Dismiss,
    ClearSearch,
    Filter,
    SetFilter(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Focus {
    Button(Action),
    Field(Field),
}

#[derive(Default)]
struct Logs {
    lines: Vec<Arc<LogLine>>,
    matches: Vec<usize>,
    revision: Option<u64>,
    filter: String,
    paused: bool,
    scroll: usize,
    expanded: bool,
}

enum Draft {
    Project {
        project: Project,
        commands: Vec<(String, Vec<String>)>,
        suggested_name: bool,
        suggested_command: bool,
        show_env: bool,
        show_args: bool,
    },
    Workspace(Workspace),
    Settings(Settings),
}

struct Editor {
    draft: Draft,
    fields: HashMap<Field, String>,
    tab: usize,
    scroll: usize,
}

struct Prompt {
    title: String,
    body: String,
    accept: &'static str,
    action: Action,
}

#[derive(Default)]
struct Palette {
    query: String,
    index: usize,
    offset: usize,
    bounds: Rect,
    items: Vec<palette::Choice>,
}

enum Saving {
    Editor(Option<Key>),
    Update,
    Geometry,
}

struct Feedback {
    text: String,
    error: bool,
    at: Instant,
}

pub struct App {
    cfg: Config,
    tx: Sender<Command>,
    report: Report,
    loaded: bool,
    page: Page,
    search: String,
    filter: usize,
    sort: Sort,
    desc: bool,
    scroll: usize,
    selected: Option<Item>,
    reveal_selection: bool,
    show_logs: bool,
    logs: Logs,
    editor: Option<Editor>,
    prompt: Option<Prompt>,
    palette: Option<Palette>,
    saving: Option<Saving>,
    detecting: Option<std::path::PathBuf>,
    feedback: Option<Feedback>,
    pub focus: Option<Focus>,
    pub keyboard: bool,
    pub hover: Option<ButtonHit>,
    pub pressed: Option<ButtonHit>,
    pub set_focus: Option<Focus>,
    pub exiting: bool,
    pub done: bool,
    pub hidden: bool,
    pub system_dark: bool,
    pending_exit: Option<ExitPolicy>,
}

impl App {
    pub fn new(cfg: Config, tx: Sender<Command>, hidden: bool) -> Self {
        let page = Page::ALL
            .into_iter()
            .find(|p| p.title() == cfg.page)
            .unwrap_or_default();
        let sort = Sort::ALL
            .into_iter()
            .find(|s| cfg.sort.trim_start_matches('-') == s.label())
            .unwrap_or(if page == Page::Ports {
                Sort::Port
            } else {
                Sort::Name
            });
        let desc = cfg.sort.starts_with('-');
        Self {
            cfg,
            tx,
            page,
            sort,
            desc,
            hidden,
            report: Report::default(),
            loaded: false,
            search: String::new(),
            filter: 0,
            scroll: 0,
            selected: None,
            reveal_selection: false,
            show_logs: false,
            logs: Logs::default(),
            editor: None,
            prompt: None,
            palette: None,
            saving: None,
            detecting: None,
            feedback: None,
            focus: None,
            keyboard: false,
            hover: None,
            pressed: None,
            set_focus: None,
            exiting: false,
            done: false,
            system_dark: shell::system_dark(),
            pending_exit: None,
        }
    }

    fn project(&self, id: u64) -> Option<&Project> {
        self.cfg.projects.iter().find(|p| p.id == id)
    }

    fn workspace(&self, id: u64) -> Option<&Workspace> {
        self.cfg.workspaces.iter().find(|w| w.id == id)
    }

    fn server(&self, key: Key) -> Option<&Server> {
        match key {
            Key::External(k) => self.report.snapshot.external.iter().find(|s| s.key == k),
            Key::Project(id) => self.report.snapshot.managed.get(&id),
            Key::Workspace(_) => None,
        }
    }

    fn name(&self, key: Key) -> &str {
        match key {
            Key::External(_) => self.server(key).map(|s| s.name.as_str()),
            Key::Project(id) => self.project(id).map(|p| p.name.as_str()),
            Key::Workspace(id) => self.workspace(id).map(|w| w.name.as_str()),
        }
        .unwrap_or("Unavailable")
    }

    fn directory(&self, key: Key) -> Option<&std::path::Path> {
        match key {
            Key::Project(id) => self
                .report
                .runs
                .get(&id)
                .filter(|r| r.phase.active())
                .map(|r| r.directory.as_path())
                .or_else(|| self.project(id).map(|p| p.directory.as_path())),
            _ => self.server(key)?.directory.as_deref(),
        }
    }

    fn visible_path(&self, path: &std::path::Path) -> String {
        if let Some(home) = std::env::home_dir()
            && let Ok(relative) = path.strip_prefix(home)
        {
            return std::path::Path::new("~")
                .join(relative)
                .display()
                .to_string();
        }
        path.display().to_string()
    }

    fn endpoint(&self, item: Item) -> Option<Endpoint> {
        item.endpoint
            .or_else(|| self.server(item.key)?.endpoints.first().copied())
    }

    fn address(&self, item: Item) -> Option<String> {
        if let Key::Project(id) = item.key
            && item.endpoint.is_none()
            && let Some(p) = self.project(id)
            && !p.url.is_empty()
        {
            return Some(p.url.clone());
        }
        self.endpoint(item).map(|e| e.url())
    }

    fn phase(&self, key: Key) -> Phase {
        match key {
            Key::External(_) => {
                if self.server(key).is_some_and(|s| s.endpoints.is_empty()) {
                    Phase::Running
                } else {
                    Phase::Listening
                }
            }
            Key::Project(id) => self
                .report
                .runs
                .get(&id)
                .map_or(Phase::Stopped, |r| r.phase),
            Key::Workspace(id) => {
                let Some(w) = self.workspace(id) else {
                    return Phase::Stopped;
                };
                if w.projects
                    .iter()
                    .any(|id| self.phase(Key::Project(*id)) == Phase::Failed)
                {
                    Phase::Failed
                } else if w.projects.iter().any(|id| self.report.active(*id)) {
                    Phase::Running
                } else {
                    Phase::Stopped
                }
            }
        }
    }

    fn count(&self) -> usize {
        self.report.managed_count()
            + self
                .report
                .snapshot
                .external
                .iter()
                .filter(|s| s.is_dev)
                .count()
    }

    fn dark(&self) -> bool {
        let theme = match self.editor.as_ref().map(|e| &e.draft) {
            Some(Draft::Settings(settings)) => settings.theme,
            _ => self.cfg.settings.theme,
        };
        match theme {
            Theme::System => self.system_dark,
            Theme::Dark => true,
            Theme::Light => false,
        }
    }

    fn send(&mut self, command: Command) {
        if self.tx.send(command).is_err() {
            self.saving = None;
            self.detecting = None;
            self.exiting = false;
            self.error("The process manager stopped unexpectedly. Exit and reopen switchboard.");
        }
    }

    fn feedback(&mut self, text: impl Into<String>) {
        self.feedback = Some(Feedback {
            text: text.into(),
            error: false,
            at: Instant::now(),
        });
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.feedback = Some(Feedback {
            text: text.into(),
            error: true,
            at: Instant::now(),
        });
    }
}
