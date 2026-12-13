use super::*;
use switchboard::runtime::Stream;

impl App {
    pub(super) fn inspector(&mut self, f: &mut Frame, item: Item, r: Rect) {
        let c = f.c;
        let y = r.y;
        let w = f.w;
        let key = item.key;
        f.fill(r, c.bar);
        f.fill(rect(0, y, w, 1), c.edge);
        let is_ws = matches!(key, Key::Workspace(_));
        let can_log = matches!(key, Key::Project(_));
        let logs = can_log && self.show_logs;
        let mut tab = |x, width, active: bool, action, label: &str| {
            let color = if active || f.hot(action) {
                c.text
            } else {
                c.soft
            };
            f.text(rect(x, y, width, 45), label, Font::Medium, color);
            if active {
                f.fill(rect(x, y + 42, width - 10, 2), c.text);
            }
            f.target(rect(x - 3, y + 3, width + 4, 39), action, label);
        };
        tab(
            24,
            if is_ws { 111 } else { 54 },
            !logs,
            Action::ShowLogs(false),
            if is_ws { "Launch order" } else { "Details" },
        );
        if can_log {
            tab(94, 41, logs, Action::ShowLogs(true), "Logs");
        }
        let name_x = if can_log {
            151
        } else if is_ws {
            150
        } else {
            95
        };
        f.text(
            rect(name_x, y, w - name_x - 338, 45),
            self.name(key),
            Font::Strong,
            c.text,
        );
        if is_ws {
            f.button(
                rect(w - 162, y + 8, 101, 29),
                Action::Edit(key),
                icon::EDIT,
                "Edit",
                Style::Outline,
            );
        } else if logs {
            f.tool(
                w - 84,
                y + 7,
                Action::Expand,
                if self.logs.expanded {
                    icon::COLLAPSE
                } else {
                    icon::EXPAND
                },
                "Expand or restore logs",
            );
        } else if self.directory(key).is_some() {
            for (dx, tool, ic, label) in [
                (184, Tool::Folder, icon::FOLDER, "Open folder"),
                (152, Tool::Editor, icon::CODE, "Open in editor"),
                (120, Tool::Terminal, icon::COMMAND, "Open terminal"),
            ] {
                f.tool(w - dx, y + 7, Action::Tool(item, tool), ic, label);
            }
            if can_log {
                f.tool(w - 85, y + 7, Action::Edit(key), icon::EDIT, "Edit project");
            }
        }
        f.tool(
            w - 51,
            y + 7,
            Action::CloseInspector,
            icon::CLOSE,
            "Close details  ·  Esc",
        );
        f.rule(0, y + 44, w);
        let area = rect(0, y + 45, w, r.h - 45);
        if logs {
            self.output(f, area);
        } else if let Key::Workspace(id) = key {
            self.members(f, area, id);
        } else {
            self.details(f, area, item);
        }
    }

