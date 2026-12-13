use super::list::{RunningColumns, duration, glyph, memory};
use super::*;

impl App {
    pub(super) fn row(&self, f: &mut Frame, r: Rect, item: Item) {
        let c = f.c;
        let y = r.y;
        let w = f.w;
        let key = item.key;
        let name = self.name(key);
        let phase = self.phase(key);
        let server = self.server(key);
        let runtime = self.runtime(item);
        let status = match phase {
            Phase::Failed => c.red,
            Phase::Starting | Phase::Stopping | Phase::Unresponsive => c.amber,
            Phase::Listening | Phase::Running => c.green,
            _ => c.soft,
        };
        let row_label = format!(
            "{} · {} · {}{}",
            name,
            runtime,
            phase.label(),
            self.port(item)
                .map(|p| format!(" · port {p}"))
                .unwrap_or_default()
        );
        let cy = y + (r.h - 30) / 2;
        if let Some(e) = item.endpoint {
            f.text(rect(24, y, 78, r.h), e.port.to_string(), Font::Mono, c.text);
            f.text(
                rect(113, y, 159, r.h),
                e.address.to_string(),
                Font::Mono,
                c.sub,
            );
            f.text(rect(283, y, w - 610, r.h), name, Font::Medium, c.text);
            f.text(rect(w - 312, y, 117, r.h), runtime, Font::Small, c.sub);
            f.label(
                rect(w - 185, y, 72, r.h),
                e.pid.to_string(),
                Font::Mono,
                c.sub,
                Align::Right,
            );
            f.target(rect(12, y, w - 111, r.h), Action::Select(item), row_label);
            f.tool(
                w - 90,
                cy,
                Action::Tool(item, Tool::CopyPort),
                icon::COPY,
                "Copy port",
            );
        } else {
            let columns = RunningColumns::new(w);
            let (symbol, subline, end) = match key {
                Key::Project(id) => {
                    let Some(p) = self.project(id) else {
                        return;
                    };
                    let symbol = glyph(if p.icon.is_empty() { runtime } else { &p.icon });
                    if self.page == Page::Projects {
                        (symbol, self.visible_path(&p.directory), w - 477)
                    } else {
                        (
                            symbol,
                            format!("{runtime}   ·   Managed"),
                            columns.address - 14,
                        )
                    }
                }
                Key::External(_) => (
                    glyph(runtime),
                    format!("{runtime}   ·   External"),
                    columns.address - 14,
                ),
                Key::Workspace(id) => {
                    let Some(ws) = self.workspace(id) else {
                        return;
                    };
                    let projects = ws
                        .projects
                        .iter()
                        .map(|&id| self.name(Key::Project(id)))
                        .collect::<Vec<_>>();
                    (icon::LAYERS, projects.join("   /   "), w - 285)
                }
            };
            let marker = if self.pinned(key) { icon::PIN } else { symbol };
            f.icon(rect(23, y + 1, 28, 55), marker, 19, c.sub);
            f.text(rect(61, y + 7, end - 61, 22), name, Font::Strong, c.text);
            f.label(
                rect(61, y + 29, end - 61, 20),
                subline,
                Font::Small,
                c.soft,
                if self.page == Page::Projects {
                    Align::Path
                } else {
                    Align::Left
                },
            );
            match self.page {
                Page::Running => {
                    f.target(
                        rect(12, y, columns.address - 18, r.h),
                        Action::Select(item),
                        row_label.clone(),
                    );
                    let x = columns.address;
                    if let Some(e) = self.endpoint(item) {
                        let address_item = Item {
                            key,
                            endpoint: Some(e),
                        };
                        let a = Action::Tool(address_item, Tool::Browser);
                        let address = e.url().trim_start_matches("http://").to_owned();
                        let count = server.map_or(0, |s| s.endpoints.len());
                        let label = if count > 1 {
                            format!("{address} +{}", count - 1)
                        } else {
                            address
                        };
                        f.panel(rect(x, y + 26, 7, 7), 4, status, None);
                        f.text(
                            rect(x + 15, y, 151, r.h),
                            label,
                            Font::Mono,
                            if f.hot(a) { c.accent } else { c.text },
                        );
                        f.target(rect(x, y + 4, 166, r.h - 8), a, format!("Open {}", e.url()));
                    } else {
                        f.text(rect(x, y, 165, r.h), phase.label(), Font::Small, status);
                    }
                    let cpu = server
                        .and_then(|s| s.cpu)
                        .map(|n| format!("{n:.1}%"))
                        .unwrap_or_else(|| "—".into());
                    f.label(
                        rect(x + 166, y, columns.cpu_width(), r.h),
                        cpu,
                        Font::Text,
                        c.sub,
                        Align::Right,
                    );
                    f.label(
                        rect(columns.cpu + 5, y, columns.memory - columns.cpu - 5, r.h),
                        memory(server.and_then(|s| s.memory)),
                        Font::Text,
                        c.sub,
                        Align::Right,
                    );
                    f.label(
                        rect(
                            columns.memory + 5,
                            y,
                            columns.uptime - columns.memory - 5,
                            r.h,
                        ),
                        duration(server.and_then(|s| s.uptime)),
                        Font::Text,
                        c.sub,
                        Align::Right,
                    );
                    f.target(
                        rect(x + 166, y, w - 131 - x - 166, r.h),
                        Action::Select(item),
                        row_label,
                    );
                    if let Key::Project(id) = key {
                        if phase != Phase::Stopping {
                            f.tool(
                                w - 120,
                                cy,
                                Action::Control(Target::Project(id), Operation::Restart),
                                icon::REFRESH,
                                "Restart project",
                            );
                            f.tool(
                                w - 88,
                                cy,
                                Action::Control(Target::Project(id), Operation::Stop),
                                icon::STOP,
                                "Stop project",
                            );
                        }
                    } else if self.directory(key).is_some() {
                        f.tool(
                            w - 88,
                            cy,
                            Action::Tool(item, Tool::Folder),
                            icon::FOLDER,
                            "Open folder",
                        );
                    }
                }
                Page::Projects => {
                    f.text(rect(w - 459, y, 129, r.h), runtime, Font::Text, c.sub);
                    f.text(
                        rect(w - 316, y, 82, r.h),
                        self.port(item)
                            .map(|p| p.to_string())
                            .unwrap_or_else(|| "—".into()),
                        Font::Mono,
                        c.sub,
                    );
                    f.panel(rect(w - 224, y + 26, 7, 7), 4, status, None);
                    f.text(
                        rect(w - 209, y, 101, r.h),
                        phase.label(),
                        Font::Small,
                        c.sub,
                    );
                    f.target(rect(12, y, w - 111, r.h), Action::Select(item), row_label);
                    if let Key::Project(id) = key
                        && phase != Phase::Stopping
                    {
                        let (op, ic, label) = if phase.active() {
                            (Operation::Stop, icon::STOP, "Stop project")
                        } else {
                            (Operation::Launch, icon::PLAY, "Launch project")
                        };
                        f.tool(
                            w - 88,
                            cy,
                            Action::Control(Target::Project(id), op),
                            ic,
                            label,
                        );
                    }
                }
                Page::Workspaces => {
                    if let Key::Workspace(id) = key
                        && let Some(ws) = self.workspace(id)
                    {
                        let n = ws
                            .projects
                            .iter()
                            .filter(|&&id| self.report.active(id))
                            .count();
                        let all = ws.projects.len();
                        f.panel(rect(w - 258, y + 26, 7, 7), 4, status, None);
                        f.text(
                            rect(w - 243, y, 114, r.h),
                            format!("{n} of {all} running"),
                            Font::Small,
                            c.sub,
                        );
                        f.target(rect(12, y, w - 144, r.h), Action::Select(item), row_label);
                        let (op, ic, label) = if n > 0 && n == all {
                            (Operation::Stop, icon::STOP, "Stop workspace")
                        } else {
                            (Operation::Launch, icon::PLAY, "Launch workspace")
                        };
                        f.tool(
                            w - 121,
                            cy,
                            Action::Control(Target::Workspace(id), op),
                            ic,
                            label,
                        );
                        f.tool(w - 88, cy, Action::Edit(key), icon::EDIT, "Edit workspace");
                    }
                }
                Page::Ports => (),
            }
        }
        f.tool(w - 54, cy, Action::More(item), icon::MORE, "More actions");
    }
}
