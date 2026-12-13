use super::*;

impl App {
    pub fn action(&mut self, a: Action, desktop: &mut Desktop) {
        if self.exiting {
            return;
        }
        if self.prompt.is_some()
            && !matches!(a, Action::Cancel | Action::Confirm | Action::LeaveRunning)
        {
            return;
        }
        if let Action::PaletteResult(index) = a {
            if let Some(choice) = self
                .palette
                .take()
                .and_then(|p| p.items.into_iter().nth(index))
            {
                if let Action::Select(item) = choice.action {
                    self.locate(item);
                } else {
                    self.action(choice.action, desktop);
                }
            }
            return;
        }
        if self.palette.is_some() && !matches!(a, Action::Cancel | Action::Palette) {
            self.palette = None;
        }
        match a {
            Action::Reveal => (),
            Action::Locate(item) => {
                if self.editor.is_none() {
                    self.locate(item);
                }
            }
            Action::Home | Action::Cancel => {
                if self.prompt.take().is_none()
                    && self.palette.take().is_none()
                    && self.saving.is_none()
                    && self.detecting.is_none()
                {
                    self.editor = None;
                    self.feedback = None;
                }
            }
            Action::Confirm => {
                if let Some(prompt) = self.prompt.take() {
                    self.confirm(prompt.action, desktop);
                }
            }
            Action::LeaveRunning => {
                self.prompt = None;
                self.exit(ExitPolicy::Keep, desktop);
            }
            Action::Quit => self.exit(self.cfg.settings.exit, desktop),
            Action::Page(page) => self.navigate(page),
            Action::Palette => {
                if self.palette.take().is_none() {
                    if self.editor.is_some() {
                        return self
                            .feedback("Save or cancel your changes before opening commands.");
                    }
                    self.filter_commands(String::new());
                    self.set_focus = Some(Focus::Field(Field::Command));
                }
            }
            Action::Settings => {
                if self.editor.is_none() {
                    self.open_editor(Editor::settings(self.cfg.settings.clone()), None);
                }
            }
            Action::NewProject => {
                self.open_editor(Editor::project(Project::default()), Some(Field::Directory))
            }
            Action::NewWorkspace => {
                if self.cfg.projects.is_empty() {
                    return self.error("Add a project before creating a workspace.");
                }
                self.open_editor(Editor::workspace(Workspace::default()), Some(Field::Name));
            }
            Action::Edit(key) => match key {
                Key::Project(id) => {
                    if let Some(p) = self.project(id) {
                        self.open_editor(Editor::project(p.clone()), Some(Field::Name));
                    }
                }
                Key::Workspace(id) => {
                    if let Some(w) = self.workspace(id) {
                        self.open_editor(Editor::workspace(w.clone()), Some(Field::Name));
                    }
                }
                _ => (),
            },
            Action::Duplicate(id) => {
                if let Some(mut p) = self.project(id).cloned() {
                    p.id = 0;
                    p.name.push_str(" copy");
                    p.auto_start = false;
                    self.open_editor(Editor::project(p), Some(Field::Name));
                }
            }
            Action::Remove(key) => {
                let name = self.name(key);
                let body = match key {
                    Key::Workspace(_) => format!(
                        "Remove “{name}”? Saved projects and running processes will be left alone."
                    ),
                    _ => format!(
                        "Remove “{name}” from saved projects and its workspaces? Files on disk stay in place."
                    ),
                };
                self.ask("Remove from switchboard?", body, "Remove", a);
            }
            Action::Pin(id) => {
                let mut cfg = self.cfg.clone();
                if let Some(p) = cfg.projects.iter_mut().find(|p| p.id == id) {
                    p.pinned = !p.pinned;
                    self.save(cfg, Saving::Update, desktop);
                }
            }
            Action::Browse(field) => {
                if let Some(folder) = shell::pick_folder(desktop.hwnd)
                    && let Some(editor) = &mut self.editor
                {
                    editor.set_field(field, folder.display().to_string());
                    if field == Field::Directory {
                        self.detect();
                    }
                }
            }
            Action::Detect => self.detect(),
            Action::Save => {
                if self.detecting.is_none()
                    && let Some(editor) = &self.editor
                {
                    let mut cfg = self.cfg.clone();
                    match editor.apply(&mut cfg) {
                        Ok(key) => self.save(cfg, Saving::Editor(key), desktop),
                        Err(e) => self.error(e),
                    }
                }
            }
            Action::Refresh => {
                self.send(Command::Refresh);
                self.feedback("Refreshing local processes…");
            }
            Action::ClearSearch => {
                self.search.clear();
                self.filter = 0;
                self.scroll = 0;
            }
            Action::Dismiss => self.feedback = None,
            Action::Select(item) => self.select(item),
            Action::More(item) => self.menu(item, desktop, false),
            Action::Control(target, op) => self.request_control(target, op),
            Action::ForceExternal(key) => {
                if self
                    .server(Key::External(key))
                    .is_some_and(Server::can_force_stop)
                {
                    let name = self.name(Key::External(key));
                    let pid = key.pid;
                    self.ask(
                        "Force stop an external process?",
                        format!("End “{name}” (PID {pid}) immediately? Only this process will be stopped. \
                        Its parent might start it again. Unsaved work may be lost."),
                        "Force stop",
                        a,
                    );
                }
            }
            Action::Tool(item, tool) => {
                if let Err(e) = self.tool(item, tool, desktop) {
                    self.error(e);
                }
            }
            Action::CloseInspector => self.deselect(),
            Action::ShowLogs(show) => {
                self.show_logs = show;
                if !show {
                    self.logs.expanded = false;
                }
            }
            Action::Pause => {
                if !self.logs.paused {
                    self.logs.scroll = desktop.track(Scroll::Output).map_or(0, |t| t.offset);
                }
                self.logs.paused = !self.logs.paused;
            }
            Action::Latest => self.logs.paused = false,
            Action::Expand => {
                self.logs.expanded = !self.logs.expanded;
                self.reveal_selection = true;
            }
            Action::Clear => self.ask(
                "Clear displayed logs?",
                "This clears the in-memory output for this session. The project keeps running.",
                "Clear logs",
                a,
            ),
            Action::CopyLogs => {
                let text = self
                    .logs
                    .matches
                    .iter()
                    .map(|&i| {
                        let l = &self.logs.lines[i];
                        format!("{}  {:?}  {}", l.time, l.stream, l.text)
                    })
                    .collect::<Vec<_>>()
                    .join("\r\n");
                if !text.is_empty() {
                    self.copy(desktop, &text);
                }
            }
            Action::CopyLine(id) => {
                if let Some(l) = self.logs.lines.iter().find(|l| l.id == id) {
                    self.copy(desktop, &l.text.clone());
                }
            }
            Action::Sort(sort) => {
                self.desc = if self.sort == sort {
                    !self.desc
                } else {
                    matches!(sort, Sort::Memory | Sort::Cpu | Sort::Uptime)
                };
                self.sort = sort;
                self.scroll = 0;
            }
            Action::Filter => {
                let entries = self
                    .filters()
                    .iter()
                    .enumerate()
                    .map(|(i, name)| Menu::item(*name, Action::SetFilter(i)))
                    .collect::<Vec<_>>();
                if let Some(Action::SetFilter(i)) = desktop.menu(&entries) {
                    self.filter = i;
                    self.scroll = 0;
                    self.deselect();
                }
            }
            _ => {
                if let Some(editor) = &mut self.editor
                    && self.saving.is_none()
                {
                    editor.edit(a, desktop);
                }
            }
        }
    }