    fn details(&self, f: &mut Frame, r: Rect, item: Item) {
        let c = f.c;
        let w = f.w;
        let top = r.y + 9;
        let key = item.key;
        let server = self.server(key);
        let phase = self.phase(key);
        let name = if matches!(key, Key::External(_)) {
            "External"
        } else {
            "Managed"
        };
        let count = server.map(|s| s.pids.len()).unwrap_or(0);
        let pid = self.pid(item);
        let project = match key {
            Key::Project(id) => self.project(id),
            _ => None,
        };
        let program = if let Some(e) = item.endpoint {
            server
                .and_then(|s| s.owner_command(e.pid))
                .map(String::from)
        } else if let Some(p) = project {
            Some(
                self.report
                    .runs
                    .get(&p.id)
                    .filter(|r| r.phase.active())
                    .map_or_else(|| p.command_preview(), |r| r.preview.clone()),
            )
        } else {
            server.and_then(|s| s.command.clone())
        };
        let path = self.directory(key);
        let status = format!("{name}  ·  {}", phase.label());
        let mut value = |x, y, label: &str, content: &str, width, align| {
            f.text(rect(x, y, 94, 28), label, Font::Small, c.soft);
            f.label(
                rect(x + 96, y, width - 96, 28),
                content,
                Font::Text,
                c.text,
                align,
            );
        };
        let col = w * 62 / 100;
        let middle = col + 18;
        let rw = w - middle - 24;
        value(24, top, "Status", &status, col - 54, Align::Left);
        value(
            24,
            top + 29,
            "Folder",
            &path
                .map(|p| self.visible_path(p))
                .unwrap_or_else(|| "Unavailable".into()),
            col - 76,
            Align::Path,
        );
        value(
            24,
            top + 58,
            "Command",
            program.as_deref().unwrap_or("Unavailable"),
            col - 54,
            Align::Path,
        );
        let exe = server
            .and_then(|s| s.owner_exe(pid?))
            .map(|p| self.visible_path(p));
        value(
            24,
            top + 87,
            "Executable",
            exe.as_deref().unwrap_or("—"),
            col - 54,
            Align::Path,
        );
        let up = list::duration(server.and_then(|s| s.uptime));
        let process = if count > 0 {
            format!("{count}   ·   Up {up}")
        } else {
            "—".into()
        };
        value(middle, top, "Processes", &process, rw, Align::Left);
        value(
            middle,
            top + 29,
            "PID",
            &pid.map(|n| n.to_string()).unwrap_or_else(|| "—".into()),
            rw - 26,
            Align::Left,
        );
        value(
            middle,
            top + 58,
            "CPU",
            &server
                .and_then(|s| s.cpu)
                .map(|n| format!("{n:.1}%"))
                .unwrap_or_else(|| "—".into()),
            rw,
            Align::Left,
        );
        value(
            middle,
            top + 87,
            "Memory",
            &list::memory(server.and_then(|s| s.memory)),
            rw,
            Align::Left,
        );
        if path.is_some() {
            f.tool(
                col - 49,
                top + 28,
                Action::Tool(item, Tool::CopyPath),
                icon::COPY,
                "Copy folder path",
            );
        }
        if pid.is_some() {
            f.tool(
                w - 50,
                top + 28,
                Action::Tool(item, Tool::CopyPid),
                icon::COPY,
                "Copy PID",
            );
        }
        let y = top + 119;
        if let Some(run) = project.and_then(|p| self.report.runs.get(&p.id))
            && !run.message.is_empty()
        {
            f.text(
                rect(24, y, w - 48, 28),
                &run.message,
                Font::Small,
                if matches!(run.phase, Phase::Failed | Phase::Unresponsive) {
                    c.red
                } else {
                    c.sub
                },
            );
        } else if let Some(s) = server
            && !s.endpoints.is_empty()
        {
            f.text(rect(24, y, 88, 28), "Listeners", Font::Small, c.soft);
            let mut x = 119;
            for (n, &e) in s.endpoints.iter().enumerate() {
                let text = e.url();
                let address = text.trim_start_matches("http://");
                let width = address.len() as i32 * 8 + 32;
                if x + width > w - 58 {
                    f.text(
                        rect(x, y, w - x - 15, 28),
                        format!("+{}", s.endpoints.len() - n),
                        Font::Small,
                        c.sub,
                    );
                    break;
                }
                let a = Action::Tool(
                    Item {
                        key,
                        endpoint: Some(e),
                    },
                    Tool::Browser,
                );
                let label = rect(x, y, width, 28);
                if f.hot(a) {
                    f.panel(label, 4, c.hover, None);
                }
                f.text(label, address, Font::Mono, c.accent);
                f.icon(rect(x + width - 27, y, 17, 28), icon::OPEN, 12, c.accent);
                f.target(label, a, format!("Open {text}"));
                x += width + 6;
            }
        } else if matches!(key, Key::External(_)) {
            f.text(
                rect(24, y, w - 48, 28),
                "Output is only available for projects launched by switchboard.",
                Font::Small,
                c.sub,
            );
        } else if let Some(p) = project {
            let note = if p.auto_start {
                "Starts with switchboard"
            } else {
                "Manual launch"
            };
            f.text(rect(24, y, w - 48, 28), note, Font::Small, c.sub);
        }
    }

    fn members(&self, f: &mut Frame, r: Rect, id: u64) {
        let Some(ws) = self.workspace(id) else {
            return;
        };
        let c = f.c;
        let visible = ((r.h - 6) / 35).max(1) as usize;
        let start = self
            .logs
            .scroll
            .min(ws.projects.len().saturating_sub(visible));
        for (i, &id) in ws.projects.iter().enumerate().skip(start).take(visible) {
            let y = r.y + 3 + (i - start) as i32 * 35;
            let key = Key::Project(id);
            let a = Action::More(Item::from(key));
            let row = rect(17, y, r.w - 34, 34);
            let phase = self.phase(key);
            if f.hot(a) {
                f.panel(row, 4, c.hover, None);
            }
            f.text(
                rect(25, y, 29, 34),
                format!("{}", i + 1),
                Font::Mono,
                c.soft,
            );
            f.text(
                rect(57, y, r.w / 3 - 62, 34),
                self.name(key),
                Font::Medium,
                c.text,
            );
            f.text(
                rect(r.w / 3, y, 114, 34),
                phase.label(),
                Font::Small,
                if phase == Phase::Failed {
                    c.red
                } else if phase.active() {
                    c.green
                } else {
                    c.sub
                },
            );
            if let Some(run) = self.report.runs.get(&id) {
                f.text(
                    rect(r.w / 3 + 120, y, r.w * 2 / 3 - 200, 34),
                    &run.message,
                    Font::Small,
                    c.sub,
                );
            }
            f.icon(rect(r.w - 57, y, 30, 34), icon::MORE, 14, c.soft);
            f.target(row, a, format!("{} · {}", self.name(key), phase.label()));
        }
        f.track(r, Scroll::Output, ws.projects.len(), visible, start);
    }

