use super::*;

impl App {
    pub fn context(&mut self, a: Action, desktop: &mut Desktop) {
        if let Action::More(i) | Action::Select(i) | Action::Tool(i, _) = a {
            self.menu(i, desktop, true);
        }
    }

    pub(super) fn menu(&mut self, i: Item, desktop: &mut Desktop, at_cursor: bool) {
        let mut entries = vec![Menu::Label(self.name(i.key).to_owned())];
        let mut tool = |label: &str, t| entries.push(Menu::item(label, Action::Tool(i, t)));
        if self.address(i).is_some() {
            tool("Open in browser", Tool::Browser);
            tool("Copy local URL", Tool::CopyUrl);
        }
        if self.port(i).is_some() {
            tool("Copy port", Tool::CopyPort);
        }
        if self.pid(i).is_some() {
            tool("Copy PID", Tool::CopyPid);
        }
        if self.directory(i.key).is_some() {
            tool("Open folder", Tool::Folder);
            tool("Copy folder path", Tool::CopyPath);
            tool("Open in editor", Tool::Editor);
            tool("Open terminal here", Tool::Terminal);
        }
        if let Some(server) = self.server(i.key)
            && server.endpoints.len() > 1
            && i.endpoint.is_none()
        {
            let addresses = server
                .endpoints
                .iter()
                .map(|&endpoint| {
                    let i = Item {
                        key: i.key,
                        endpoint: Some(endpoint),
                    };
                    Menu::Group(
                        endpoint.url(),
                        vec![
                            Menu::item("Open in browser", Action::Tool(i, Tool::Browser)),
                            Menu::item("Copy URL", Action::Tool(i, Tool::CopyUrl)),
                            Menu::item("Copy port", Action::Tool(i, Tool::CopyPort)),
                        ],
                    )
                })
                .collect();
            entries.push(Menu::Group("All addresses".into(), addresses));
        }
        entries.push(Menu::item("View details", Action::Select(i)));
        match i.key {
            Key::External(k) => {
                if self.server(i.key).is_some_and(Server::can_force_stop) {
                    entries.push(Menu::Rule);
                    entries.push(Menu::item(
                        "Force stop external process…",
                        Action::ForceExternal(k),
                    ));
                }
            }
            Key::Project(id) | Key::Workspace(id) => {
                let project = matches!(i.key, Key::Project(_));
                let target = if project {
                    Target::Project(id)
                } else {
                    Target::Workspace(id)
                };
                let active = if project {
                    self.report.active(id)
                } else {
                    self.workspace(id)
                        .is_some_and(|w| w.projects.iter().any(|id| self.report.active(*id)))
                };
                entries.push(Menu::Rule);
                if !active || !project {
                    entries.push(Menu::item(
                        "Launch",
                        Action::Control(target, Operation::Launch),
                    ));
                }
                if active {
                    entries.push(Menu::item(
                        "Restart",
                        Action::Control(target, Operation::Restart),
                    ));
                    entries.push(Menu::item("Stop", Action::Control(target, Operation::Stop)));
                    if project && let Some(run) = self.report.runs.get(&id) {
                        entries.push(Menu::item(
                            "Force stop…",
                            Action::Control(target, Operation::Force(run.instance)),
                        ));
                    }
                }
                entries.push(Menu::Rule);
                entries.push(Menu::item("Edit…", Action::Edit(i.key)));
                if project {
                    entries.push(Menu::item(
                        if self.pinned(i.key) {
                            "Unpin"
                        } else {
                            "Pin to top"
                        },
                        Action::Pin(id),
                    ));
                    entries.push(Menu::item("Duplicate…", Action::Duplicate(id)));
                }
                if !active || !project {
                    entries.push(Menu::item("Remove…", Action::Remove(i.key)));
                }
            }
        }
        let choice = if at_cursor {
            Menu::choose(desktop.hwnd, &entries, None)
        } else {
            desktop.menu(&entries)
        };
        if let Some(a) = choice {
            if a == Action::Select(i)
                && (matches!((self.page, i.key), (Page::Workspaces, Key::Project(_)))
                    || (self.page != Page::Ports && i.endpoint.is_some()))
            {
                self.locate(i);
            } else {
                self.action(a, desktop);
            }
        }
    }

    pub fn tray_menu(&self) -> Vec<Menu> {
        let mut items = vec![
            Menu::item("Open switchboard", Action::Reveal),
            Menu::item("Commands…", Action::Palette),
            Menu::Rule,
        ];
        let active = self
            .cfg
            .projects
            .iter()
            .filter(|p| self.report.active(p.id))
            .map(|p| Key::Project(p.id))
            .chain(
                self.report
                    .snapshot
                    .external
                    .iter()
                    .filter(|s| s.is_dev)
                    .map(|s| Key::External(s.key)),
            )
            .map(|key| Menu::item(self.name(key), Action::Locate(key.into())))
            .collect::<Vec<_>>();
        let count = format!("{} running", active.len());
        items.push(if active.is_empty() {
            Menu::Label(count)
        } else {
            Menu::Group(count, active)
        });
        let idle = self
            .cfg
            .projects
            .iter()
            .filter(|p| !self.report.active(p.id))
            .map(|p| {
                Menu::item(
                    &p.name,
                    Action::Control(Target::Project(p.id), Operation::Launch),
                )
            })
            .collect::<Vec<_>>();
        if !idle.is_empty() {
            items.push(Menu::Group("Launch project".into(), idle));
        }
        if !self.cfg.workspaces.is_empty() {
            items.push(Menu::Group(
                "Launch workspace".into(),
                self.cfg
                    .workspaces
                    .iter()
                    .map(|w| {
                        Menu::item(
                            &w.name,
                            Action::Control(Target::Workspace(w.id), Operation::Launch),
                        )
                    })
                    .collect(),
            ));
        }
        if self.report.managed_count() > 0 {
            items.push(Menu::item(
                "Stop managed projects…",
                Action::Control(Target::All, Operation::Stop),
            ));
        }
        items.extend([
            Menu::Rule,
            Menu::item("Settings", Action::Settings),
            Menu::item("Exit", Action::Quit),
        ]);
        items
    }
}
