use super::*;

const GUTTER: i32 = 24;
const TABLE_TOP: i32 = 156;
pub(super) const FOOTER: i32 = 34;

/// Positions shared by the headings, data cells and clickable row regions.
/// At laptop widths, reclaim some whitespace between numeric columns so the
/// project name and the Managed / External distinction remain legible.
pub(super) struct RunningColumns {
    pub address: i32,
    pub cpu: i32,
    pub memory: i32,
    pub uptime: i32,
}

impl RunningColumns {
    pub fn new(width: i32) -> Self {
        let shift = (832 - width).clamp(0, 56);
        Self {
            address: width - 602 + shift,
            cpu: width - 359 + shift / 2,
            memory: width - 250 + shift / 4,
            uptime: width - 145,
        }
    }

    pub fn cpu_width(&self) -> i32 {
        self.cpu - self.address - 166
    }
}

impl App {
    pub fn view(&mut self, w: i32, h: i32) -> Frame {
        let mut f = Frame::new(w, h, self);
        if let Some(editor) = &mut self.editor {
            editor.view(
                &mut f,
                &self.cfg,
                self.saving.is_some() || self.detecting.is_some(),
            );
        } else {
            self.navigation(&mut f);
            self.list(&mut f);
        }
        self.footer(&mut f);
        if let Some(p) = &mut self.palette {
            if let Some(Focus::Button(Action::PaletteResult(index))) = self.focus {
                p.index = index.min(p.items.len().saturating_sub(1));
            }
            p.view(&mut f);
        }
        if let Some(prompt) = &self.prompt {
            prompt.view(&mut f);
        }
        f.finish();
        f
    }

    fn navigation(&self, f: &mut Frame) {
        let c = f.c;
        f.fill(rect(0, 0, f.w, 52), c.bar);
        f.rule(0, 51, f.w);
        let mut x = 14;
        for (page, width) in Page::ALL.into_iter().zip([105, 102, 126, 83]) {
            let a = Action::Page(page);
            let area = rect(x, 8, width, 35);
            let active = self.page == page;
            if f.hot_at(a, area) {
                f.panel(area, 5, c.hover, None);
            }
            let fg = if active { c.text } else { c.sub };
            f.icon(rect(x + 8, 8, 22, 35), page.icon(), 16, fg);
            f.text(
                rect(x + 36, 7, width - 40, 36),
                page.title(),
                Font::Medium,
                fg,
            );
            if active {
                f.fill(rect(x + 10, 49, width - 20, 2), c.text);
            }
            f.target(
                area,
                a,
                format!("{}  ·  Ctrl+{}", page.title(), page as usize + 1),
            );
            x += width;
        }
        let x = f.w - 236;
        let area = rect(x, 9, 172, 33);
        if f.hot(Action::Palette) {
            f.panel(area, 5, c.hover, None);
        }
        f.icon(rect(x + 7, 9, 22, 33), icon::COMMAND, 15, c.sub);
        f.text(rect(x + 34, 8, 76, 34), "Commands", Font::Medium, c.sub);
        f.panel(rect(x + 117, 15, 44, 21), 4, c.bg, Some(c.edge));
        f.label(
            rect(x + 117, 14, 44, 21),
            "Ctrl K",
            Font::Small,
            c.sub,
            Align::Center,
        );
        f.target(area, Action::Palette, "Open command palette  ·  Ctrl+K");
        f.fill(rect(f.w - 57, 16, 1, 19), c.edge);
        f.tool(
            f.w - 47,
            11,
            Action::Settings,
            icon::SETTINGS,
            "Settings  ·  Ctrl+,",
        );
    }

