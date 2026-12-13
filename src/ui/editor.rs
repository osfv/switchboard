use super::*;
use switchboard::config::{self, ExitPolicy};

const ICONS: [&str; 8] = [
    "Automatic",
    "Code",
    "Web",
    "Python",
    "Package",
    "API",
    "Worker",
    "App",
];

pub(super) fn workspace_order(workspace: &Workspace, cfg: &Config) -> Vec<u64> {
    let mut ids = workspace.projects.clone();
    ids.extend(
        cfg.projects
            .iter()
            .map(|p| p.id)
            .filter(|id| !workspace.projects.contains(id)),
    );
    ids
}

impl Editor {
    pub(super) fn set_field(&mut self, field: Field, value: String) {
        if self.fields.get(&field) != Some(&value)
            && let Draft::Project {
                project,
                commands,
                suggested_name,
                suggested_command,
                ..
            } = &mut self.draft
        {
            match field {
                Field::Directory => {
                    // A suggestion describes one specific folder. Manual edits
                    // and previously saved commands survive a folder change.
                    project.runtime.clear();
                    commands.clear();
                    if std::mem::take(suggested_name) {
                        self.fields.insert(Field::Name, String::new());
                    }
                    if std::mem::take(suggested_command) {
                        self.fields.insert(Field::Program, String::new());
                        self.fields.insert(Field::Args, String::new());
                    }
                }
                Field::Name => *suggested_name = false,
                Field::Program | Field::Args => {
                    *suggested_command = false;
                    if field == Field::Program {
                        project.runtime.clear();
                    }
                }
                _ => (),
            }
        }
        self.fields.insert(field, value);
    }

    pub(super) fn project(p: Project) -> Self {
        let fields = HashMap::from([
            (Field::Name, p.name.clone()),
            (Field::Directory, p.directory.display().to_string()),
            (Field::Program, p.program.clone()),
            (Field::Args, config::format_args(&p.args)),
            (
                Field::Working,
                p.cwd
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
            ),
            (Field::Url, p.url.clone()),
            (
                Field::Env,
                p.env
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join("\r\n"),
            ),
        ]);
        let show_env = p.env.is_empty();
        let show_args = p.args.is_empty();
        Self {
            draft: Draft::Project {
                project: p,
                commands: vec![],
                suggested_name: false,
                suggested_command: false,
                show_env,
                show_args,
            },
            fields,
            tab: 0,
            scroll: 0,
        }
    }

    pub(super) fn workspace(w: Workspace) -> Self {
        let fields = HashMap::from([(Field::Name, w.name.clone())]);
        Self {
            draft: Draft::Workspace(w),
            fields,
            tab: 0,
            scroll: 0,
        }
    }

    pub(super) fn settings(s: Settings) -> Self {
        let fields = HashMap::from([
            (Field::Editor, s.editor.clone()),
            (Field::Terminal, s.terminal.clone()),
            (Field::Shortcut, s.shortcut.clone()),
            (Field::Grace, s.grace_seconds.to_string()),
            (Field::Interval, s.refresh.to_string()),
            (Field::Limit, s.log_lines.to_string()),
        ]);
        Self {
            draft: Draft::Settings(s),
            fields,
            tab: 0,
            scroll: 0,
        }
    }

    pub(super) fn detected(&mut self, data: config::Detection) {
        let Draft::Project {
            project,
            commands,
            show_args,
            suggested_name,
            suggested_command,
            ..
        } = &mut self.draft
        else {
            return;
        };
        let detected = data.project;
        self.fields
            .insert(Field::Directory, detected.directory.display().to_string());
        if self.fields[&Field::Name].is_empty() {
            self.fields.insert(Field::Name, detected.name);
            *suggested_name = true;
        }
        if self.fields[&Field::Program].is_empty() && self.fields[&Field::Args].is_empty() {
            self.fields.insert(Field::Program, detected.program);
            self.fields
                .insert(Field::Args, config::format_args(&detected.args));
            *show_args = true;
            *suggested_command = true;
        }
        project.runtime = detected.runtime;
        *commands = data.commands;
    }