    pub(super) fn prompt_exit(&mut self, active: usize) {
        let count = if active == 1 {
            "1 managed project is".to_owned()
        } else {
            format!("{active} managed projects are")
        };
        self.ask(
            "Exit switchboard?",
            format!(
                "{count} running. Keep running leaves a hidden output helper per project. \
                You’ll lose live logs and control. External processes are unaffected."
            ),
            "Stop and exit",
            Action::StopAndExit,
        );
    }

    fn request_control(&mut self, target: Target, op: Operation) {
        let action = Action::Control(target, op);
        match (target, op) {
            (Target::Project(id), Operation::Force(_)) => {
                let name = self.name(Key::Project(id));
                self.ask("Force stop this project?",
                    format!("End “{name}” and its managed child processes immediately? Unsaved work may be lost."),
                    "Force stop", action);
            }
            (Target::Project(_), _) | (_, Operation::Launch) => {
                self.send(Command::Control(target, op))
            }
            _ => {
                let subject = match target {
                    Target::Workspace(id) => {
                        format!("the workspace “{}”", self.name(Key::Workspace(id)))
                    }
                    _ => "all managed projects".into(),
                };
                let verb = if op == Operation::Restart {
                    "Restart"
                } else {
                    "Stop"
                };
                self.ask(
                    "Confirm session change",
                    format!(
                        "{verb} {subject}? Projects shared with other workspaces are affected too. \
                             External processes are left alone."
                    ),
                    verb,
                    action,
                );
            }
        }
    }

