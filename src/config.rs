//! User-approved launch recipes, their workspace order, and local preferences.
//! Detection produces a draft. Only an explicit save adds it to the configuration.

mod detect;
mod input;
mod store;

use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use detect::{Detection, detect};
pub use input::{format_args, parse_args, parse_env, validate_url};

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub id: u64,
    pub name: String,
    pub directory: PathBuf,
    pub program: String,
    pub args: Vec<String>,
    /// Relative paths resolve from the project, never the application's directory.
    pub cwd: Option<PathBuf>,
    pub url: String,
    pub env: BTreeMap<String, String>,
    pub auto_start: bool,
    pub icon: String,
    pub pinned: bool,
    pub runtime: String,
}

// Paths, arguments, URLs and environment overrides can all contain secrets.
impl fmt::Debug for Project {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Project")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("runtime", &self.runtime)
            .finish_non_exhaustive()
    }
}

impl Project {
    /// Only known public launcher tokens belong in the inspector. Free-form
    /// arguments, paths, flags and environment values stay in the editor.
    pub fn command_preview(&self) -> String {
        let exe = Path::new(&self.program)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let mut words = self.args.iter().map(String::as_str);
        let visible = match (exe.as_str(), words.next(), words.next()) {
            (
                "npm" | "pnpm" | "yarn" | "bun",
                Some("run"),
                Some("dev" | "start" | "serve" | "preview" | "build" | "test"),
            ) => 2,
            (
                "python" | "py" | "python3",
                Some("-m"),
                Some("http.server" | "uvicorn" | "flask" | "django"),
            ) => 2,
            ("cargo" | "go" | "dotnet", Some("run" | "watch" | "test"), _) => 1,
            _ => 0,
        };
        let Some(program) = Path::new(&self.program)
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| s.chars().all(|c| c.is_alphanumeric() || "._-+".contains(c)))
        else {
            // A pasted command can include flags and credentials even in the
            // executable field. Never echo ambiguous input into the inspector.
            return "Custom command".into();
        };
        let mut text = program.to_owned();
        for token in &self.args[..visible] {
            text.push(' ');
            text.push_str(token);
        }
        if self.args.len() > visible {
            text.push_str(" …");
        }
        text
    }

    pub fn working_dir(&self) -> PathBuf {
        match &self.cwd {
            Some(cwd) => self.directory.join(cwd),
            None => self.directory.clone(),
        }
    }

    /// Check the recipe without accessing disk. A moved project must remain editable.
    pub fn validate(&self) -> Result<(), String> {
        validate_name(&self.name, "project")?;
        if !self.directory.is_absolute() || !valid_path(&self.directory) {
            return Err("Choose a full path for the project folder.".into());
        }
        if let Some(cwd) = &self.cwd {
            let drive_relative = matches!(cwd.components().next(), Some(Component::Prefix(_)));
            if !valid_path(cwd) || (!cwd.is_absolute() && (cwd.has_root() || drive_relative)) {
                return Err(
                    "Use a full working folder path or a path relative to the project.".into(),
                );
            }
        }
        validate_program(&self.program, "launch command")?;
        if self.args.iter().any(|arg| arg.contains(['\0', '\r', '\n'])) {
            return Err("Enter arguments on one line without null characters.".into());
        }
        if !self.url.is_empty() {
            validate_url(&self.url)?;
        }
        input::validate_env(&self.env)?;
        if self
            .icon
            .chars()
            .chain(self.runtime.chars())
            .any(char::is_control)
        {
            return Err("Remove control characters from the icon or runtime name.".into());
        }
        Ok(())
    }
}

fn valid_path(path: &Path) -> bool {
    path.to_str()
        .is_some_and(|s| !s.is_empty() && !s.contains(['"', '\0', '\r', '\n']))
}

fn validate_program(program: &str, field: &str) -> Result<(), String> {
    if program.trim().is_empty() || program.contains(['"', '\0', '\r', '\n']) {
        return Err(format!("Enter a {field} without enclosing quotes."));
    }
    Ok(())
}

fn validate_name(name: &str, kind: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.chars().any(char::is_control) {
        return Err(format!("Enter a {kind} name on one line."));
    }
    Ok(())
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workspace {
    pub id: u64,
    pub name: String,
    /// Project IDs in launch order.
    pub projects: Vec<u64>,
}

#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExitPolicy {
    #[default]
    Ask,
    Stop,
    Keep,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub theme: Theme,
    pub startup: bool,
    pub tray: bool,
    pub exit: ExitPolicy,
    pub shortcut: String,
    pub editor: String,
    pub terminal: String,
    pub refresh: u32,
    pub log_lines: usize,
    pub workers: bool,
    pub notify_errors: bool,
    pub notify_ready: bool,
    pub notify_workspace: bool,
    pub grace_seconds: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            startup: false,
            tray: true,
            exit: ExitPolicy::Ask,
            shortcut: "Ctrl+Alt+Space".into(),
            editor: "code".into(),
            terminal: "wt.exe".into(),
            refresh: 3,
            log_lines: 2000,
            workers: false,
            notify_errors: true,
            notify_ready: false,
            notify_workspace: true,
            grace_seconds: 6,
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=300).contains(&self.refresh) {
            return Err("Choose a refresh interval from 1 to 300 seconds.".into());
        }
        if !(100..=20_000).contains(&self.log_lines) {
            return Err("Keep between 100 and 20,000 log lines per project.".into());
        }
        if !(1..=120).contains(&self.grace_seconds) {
            return Err("Choose a shutdown timeout from 1 to 120 seconds.".into());
        }
        validate_program(&self.editor, "preferred editor")?;
        validate_program(&self.terminal, "preferred terminal")?;
        if self.shortcut.chars().any(char::is_control) {
            return Err("Enter the shortcut on a single line.".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub projects: Vec<Project>,
    pub workspaces: Vec<Workspace>,
    pub settings: Settings,
    /// Outer window bounds in pixels, ordered x, y, width, height.
    pub window: Option<[i32; 4]>,
    pub page: String,
    pub sort: String,
}

impl Config {
    pub fn next_id(&self) -> u64 {
        let ids = self
            .projects
            .iter()
            .map(|p| p.id)
            .chain(self.workspaces.iter().map(|w| w.id));
        let highest = ids.clone().max().unwrap_or(0);
        highest.checked_add(1).unwrap_or_else(|| {
            let used: HashSet<_> = ids.collect();
            (1..).find(|id| !used.contains(id)).unwrap()
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        self.settings.validate()?;
        if let Some([x, y, w, h]) = self.window
            && (w <= 0 || h <= 0 || x.checked_add(w).is_none() || y.checked_add(h).is_none())
        {
            return Err("The saved window size or position is invalid.".into());
        }
        let mut projects = HashSet::new();
        for project in &self.projects {
            if project.id == 0 || !projects.insert(project.id) {
                return Err("Project IDs must be unique and nonzero.".into());
            }
            project.validate()?;
        }
        let mut workspaces = HashSet::new();
        for workspace in &self.workspaces {
            if workspace.id == 0 || !workspaces.insert(workspace.id) {
                return Err("Workspace IDs must be unique and nonzero.".into());
            }
            validate_name(&workspace.name, "workspace")?;
            let mut seen = HashSet::new();
            for id in &workspace.projects {
                if !projects.contains(id) {
                    return Err("A workspace refers to a project that no longer exists.".into());
                }
                if !seen.insert(*id) {
                    return Err("A workspace can include each project only once.".into());
                }
            }
        }
        Ok(())
    }
}