    fn toolbar(&self, f: &mut Frame) {
        let c = f.c;
        let (title, action, label, bw) = match self.page {
            Page::Running => ("Running projects", Action::NewProject, "Add project", 130),
            Page::Projects => ("Saved projects", Action::NewProject, "Add project", 130),
            Page::Workspaces => ("Workspaces", Action::NewWorkspace, "New workspace", 156),
            Page::Ports => ("Listening ports", Action::Refresh, "Refresh", 102),
        };
        let right = f.w - GUTTER;
        let x = right - bw;
        let refresh = self.page == Page::Ports;
        let glyph = if refresh { icon::REFRESH } else { icon::ADD };
        f.button(
            rect(x, 72, bw, 33),
            action,
            glyph,
            label,
            if refresh {
                Style::Outline
            } else {
                Style::Primary
            },
        );
        let filter = matches!(self.page, Page::Running | Page::Projects | Page::Ports);
        if filter {
            let r = rect(x - 45, 72, 36, 33);
            f.button(
                r,
                Action::Filter,
                icon::FILTER,
                "Filter projects",
                if self.filter != 0 {
                    Style::Primary
                } else {
                    Style::Outline
                },
            );
        }
        let end = if filter { x - 53 } else { x - 9 };
        let sw = (f.w / 4 + 20).clamp(208, 316);
        let hint = if self.page == Page::Workspaces {
            "Search workspaces"
        } else {
            "Search project, port or PID"
        };
        f.input(
            rect(end - sw, 72, sw, 33),
            Field::Search,
            "Filter list  ·  Ctrl+F",
            &self.search,
            hint,
            false,
        );
        f.text(
            rect(GUTTER, 66, end - sw - GUTTER - 10, 42),
            title,
            Font::Title,
            c.text,
        );
    }

    fn footer(&self, f: &mut Frame) {
        let c = f.c;
        let y = f.h - FOOTER;
        f.fill(rect(0, y, f.w, FOOTER), c.bar);
        f.rule(0, y, f.w);
        let warning = self.report.snapshot.warnings.first();
        let text = if self.exiting {
            Some(("Waiting for managed projects to exit…", false))
        } else if self.detecting.is_some() {
            Some(("Reading project files…", false))
        } else if let Some(message) = &self.feedback {
            Some((message.text.as_str(), message.error))
        } else {
            warning.map(|s| (s.as_str(), true))
        };
        if let Some((text, error)) = text {
            let color = if error { c.red } else { c.sub };
            f.icon(
                rect(19, y, 20, FOOTER),
                if error { icon::ERROR } else { icon::INFO },
                14,
                color,
            );
            f.text(rect(46, y, f.w - 111, FOOTER), text, Font::Small, color);
            if self.feedback.is_some() {
                f.target(rect(14, y + 1, f.w - 67, FOOTER - 2), Action::Dismiss, text);
                f.tool(f.w - 43, y + 2, Action::Dismiss, icon::CLOSE, "Dismiss");
            }
        } else if self.editor.is_some() {
            f.text(
                rect(GUTTER, y, f.w - 48, FOOTER),
                "Ctrl+S to save     ·     Esc to cancel",
                Font::Small,
                c.soft,
            );
        } else {
            let managed = self.report.managed_count();
            let count = self.count();
            let info = if !self.loaded {
                "Checking local processes…".into()
            } else if self.filter != 0 {
                format!("Filter active    ·    {}", self.filters()[self.filter])
            } else {
                format!("{managed} managed    ·    {} external", count - managed)
            };
            f.panel(
                rect(GUTTER, y + 14, 7, 7),
                4,
                if count > 0 { c.green } else { c.soft },
                None,
            );
            f.text(
                rect(GUTTER + 16, y, f.w - 300, FOOTER),
                info,
                Font::Small,
                c.sub,
            );
            let a = Action::Refresh;
            let refresh = rect(f.w - 176, y + 1, 158, FOOTER - 2);
            let col = if f.hot_at(a, refresh) {
                c.accent
            } else {
                c.soft
            };
            f.label(
                rect(f.w - 261, y, 211, FOOTER),
                format!("Refresh every {} s", self.cfg.settings.refresh),
                Font::Small,
                col,
                Align::Right,
            );
            f.icon(rect(f.w - 45, y, 22, FOOTER), icon::REFRESH, 13, col);
            f.target(refresh, a, "Refresh now  ·  F5");
        }
    }

