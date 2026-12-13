use super::*;

pub(super) struct Choice {
    label: String,
    detail: String,
    glyph: &'static str,
    pub action: Action,
    score: i64,
}

impl App {
    pub(super) fn choices(&self, query: &str) -> Vec<Choice> {
        let q = query.trim().to_lowercase();
        let mut items = Vec::new();
        let mut add = |label: String, detail: String, extra: &str, glyph, action| {
            let score = if q.is_empty() {
                Some(0)
            } else {
                let text = format!("{label} {detail} {extra}").to_lowercase();
                fuzzy(&q, &text)
            };
            if let Some(score) = score {
                items.push(Choice {
                    label,
                    detail,
                    glyph,
                    action,
                    score,
                });
            }
        };
        let mut keys = self
            .cfg
            .projects
            .iter()
            .map(|p| Key::Project(p.id))
            .chain(
                self.report
                    .snapshot
                    .external
                    .iter()
                    .filter(|s| s.is_dev)
                    .map(|s| Key::External(s.key)),
            )
            .collect::<Vec<_>>();
        keys.sort_by_key(|&key| (!self.phase(key).active(), !self.pinned(key)));
        for key in keys {
            let i = Item::from(key);
            let name = self.name(key);
            let extra = self.searchable(i);
            let phase = self.phase(key);
            let hint = format!("{} · {}", self.runtime(i), phase.label());
            if let Key::Project(id) = key
                && !phase.active()
            {
                add(
                    format!("Launch {name}"),
                    hint.clone(),
                    &extra,
                    icon::PLAY,
                    Action::Control(Target::Project(id), Operation::Launch),
                );
            }
            if phase.active()
                && let Some(url) = self.address(i)
            {
                add(
                    format!("Open {name}"),
                    short_url(&url),
                    &extra,
                    icon::GLOBE,
                    Action::Tool(i, Tool::Browser),
                );
            }
            add(name.into(), hint, &extra, icon::INFO, Action::Select(i));
            if let Key::Project(id) = key
                && phase.active()
            {
                add(
                    format!("Restart {name}"),
                    "Managed".into(),
                    &extra,
                    icon::REFRESH,
                    Action::Control(Target::Project(id), Operation::Restart),
                );
                add(
                    format!("Stop {name}"),
                    "Managed".into(),
                    &extra,
                    icon::STOP,
                    Action::Control(Target::Project(id), Operation::Stop),
                );
            }
            if self.directory(key).is_some() {
                add(
                    format!("Open folder · {name}"),
                    "File Explorer".into(),
                    &extra,
                    icon::FOLDER,
                    Action::Tool(i, Tool::Folder),
                );
                add(
                    format!("Edit files · {name}"),
                    "Editor".into(),
                    &extra,
                    icon::CODE,
                    Action::Tool(i, Tool::Editor),
                );
                add(
                    format!("Open terminal · {name}"),
                    "Terminal".into(),
                    &extra,
                    icon::COMMAND,
                    Action::Tool(i, Tool::Terminal),
                );
            }
        }
        for ws in &self.cfg.workspaces {
            let extra = self.searchable(Key::Workspace(ws.id).into());
            for (op, label, ic) in [
                (Operation::Launch, "Launch", icon::PLAY),
                (Operation::Restart, "Restart", icon::REFRESH),
                (Operation::Stop, "Stop", icon::STOP),
            ] {
                if op == Operation::Launch || ws.projects.iter().any(|id| self.report.active(*id)) {
                    add(
                        format!("{label} {}", ws.name),
                        "Workspace".into(),
                        &extra,
                        ic,
                        Action::Control(Target::Workspace(ws.id), op),
                    );
                }
            }
        }
        for page in Page::ALL {
            add(
                format!("Go to {}", page.title()),
                format!("Ctrl+{}", page as usize + 1),
                "",
                page.icon(),
                Action::Page(page),
            );
        }
        add(
            "Add project".into(),
            "Ctrl+N".into(),
            "",
            icon::ADD,
            Action::NewProject,
        );
        add(
            "New workspace".into(),
            "".into(),
            "",
            icon::LAYERS,
            Action::NewWorkspace,
        );
        add(
            "Settings".into(),
            "Ctrl+,".into(),
            "preferences",
            icon::SETTINGS,
            Action::Settings,
        );
        add(
            "Exit switchboard".into(),
            "Ctrl+Q".into(),
            "quit",
            icon::CLOSE,
            Action::Quit,
        );
        if self.report.managed_count() > 0 {
            add(
                "Stop all managed projects".into(),
                "".into(),
                "",
                icon::STOP,
                Action::Control(Target::All, Operation::Stop),
            );
        }
        for (key, s) in self
            .report
            .snapshot
            .external
            .iter()
            .map(|s| (Key::External(s.key), s))
            .chain(
                self.report
                    .snapshot
                    .managed
                    .iter()
                    .map(|(&id, s)| (Key::Project(id), s)),
            )
        {
            for &e in &s.endpoints {
                let i = Item {
                    key,
                    endpoint: Some(e),
                };
                add(
                    format!("Port {} · {}", e.port, self.name(key)),
                    format!("PID {}", e.pid),
                    &self.searchable(i),
                    icon::PORT,
                    Action::Select(i),
                );
            }
        }
        if !q.is_empty() {
            items.sort_by_key(|c| std::cmp::Reverse(c.score));
        }
        items
    }

    pub(super) fn filter_commands(&mut self, query: String) {
        let items = self.choices(&query);
        self.palette = Some(Palette {
            query,
            items,
            ..Default::default()
        });
    }

