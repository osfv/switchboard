use super::*;

impl Form<'_> {
    pub(super) fn settings(&self, f: &mut Frame, s: &Settings, tab: usize) {
        let c = f.c;
        let (x, y, w) = (self.x, self.y, self.right - self.x);
        let gap = self.gap;
        let step = 83 + gap;
        match tab {
            0 => {
                f.text(rect(x, y, 122, 34), "Appearance", Font::Medium, c.text);
                options(
                    f,
                    rect(x + 164, y, 297, 33),
                    &["System", "Light", "Dark"],
                    s.theme as usize,
                    Action::Theme,
                );
                f.rule(x, y + 49 + gap / 2, w);
                check(
                    f,
                    rect(x, y + 60 + gap, w, 35),
                    Action::Toggle(Toggle::Startup),
                    s.startup,
                    "Start switchboard in the tray when I sign in to Windows",
                );
                check(
                    f,
                    rect(x, y + 103 + gap, w, 35),
                    Action::Toggle(Toggle::Tray),
                    s.tray,
                    "Keep running in the system tray when I close the window",
                );
                let y = y + 153 + 2 * gap;
                f.rule(x, y, w);
                f.text(
                    rect(x, y + 20, 159, 33),
                    "On application exit",
                    Font::Medium,
                    c.text,
                );
                options(
                    f,
                    rect(x + 164, y + 20, 461, 33),
                    &["Ask each time", "Stop managed", "Keep running"],
                    s.exit as usize,
                    Action::ExitPolicy,
                );
                let note = match s.exit {
                    ExitPolicy::Ask => {
                        "If projects are running, choose whether to stop them or leave them running."
                    }
                    ExitPolicy::Stop => {
                        "Request shutdown. If a project doesn’t exit, switchboard stays open."
                    }
                    ExitPolicy::Keep => {
                        "Keep a hidden output helper per project. You’ll lose live logs and control."
                    }
                };
                f.text(rect(x, y + 66, w, 24), note, Font::Text, c.sub);
                f.text(
                    rect(x, y + 94, w, 24),
                    "External processes are always left running.",
                    Font::Small,
                    c.soft,
                );
            }
            1 => {
                self.field(
                    f,
                    rect(x, y, w, 0),
                    Field::Shortcut,
                    "Global command palette shortcut",
                    "Leave blank to turn off",
                    false,
                );
                self.field(
                    f,
                    rect(x, y + step, w, 0),
                    Field::Editor,
                    "Preferred editor",
                    "code or a full .exe path",
                    false,
                );
                self.field(
                    f,
                    rect(x, y + step * 2, w, 0),
                    Field::Terminal,
                    "Preferred terminal",
                    "wt.exe or a full .exe path",
                    false,
                );
                let note = "Use an executable name on PATH or an absolute .exe path, without arguments or quotes.";
                f.text(rect(x, y + step * 2 + 68, w, 24), note, Font::Small, c.sub);
                if y + step * 2 + 120 < f.h - FOOTER - 62 {
                    f.text(
                        rect(x, y + step * 2 + 96, w, 24),
                        "Use Ctrl+K for commands in the main window.",
                        Font::Small,
                        c.sub,
                    );
                }
            }
            2 => {
                let w2 = (w - 20) / 2;
                self.field(
                    f,
                    rect(x, y, w2, 0),
                    Field::Interval,
                    "Refresh interval in seconds (1–300)",
                    "3",
                    false,
                );
                self.field(
                    f,
                    rect(x + w2 + 20, y, w2, 0),
                    Field::Grace,
                    "Shutdown timeout in seconds (1–120)",
                    "6",
                    false,
                );
                self.field(
                    f,
                    rect(x, y + step, w2, 0),
                    Field::Limit,
                    "Retained log lines (100–20,000)",
                    "2000",
                    false,
                );
                let note = "Logs stay in memory, up to 4 MiB per project. Force stop always requires confirmation.";
                f.text(rect(x, y + step + 65, w, 25), note, Font::Small, c.sub);
                f.rule(x, y + step + 104, w);
                check(
                    f,
                    rect(x, y + step + 114, w, 38),
                    Action::Toggle(Toggle::Workers),
                    s.workers,
                    "Show recognized development workers without listening ports",
                );
                f.text(
                    rect(x, y + step + 157, w, 24),
                    "Background scanning slows down automatically while the window is hidden.",
                    Font::Small,
                    c.sub,
                );
            }
            _ => {
                f.text(
                    rect(x, y, w, 30),
                    "Windows notifications",
                    Font::Strong,
                    c.text,
                );
                for (i, (toggle, value, name)) in [
                    (
                        Toggle::Errors,
                        s.notify_errors,
                        "Project crashes, launch errors and port conflicts",
                    ),
                    (
                        Toggle::Ready,
                        s.notify_ready,
                        "A managed project starts listening",
                    ),
                    (
                        Toggle::Workspace,
                        s.notify_workspace,
                        "A workspace finishes starting",
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    check(
                        f,
                        rect(x, y + 54 + i as i32 * (45 + gap.max(-4)), w, 38),
                        Action::Toggle(toggle),
                        value,
                        name,
                    );
                }
                f.text(
                    rect(x, y + 213 + 2 * gap, w, 23),
                    "Alerts appear when the window is hidden. Windows can silence them with Do not disturb.",
                    Font::Small,
                    c.sub,
                );
            }
        }
    }
}

fn options(f: &mut Frame, r: Rect, labels: &[&str], selected: usize, action: fn(usize) -> Action) {
    let dx = r.w / labels.len() as i32;
    for (i, &label) in labels.iter().enumerate() {
        let area = rect(r.x + i as i32 * dx, r.y, dx - 6, r.h);
        f.button(
            area,
            action(i),
            "",
            label,
            if i == selected {
                Style::Primary
            } else {
                Style::Outline
            },
        );
    }
}