    fn list(&mut self, f: &mut Frame) {
        let items = self.items();
        self.toolbar(f);
        let c = f.c;
        let bottom = f.h - FOOTER;
        if !self.loaded || items.is_empty() {
            self.empty(f, bottom);
            return;
        }
        let rowsize = if self.page == Page::Ports { 39 } else { 58 };
        let selected = self.selected.filter(|item| items.contains(item));
        let height = if selected.is_none() {
            0
        } else if self.logs.expanded && self.show_logs {
            bottom - TABLE_TOP - rowsize
        } else {
            ((bottom - TABLE_TOP) * 46 / 100)
                .clamp(216, 326)
                .min(bottom - TABLE_TOP - rowsize)
        };
        let visible = ((bottom - height - TABLE_TOP) / rowsize).max(1) as usize;
        // Opening the inspector or expanding output can itself reduce the
        // number of available rows. Scroll only for an explicit selection.
        if std::mem::take(&mut self.reveal_selection)
            && let Some(index) =
                selected.and_then(|selected| items.iter().position(|&i| i == selected))
        {
            self.scroll = self
                .scroll
                .min(index)
                .max((index + 1).saturating_sub(visible));
        }
        self.scroll = self.scroll.min(items.len().saturating_sub(visible));
        self.headers(f);
        for (n, item) in items.iter().skip(self.scroll).take(visible).enumerate() {
            let area = rect(0, TABLE_TOP + n as i32 * rowsize, f.w, rowsize);
            let a = Action::Select(*item);
            if selected == Some(*item) {
                f.fill(area, c.selected);
            } else if f.hot(a) {
                f.fill(area, c.hover);
            }
            self.row(f, area, *item);
            f.rule(GUTTER, area.bottom() - 1, f.w - GUTTER * 2);
        }
        f.track(
            rect(0, TABLE_TOP, f.w, bottom - height - TABLE_TOP),
            Scroll::List,
            items.len(),
            visible,
            self.scroll,
        );
        if let Some(item) = selected {
            self.inspector(f, item, rect(0, bottom - height, f.w, height));
        }
    }

    fn empty(&self, f: &mut Frame, bottom: i32) {
        let c = f.c;
        f.rule(GUTTER, 122, f.w - GUTTER * 2);
        let filtered = self.filter != 0 || !self.search.trim().is_empty();
        let (title, note, cta) = if !self.loaded {
            (
                "Looking for local servers…",
                "Reading Windows process and TCP listener information.",
                None,
            )
        } else if filtered {
            (
                "No matches",
                "Try a different name, port or process ID.",
                Some(("Clear filters", Action::ClearSearch)),
            )
        } else {
            match self.page {
                Page::Running if !self.cfg.projects.is_empty() => (
                    "No projects running",
                    "Start a saved project here or launch a server from your terminal.",
                    Some(("View projects", Action::Page(Page::Projects))),
                ),
                Page::Running => (
                    "No projects running",
                    "Start a server in your terminal or add a project to launch it here.",
                    Some(("Add project", Action::NewProject)),
                ),
                Page::Projects => (
                    "No saved projects",
                    "Choose a folder to review its launch commands. Nothing runs when you add it.",
                    Some(("Add project", Action::NewProject)),
                ),
                Page::Workspaces if self.cfg.projects.is_empty() => (
                    "Start with a project",
                    "Add the projects you want to run together, then create a workspace.",
                    Some(("Add project", Action::NewProject)),
                ),
                Page::Workspaces => (
                    "No workspaces yet",
                    "Group saved projects and set their launch order.",
                    Some(("New workspace", Action::NewWorkspace)),
                ),
                Page::Ports => (
                    "No listeners found",
                    "Refresh to check for local TCP listeners.",
                    Some(("Refresh", Action::Refresh)),
                ),
            }
        };
        let y = (bottom + 122) / 2 - 83;
        f.icon(
            rect(0, y, f.w, 38),
            if filtered {
                icon::SEARCH
            } else {
                self.page.icon()
            },
            29,
            c.soft,
        );
        f.label(
            rect(0, y + 48, f.w, 26),
            title,
            Font::Strong,
            c.text,
            Align::Center,
        );
        f.label(
            rect(GUTTER, y + 78, f.w - GUTTER * 2, 22),
            note,
            Font::Text,
            c.sub,
            Align::Center,
        );
        if let Some((name, a)) = cta {
            f.button(
                rect((f.w - 146) / 2, y + 119, 146, 34),
                a,
                "",
                name,
                Style::Outline,
            );
        }
    }