    pub(super) fn refresh_palette(&mut self) {
        let Some(mut palette) = self.palette.take() else {
            return;
        };
        let previous = palette.items.get(palette.index).map(|choice| choice.action);
        palette.items = self.choices(&palette.query);
        palette.index = palette
            .items
            .iter()
            .position(|choice| Some(choice.action) == previous)
            .unwrap_or(0);
        if matches!(self.focus, Some(Focus::Button(Action::PaletteResult(_)))) {
            self.set_focus = Some(if palette.items.is_empty() {
                Focus::Field(Field::Command)
            } else {
                Focus::Button(Action::PaletteResult(palette.index))
            });
        }
        self.palette = Some(palette);
    }
}

// Show the local origin, never a possibly sensitive query string or path.
fn short_url(url: &str) -> String {
    url.split_once("://")
        .map_or(url, |p| p.1)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .into()
}

fn fuzzy(q: &str, text: &str) -> Option<i64> {
    let mut total = 0;
    for word in q.split_whitespace() {
        if let Some(i) = text.find(word) {
            total += 800 - word.len() as i64 - i as i64 + if i == 0 { 200 } else { 0 };
            continue;
        }
        let mut chars = text.chars().enumerate();
        let mut prev = None;
        for c in word.chars() {
            let (idx, _) = chars.find(|(_, ch)| *ch == c)?;
            if let Some(old) = prev {
                total += if idx == old + 1 {
                    16
                } else {
                    old as i64 - idx as i64
                };
            } else {
                total -= idx as i64;
            }
            prev = Some(idx);
        }
    }
    Some(total)
}

impl Palette {
    pub(super) fn view(&mut self, f: &mut Frame) {
        let c = f.c;
        let width = (f.w - 108).clamp(460, 644);
        let capacity = ((f.h - 191) / 43).clamp(4, 9) as usize;
        let visible = capacity.min(self.items.len().max(2));
        let height = 96 + visible as i32 * 43;
        let (x, y) = ((f.w - width) / 2, (f.h - 96 - capacity as i32 * 43) / 3);
        let area = rect(x, y, width, height);
        self.bounds = area;
        f.overlay(area);
        f.input(
            rect(x + 12, y + 11, width - 24, 38),
            Field::Command,
            "Commands",
            &self.query,
            "Search commands, projects, ports or PIDs",
            false,
        );
        let start = y + 59;
        if self.index < self.offset {
            self.offset = self.index;
        }
        if self.index >= self.offset + visible {
            self.offset = self.index + 1 - visible;
        }
        self.offset = self.offset.min(self.items.len().saturating_sub(visible));
        for (i, choice) in self
            .items
            .iter()
            .enumerate()
            .skip(self.offset)
            .take(visible)
        {
            let a = Action::PaletteResult(i);
            let row = rect(
                x + 10,
                start + (i - self.offset) as i32 * 43,
                width - 23,
                41,
            );
            if i == self.index {
                f.panel(row, 5, c.selected, None);
            } else if f.hot(a) {
                f.panel(row, 5, c.hover, None);
            }
            f.icon(rect(row.x + 9, row.y, 25, row.h), choice.glyph, 16, c.sub);
            f.text(
                rect(row.x + 45, row.y, row.w - 252, row.h),
                &choice.label,
                Font::Text,
                c.text,
            );
            f.label(
                rect(row.right() - 200, row.y, 186, row.h),
                &choice.detail,
                Font::Small,
                c.sub,
                Align::Right,
            );
            f.target(row, a, format!("{} · {}", choice.label, choice.detail));
        }
        if self.items.is_empty() {
            f.label(
                rect(x, start, width, 80),
                "No matching commands",
                Font::Text,
                c.sub,
                Align::Center,
            );
        }
        let bottom = y + height - 37;
        f.rule(x + 1, bottom, width - 2);
        f.text(
            rect(x + 23, bottom, width - 94, 37),
            "Arrow keys to navigate     ·     Enter to run     ·     Esc to close",
            Font::Small,
            c.soft,
        );
        f.track(
            rect(x, start, width, visible as i32 * 43),
            Scroll::Palette,
            self.items.len(),
            visible,
            self.offset,
        );
    }
}

impl Prompt {
    pub(super) fn view(&self, f: &mut Frame) {
        let c = f.c;
        let (w, h) = (506, 214);
        let (x, y) = ((f.w - w) / 2, (f.h - h) / 2);
        f.overlay(rect(x, y, w, h));
        f.text(
            rect(x + 23, y + 17, w - 46, 31),
            &self.title,
            Font::Strong,
            c.text,
        );
        f.label(
            rect(x + 23, y + 59, w - 46, 80),
            &self.body,
            Font::Text,
            c.sub,
            Align::Wrap,
        );
        let bottom = y + h - 55;
        let exit = self.action == Action::StopAndExit;
        let danger = matches!(
            self.action,
            Action::Remove(_) | Action::ForceExternal(_) | Action::Control(_, Operation::Force(_))
        );
        f.button(
            rect(x + if exit { 77 } else { 229 }, bottom, 91, 33),
            Action::Cancel,
            "",
            "Cancel",
            Style::Outline,
        );
        if exit {
            f.button(
                rect(x + 177, bottom, 143, 33),
                Action::LeaveRunning,
                "",
                "Keep running",
                Style::Outline,
            );
        }
        f.button(
            rect(x + 330, bottom, 153, 33),
            Action::Confirm,
            "",
            self.accept,
            if danger {
                Style::Danger
            } else {
                Style::Primary
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_prefers_literal_and_matches_disjoint_words() {
        assert!(fuzzy("api", "api service") > fuzzy("api", "a project index"));
        assert!(fuzzy("api rst", "restart local api").is_some());
        assert_eq!(fuzzy("rst 31", "run test 3000"), None);
        assert!(fuzzy("űz", "űrlap üzem").is_some());
    }
}