    pub(super) fn apply(&self, cfg: &mut Config) -> Result<Option<Key>, String> {
        let get = |k| self.fields[&k].trim().to_owned();
        let key = match &self.draft {
            Draft::Project { project, .. } => {
                let mut p = project.clone();
                p.name = get(Field::Name);
                p.directory = get(Field::Directory).into();
                p.program = get(Field::Program);
                p.args = config::parse_args(&self.fields[&Field::Args])?;
                p.url = get(Field::Url);
                p.env = config::parse_env(&self.fields[&Field::Env])?;
                let cwd = get(Field::Working);
                p.cwd = (!cwd.is_empty()).then(|| cwd.into());
                p.validate()?;
                if p.id == 0 {
                    p.id = cfg.next_id();
                }
                let key = Key::Project(p.id);
                if let Some(old) = cfg.projects.iter_mut().find(|old| old.id == p.id) {
                    *old = p;
                } else {
                    cfg.projects.push(p);
                }
                Some(key)
            }
            Draft::Workspace(workspace) => {
                let mut w = workspace.clone();
                w.name = get(Field::Name);
                if w.projects.is_empty() {
                    return Err("Choose at least one project for this workspace.".into());
                }
                if w.id == 0 {
                    w.id = cfg.next_id();
                }
                let key = Key::Workspace(w.id);
                if let Some(old) = cfg.workspaces.iter_mut().find(|old| old.id == w.id) {
                    *old = w;
                } else {
                    cfg.workspaces.push(w);
                }
                Some(key)
            }
            Draft::Settings(settings) => {
                let s = &mut cfg.settings;
                *s = settings.clone();
                s.editor = get(Field::Editor);
                s.terminal = get(Field::Terminal);
                s.shortcut = get(Field::Shortcut);
                shell::parse_shortcut(&s.shortcut)?;
                s.refresh = get(Field::Interval)
                    .parse()
                    .map_err(|_| "Enter the refresh interval in whole seconds.")?;
                s.grace_seconds = get(Field::Grace)
                    .parse()
                    .map_err(|_| "Enter the shutdown timeout in whole seconds.")?;
                s.log_lines = get(Field::Limit)
                    .parse()
                    .map_err(|_| "Enter the number of log lines to keep.")?;
                None
            }
        };
        cfg.validate()?;
        Ok(key)
    }

    pub(super) fn edit(&mut self, a: Action, desktop: &Desktop) {
        match (&mut self.draft, a) {
            (_, Action::Tab(t)) => self.tab = t,
            (Draft::Project { project, .. }, Action::Toggle(Toggle::Pin)) => {
                project.pinned = !project.pinned
            }
            (Draft::Project { project, .. }, Action::Toggle(Toggle::Auto)) => {
                project.auto_start = !project.auto_start
            }
            (
                Draft::Project {
                    show_env,
                    show_args,
                    ..
                },
                Action::Toggle(Toggle::ShowEnv),
            ) => {
                if self.tab == 0 {
                    *show_args = !*show_args;
                } else {
                    *show_env = !*show_env;
                }
            }
            (Draft::Project { project, .. }, Action::ChooseIcon) => {
                let items = ICONS
                    .iter()
                    .enumerate()
                    .map(|(i, name)| Menu::item(*name, Action::SetIcon(i)))
                    .collect::<Vec<_>>();
                if let Some(Action::SetIcon(i)) = desktop.menu(&items) {
                    project.icon = if i == 0 {
                        String::new()
                    } else {
                        ICONS[i].to_owned()
                    };
                }
            }
            (
                Draft::Project {
                    commands,
                    show_args,
                    suggested_command,
                    ..
                },
                Action::ChooseCommand,
            ) => {
                let items = commands
                    .iter()
                    .enumerate()
                    .map(|(i, (cmd, args))| {
                        Menu::item(
                            format!("{cmd} {}", config::format_args(args)),
                            Action::UseCommand(i),
                        )
                    })
                    .collect::<Vec<_>>();
                if let Some(Action::UseCommand(i)) = desktop.menu(&items)
                    && let Some((cmd, args)) = commands.get(i)
                {
                    self.fields.insert(Field::Program, cmd.clone());
                    self.fields.insert(Field::Args, config::format_args(args));
                    *show_args = true;
                    *suggested_command = true;
                }
            }
            (Draft::Workspace(w), Action::ToggleMember(id)) => {
                if w.projects.contains(&id) {
                    w.projects.retain(|pid| *pid != id);
                } else {
                    w.projects.push(id);
                }
            }
            (Draft::Workspace(w), Action::MoveMember(id, up)) => {
                if let Some(i) = w.projects.iter().position(|&n| n == id) {
                    let j = if up {
                        i.saturating_sub(1)
                    } else {
                        (i + 1).min(w.projects.len() - 1)
                    };
                    w.projects.swap(i, j);
                }
            }
            (Draft::Settings(s), Action::Toggle(k)) => {
                let field = match k {
                    Toggle::Tray => &mut s.tray,
                    Toggle::Startup => &mut s.startup,
                    Toggle::Workers => &mut s.workers,
                    Toggle::Ready => &mut s.notify_ready,
                    Toggle::Errors => &mut s.notify_errors,
                    Toggle::Workspace => &mut s.notify_workspace,
                    _ => return,
                };
                *field = !*field;
            }
            (Draft::Settings(s), Action::Theme(i)) => {
                s.theme = [Theme::System, Theme::Light, Theme::Dark][i]
            }
            (Draft::Settings(s), Action::ExitPolicy(i)) => {
                s.exit = [ExitPolicy::Ask, ExitPolicy::Stop, ExitPolicy::Keep][i]
            }
            _ => (),
        }
    }
}