    fn headers(&self, f: &mut Frame) {
        let c = f.c;
        f.fill(rect(0, 122, f.w, 34), c.bar);
        f.rule(0, 122, f.w);
        f.rule(0, 155, f.w);
        let w = f.w;
        let mut col = |x, width, sort, name: &str, right: bool| {
            let a = Action::Sort(sort);
            let color = if f.hot(a) { c.text } else { c.sub };
            let r = rect(x, 123, width, 32);
            f.label(
                r,
                name,
                Font::Small,
                color,
                if right { Align::Right } else { Align::Left },
            );
            if self.sort == sort {
                let dx = if right {
                    x + width - name.len() as i32 * 7 - 20
                } else {
                    x + name.len() as i32 * 7 + 6
                };
                f.icon(
                    rect(dx, 123, 14, 32),
                    if self.desc { icon::DOWN } else { icon::UP },
                    10,
                    color,
                );
            }
            f.target(r, a, format!("Sort by {name}"));
        };
        match self.page {
            Page::Running => {
                let columns = RunningColumns::new(w);
                col(
                    GUTTER,
                    columns.address - GUTTER - 14,
                    Sort::Name,
                    "Project",
                    false,
                );
                col(columns.address, 166, Sort::Port, "Local address", false);
                col(
                    columns.address + 166,
                    columns.cpu_width(),
                    Sort::Cpu,
                    "CPU",
                    true,
                );
                col(
                    columns.cpu + 5,
                    columns.memory - columns.cpu - 5,
                    Sort::Memory,
                    "Memory",
                    true,
                );
                col(
                    columns.memory + 5,
                    columns.uptime - columns.memory - 5,
                    Sort::Uptime,
                    "Uptime",
                    true,
                );
            }
            Page::Projects => {
                col(GUTTER, w - 525, Sort::Name, "Project", false);
                col(w - 459, 132, Sort::Runtime, "Runtime", false);
                col(w - 316, 89, Sort::Port, "Port", false);
                col(w - 224, 113, Sort::Status, "Status", false);
            }
            Page::Workspaces => {
                col(GUTTER, w - 528, Sort::Name, "Workspace", false);
                col(w - 258, 123, Sort::Status, "Status", false);
            }
            Page::Ports => {
                col(GUTTER, 82, Sort::Port, "Port", false);
                col(283, w - 624, Sort::Name, "Project", false);
                col(w - 312, 115, Sort::Runtime, "Runtime", false);
                col(w - 186, 73, Sort::Pid, "PID", true);
                f.text(rect(113, 123, 166, 32), "Bound address", Font::Small, c.sub);
            }
        }
    }
}

pub(super) fn duration(t: Option<std::time::Duration>) -> String {
    let Some(t) = t.map(|d| d.as_secs()) else {
        return "—".into();
    };
    match t {
        0..60 => format!("{t}s"),
        60..3600 => format!("{}m {}s", t / 60, t % 60),
        3600..86400 => format!("{}h {}m", t / 3600, t / 60 % 60),
        _ => format!("{}d {}h", t / 86400, t / 3600 % 24),
    }
}

pub(super) fn memory(bytes: Option<u64>) -> String {
    match bytes {
        Some(n) if n >= 1_073_741_824 => format!("{:.2} GB", n as f64 / 1_073_741_824.0),
        Some(n) => format!("{:.1} MB", n as f64 / 1_048_576.0),
        None => "—".into(),
    }
}

pub(super) fn glyph(runtime: &str) -> &'static str {
    let name = runtime.to_lowercase();
    if name.contains("python") || name.contains("django") || name.contains("flask") {
        icon::COMMAND
    } else if name.contains("node")
        || name.contains("vite")
        || name.contains("next")
        || name.contains("web")
        || name.contains("react")
    {
        icon::GLOBE
    } else if name.contains("cargo") || name.contains("rust") || name.contains("package") {
        icon::PACKAGE
    } else if name.contains("api") || name.contains("server") {
        icon::PORT
    } else if name.contains("worker") {
        icon::SETTINGS
    } else if name.contains("app") {
        icon::GRID
    } else {
        icon::CODE
    }
}
