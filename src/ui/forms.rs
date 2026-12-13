mod settings;

use super::list::FOOTER;
use super::*;
use switchboard::config::ExitPolicy;

impl Editor {
    pub(super) fn view(&mut self, f: &mut Frame, cfg: &Config, busy: bool) {
        let c = f.c;
        let width = (f.w - 80).min(780);
        let x = (f.w - width) / 2;
        let right = x + width;
        let (title, tabs): (&str, &[&str]) = match &self.draft {
            Draft::Settings(_) => (
                "Settings",
                &["General", "Tools & shortcuts", "Processes", "Notifications"],
            ),
            Draft::Project { project, .. } => (
                if project.id == 0 {
                    "Add project"
                } else {
                    "Edit project"
                },
                &["Launch", "Options", "Environment"],
            ),
            Draft::Workspace(w) => (
                if w.id == 0 {
                    "New workspace"
                } else {
                    "Edit workspace"
                },
                &[],
            ),
        };
        f.fill(rect(0, 0, f.w, 54), c.bar);
        f.rule(0, 53, f.w);
        f.tool(15, 12, Action::Home, icon::BACK, "Back  ·  Esc");
        f.text(rect(57, 0, f.w - 90, 53), title, Font::Strong, c.text);
        let gap = ((f.h - 520) / 7).clamp(-9, 23);
        let y = 67 + gap;
        let mut dx = x;
        for (i, &label) in tabs.iter().enumerate() {
            let tw = (label.len() as i32 * 7 + 25).max(79);
            let area = rect(dx, y, tw, 34);
            let a = Action::Tab(i);
            let active = self.tab == i;
            if f.hot(a) {
                f.panel(area, 4, c.hover, None);
            }
            f.label(
                area,
                label,
                Font::Medium,
                if active { c.text } else { c.sub },
                Align::Center,
            );
            f.target(area, a, label);
            if active {
                f.fill(rect(dx + 9, y + 33, tw - 18, 2), c.text);
            }
            dx += tw + 8;
        }
        if !tabs.is_empty() {
            f.rule(x, y + 35, width);
        }
        let start = if tabs.is_empty() { y } else { y + 45 + gap / 2 };
        let form = Form {
            x,
            right,
            y: start,
            gap,
            values: &self.fields,
        };
        match &self.draft {
            Draft::Project {
                project,
                commands,
                show_env,
                show_args,
                ..
            } => form.project(
                f,
                project,
                self.tab,
                !commands.is_empty(),
                if self.tab == 0 { *show_args } else { *show_env },
            ),
            Draft::Settings(s) => form.settings(f, s, self.tab),
            Draft::Workspace(w) => form.workspace(f, w, cfg, &mut self.scroll),
        }
        let y = f.h - FOOTER - 62;
        f.rule(x, y, width);
        f.button(
            rect(right - 193, y + 14, 86, 33),
            Action::Cancel,
            "",
            "Cancel",
            Style::Outline,
        );
        f.button(
            rect(right - 96, y + 14, 96, 33),
            Action::Save,
            "",
            if busy { "Working…" } else { "Save" },
            Style::Primary,
        );
        let note = match self.draft {
            Draft::Project { .. } => "Changes apply the next time this project starts.",
            Draft::Settings(_) => "Settings are stored in your Windows profile.",
            Draft::Workspace(_) => "Projects launch from top to bottom.",
        };
        f.text(rect(x, y + 14, width - 205, 33), note, Font::Small, c.soft);
    }
}

struct Form<'a> {
    x: i32,
    right: i32,
    y: i32,
    gap: i32,
    values: &'a HashMap<Field, String>,
}