    fn ask(&mut self, title: &str, body: impl Into<String>, accept: &'static str, action: Action) {
        self.palette = None;
        self.prompt = Some(Prompt {
            title: title.into(),
            body: body.into(),
            accept,
            action,
        });
        self.set_focus = Some(Focus::Button(Action::Cancel));
        self.keyboard = true;
    }

    fn confirm(&mut self, a: Action, desktop: &mut Desktop) {
        match a {
            Action::Control(target, op) => self.send(Command::Control(target, op)),
            Action::ForceExternal(key) => self.send(Command::StopExternal(key)),
            Action::StopAndExit => self.exit(ExitPolicy::Stop, desktop),
            Action::Clear => {
                if let Some(Item {
                    key: Key::Project(id),
                    ..
                }) = self.selected
                    && let Some(run) = self.report.runs.get(&id)
                {
                    run.logs.clear();
                    self.logs = Logs::default();
                }
            }
            Action::Remove(key) => {
                let mut cfg = self.cfg.clone();
                match key {
                    Key::Project(id) => {
                        if self.report.active(id) {
                            return self.error("Stop this project before removing it.");
                        }
                        cfg.projects.retain(|p| p.id != id);
                        for w in &mut cfg.workspaces {
                            w.projects.retain(|p| *p != id);
                        }
                    }
                    Key::Workspace(id) => cfg.workspaces.retain(|w| w.id != id),
                    _ => return,
                }
                self.save(cfg, Saving::Update, desktop);
            }
            _ => (),
        }
    }

    fn detect(&mut self) {
        if self.detecting.is_some() {
            return;
        }
        if let Some(editor) = &self.editor
            && let Some(path) = editor.fields.get(&Field::Directory)
        {
            let path = std::path::PathBuf::from(path.trim());
            if !path.is_absolute() {
                return self.error("Choose a project folder first, or enter its full path.");
            }
            self.detecting = Some(path.clone());
            self.send(Command::Detect(path));
        }
    }

    fn open_editor(&mut self, editor: Editor, field: Option<Field>) {
        self.editor = Some(editor);
        self.feedback = None;
        self.set_focus = field.map(Focus::Field);
    }

    pub(super) fn navigate(&mut self, page: Page) {
        self.page = page;
        self.search.clear();
        self.scroll = 0;
        self.sort = if page == Page::Ports {
            Sort::Port
        } else {
            Sort::Name
        };
        self.desc = false;
        self.filter = 0;
        self.deselect();
    }

    pub(super) fn deselect(&mut self) {
        self.selected = None;
        self.reveal_selection = false;
        self.logs = Logs::default();
        self.show_logs = false;
    }

    pub(super) fn select(&mut self, item: Item) {
        if self.selected != Some(item) {
            self.deselect();
            self.selected = Some(item);
        }
        self.reveal_selection = true;
    }

    pub(super) fn locate(&mut self, item: Item) {
        let page = match item.key {
            _ if item.endpoint.is_some() => Page::Ports,
            Key::Workspace(_) => Page::Workspaces,
            Key::Project(_) => Page::Projects,
            Key::External(_) => Page::Running,
        };
        self.navigate(page);
        self.select(item);
    }

    fn tool(&mut self, i: Item, tool: Tool, desktop: &Desktop) -> Result<(), String> {
        let data = match tool {
            Tool::Browser => {
                let url = self
                    .address(i)
                    .ok_or("This project has no known local address.")?;
                return desktop.open(shell::Open::Url(url));
            }
            Tool::CopyUrl => self.address(i),
            Tool::CopyPid => self.pid(i).map(|p| p.to_string()),
            Tool::CopyPort => self.port(i).map(|p| p.to_string()),
            Tool::CopyPath => self.directory(i.key).map(|p| p.display().to_string()),
            Tool::Folder | Tool::Editor | Tool::Terminal => {
                let path = self
                    .directory(i.key)
                    .ok_or("The project folder is unavailable.")?
                    .to_owned();
                let open = match tool {
                    Tool::Editor => shell::Open::Editor(path, self.cfg.settings.editor.clone()),
                    Tool::Terminal => {
                        shell::Open::Terminal(path, self.cfg.settings.terminal.clone())
                    }
                    _ => shell::Open::Folder(path),
                };
                return desktop.open(open);
            }
        };
        self.copy(desktop, &data.ok_or("This value is no longer available.")?);
        Ok(())
    }

    fn copy(&mut self, desktop: &Desktop, text: &str) {
        match shell::copy(desktop.hwnd, text) {
            Ok(()) => self.feedback("Copied to clipboard."),
            Err(e) => self.error(e),
        }
    }
}