    pub(super) fn sync_logs(&mut self) -> bool {
        if self.logs.paused || !self.show_logs {
            return false;
        }
        let Some(Item {
            key: Key::Project(id),
            ..
        }) = self.selected
        else {
            return false;
        };
        let Some(run) = self.report.runs.get(&id) else {
            return false;
        };
        let revision = run.logs.revision();
        if self.logs.revision == Some(revision) {
            return false;
        }
        let Some(lines) = run.logs.try_shared_snapshot() else {
            return false;
        };
        self.logs.revision = Some(revision);
        self.logs.lines = lines;
        self.logs.refilter();
        true
    }

    fn output(&mut self, f: &mut Frame, r: Rect) {
        self.sync_logs();
        let c = f.c;
        let y = r.y + 8;
        let logs = &self.logs;
        f.input(
            rect(24, y, 232, 31),
            Field::Logs,
            "Search output",
            &logs.filter,
            "Search output",
            false,
        );
        f.text(
            rect(270, y, f.w - 617, 31),
            format!(
                "{} lines{}",
                logs.matches.len(),
                if logs.paused { "   ·   Paused" } else { "" }
            ),
            Font::Small,
            c.sub,
        );
        let (ic, label) = if logs.paused {
            (icon::PLAY, "Resume")
        } else {
            (icon::PAUSE, "Pause")
        };
        f.button(
            rect(f.w - 333, y, 99, 30),
            Action::Pause,
            ic,
            label,
            Style::Plain,
        );
        f.button(
            rect(f.w - 229, y, 89, 30),
            Action::Latest,
            icon::DOWN,
            "Latest",
            Style::Plain,
        );
        f.tool(
            f.w - 100,
            y,
            Action::CopyLogs,
            icon::COPY,
            "Copy filtered output",
        );
        f.tool(
            f.w - 57,
            y,
            Action::Clear,
            icon::CLEAR,
            "Clear displayed logs",
        );
        let body = rect(0, r.y + 47, f.w, r.h - 47);
        f.fill(body, c.bg);
        f.rule(0, body.y, body.w);
        let visible = ((body.h - 8) / 22).max(1) as usize;
        let max = logs.matches.len().saturating_sub(visible);
        let start = if logs.paused {
            logs.scroll.min(max)
        } else {
            max
        };
        if logs.matches.is_empty() {
            let text = if logs.filter.is_empty() {
                "Launch the project to see its output here."
            } else {
                "No output matches this search."
            };
            f.label(body, text, Font::Small, c.sub, Align::Center);
        }
        for (i, &idx) in logs.matches.iter().skip(start).take(visible).enumerate() {
            let line = &logs.lines[idx];
            let y = body.y + 4 + i as i32 * 22;
            let a = Action::CopyLine(line.id);
            let row = rect(16, y, body.w - 32, 22);
            if f.hot(a) {
                f.fill(row, c.hover);
            }
            let (kind, color) = match line.stream {
                Stream::Stdout => ("out", c.text),
                Stream::Stderr => ("err", c.red),
                Stream::System => ("app", c.accent),
            };
            f.text(rect(24, y, 76, 22), &line.time, Font::Mono, c.soft);
            f.text(
                rect(106, y, 40, 22),
                kind,
                Font::Mono,
                if line.stream == Stream::Stdout {
                    c.soft
                } else {
                    color
                },
            );
            f.text(rect(151, y, f.w - 180, 22), &line.text, Font::Mono, color);
            f.target(row, a, "Copy this line");
        }
        f.track(body, Scroll::Output, logs.matches.len(), visible, start);
    }
}

impl Logs {
    pub(super) fn refilter(&mut self) {
        let q = self.filter.to_lowercase();
        self.matches = self
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| q.is_empty() || l.text.to_lowercase().contains(&q))
            .map(|(i, _)| i)
            .collect();
    }
}