impl Form<'_> {
    fn field(&self, f: &mut Frame, r: Rect, key: Field, label: &str, hint: &str, secret: bool) {
        f.text(rect(r.x, r.y, r.w, 21), label, Font::Medium, f.c.text);
        f.input(
            rect(r.x, r.y + 25, r.w, 33),
            key,
            label,
            &self.values[&key],
            hint,
            secret,
        );
    }

    fn project(&self, f: &mut Frame, p: &Project, tab: usize, suggestions: bool, show: bool) {
        let c = f.c;
        let (x, y, w) = (self.x, self.y, self.right - self.x);
        let step = 69 + self.gap;
        match tab {
            0 => {
                self.field(
                    f,
                    rect(x, y, w - 199, 0),
                    Field::Directory,
                    "Project folder",
                    "Choose a folder or type a full path",
                    false,
                );
                f.button(
                    rect(self.right - 190, y + 25, 91, 33),
                    Action::Browse(Field::Directory),
                    "",
                    "Browse…",
                    Style::Outline,
                );
                f.button(
                    rect(self.right - 91, y + 25, 91, 33),
                    Action::Detect,
                    "",
                    "Detect",
                    Style::Outline,
                );
                self.field(
                    f,
                    rect(x, y + step, w, 0),
                    Field::Name,
                    "Display name",
                    "Project name",
                    false,
                );
                let width = if suggestions { w - 179 } else { w };
                self.field(
                    f,
                    rect(x, y + 2 * step, width, 0),
                    Field::Program,
                    "Launch command",
                    "Executable name or full path",
                    false,
                );
                if suggestions {
                    f.button(
                        rect(self.right - 170, y + 2 * step + 25, 170, 33),
                        Action::ChooseCommand,
                        icon::DOWN,
                        "Choose command",
                        Style::Outline,
                    );
                }
                let bottom = y + 3 * step;
                self.field(
                    f,
                    rect(x, bottom, w - 83, 0),
                    Field::Args,
                    "Arguments",
                    "Separate arguments with spaces. Quote paths containing spaces.",
                    !show,
                );
                f.button(
                    rect(self.right - 76, bottom + 25, 76, 33),
                    Action::Toggle(Toggle::ShowEnv),
                    "",
                    if show { "Hide" } else { "Show" },
                    Style::Outline,
                );
                if bottom + 91 < f.h - FOOTER - 62 {
                    let note = "Review the command before launching. Only run code from folders you trust.";
                    f.text(rect(x, bottom + 68, w, 22), note, Font::Small, c.sub);
                }
            }
            1 => {
                self.field(
                    f,
                    rect(x, y, w - 104, 0),
                    Field::Working,
                    "Working folder",
                    "Defaults to the project folder",
                    false,
                );
                f.button(
                    rect(self.right - 95, y + 25, 95, 33),
                    Action::Browse(Field::Working),
                    "",
                    "Browse…",
                    Style::Outline,
                );
                self.field(
                    f,
                    rect(x, y + step, w, 0),
                    Field::Url,
                    "Preferred browser URL",
                    "Optional, for example http://localhost:3000",
                    false,
                );
                f.text(
                    rect(x, y + step * 2, w, 22),
                    "Project icon",
                    Font::Medium,
                    c.text,
                );
                let ic = if p.icon.is_empty() {
                    &p.runtime
                } else {
                    &p.icon
                };
                f.button(
                    rect(x, y + step * 2 + 25, 182, 32),
                    Action::ChooseIcon,
                    list::glyph(ic),
                    if p.icon.is_empty() {
                        "Automatic"
                    } else {
                        &p.icon
                    },
                    Style::Outline,
                );
                check(
                    f,
                    rect(x, y + step * 3, w, 35),
                    Action::Toggle(Toggle::Pin),
                    p.pinned,
                    "Pin to the top of saved projects",
                );
                check(
                    f,
                    rect(x, y + step * 3 + 39, w, 35),
                    Action::Toggle(Toggle::Auto),
                    p.auto_start,
                    "Launch this command whenever switchboard starts",
                );
            }
            _ => {
                f.text(
                    rect(x, y, w - 140, 34),
                    "Environment variables",
                    Font::Strong,
                    c.text,
                );
                f.button(
                    rect(self.right - 128, y, 128, 32),
                    Action::Toggle(Toggle::ShowEnv),
                    "",
                    if show { "Hide values" } else { "Show values" },
                    Style::Outline,
                );
                f.text(
                    rect(x, y + 43, w, 25),
                    "One NAME=value per line. These override variables inherited by the project.",
                    Font::Text,
                    c.sub,
                );
                let r = rect(x, y + 82, w, f.h - y - FOOTER - 190);
                if show {
                    f.input(
                        r,
                        Field::Env,
                        "Environment overrides",
                        &self.values[&Field::Env],
                        "",
                        false,
                    );
                } else {
                    f.panel(r, 5, c.bar, Some(c.line));
                    f.label(
                        r,
                        "Values are hidden. Choose Show values to edit them.",
                        Font::Text,
                        c.sub,
                        Align::Center,
                    );
                }
            }
        }
    }

    fn workspace(&self, f: &mut Frame, w: &Workspace, cfg: &Config, scroll: &mut usize) {
        let c = f.c;
        let (x, y, width) = (self.x, self.y, self.right - self.x);
        self.field(
            f,
            rect(x, y, width, 0),
            Field::Name,
            "Workspace name",
            "Workspace name",
            false,
        );
        f.text(
            rect(x, y + 78, width, 24),
            "Projects in launch order",
            Font::Medium,
            c.text,
        );
        let row_y = y + 115;
        let ids = editor::workspace_order(w, cfg);
        let visible = ((f.h - row_y - FOOTER - 70) / 42).max(1) as usize;
        *scroll = (*scroll).min(ids.len().saturating_sub(visible));
        for (i, &id) in ids.iter().enumerate().skip(*scroll).take(visible) {
            let y = row_y + (i - *scroll) as i32 * 42;
            let name = cfg
                .projects
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.name.as_str())
                .unwrap_or("Unavailable");
            let active = i < w.projects.len();
            check(
                f,
                rect(x, y, width - 139, 39),
                Action::ToggleMember(id),
                active,
                name,
            );
            if active {
                f.text(
                    rect(self.right - 130, y, 35, 39),
                    format!("{}", i + 1),
                    Font::Mono,
                    c.soft,
                );
                if i > 0 {
                    f.tool(
                        self.right - 90,
                        y + 4,
                        Action::MoveMember(id, true),
                        icon::UP,
                        "Move up",
                    );
                }
                if i + 1 < w.projects.len() {
                    f.tool(
                        self.right - 50,
                        y + 4,
                        Action::MoveMember(id, false),
                        icon::DOWN,
                        "Move down",
                    );
                }
            }
            f.rule(x, y + 40, width);
        }
        f.track(
            rect(x, row_y, width, visible as i32 * 42),
            Scroll::Form,
            ids.len(),
            visible,
            *scroll,
        );
    }
}

fn check(f: &mut Frame, r: Rect, action: Action, on: bool, label: &str) {
    let c = f.c;
    if f.hot(action) {
        f.panel(r.pad(-5, 0), 5, c.hover, None);
    }
    let area = rect(r.x + 1, r.y + (r.h - 18) / 2, 18, 18);
    if on {
        f.panel(area, 4, c.primary, None);
        f.icon(area, icon::CHECK, 12, c.on_primary);
    } else {
        f.panel(area, 4, c.input, Some(c.soft));
    }
    f.text(
        rect(r.x + 31, r.y, r.w - 37, r.h),
        label,
        Font::Text,
        c.text,
    );
    f.target(
        r,
        action,
        format!("{} · {}", label, if on { "On" } else { "Off" }),
    );
}
