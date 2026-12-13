use super::{Action, Field, Focus};

pub mod icon {
    // Segoe Fluent Icons, provided by Windows 11.
    pub const PULSE: &str = "\u{e9d9}";
    pub const FOLDER: &str = "\u{e8b7}";
    pub const LAYERS: &str = "\u{e81e}";
    pub const PORT: &str = "\u{e839}";
    pub const SETTINGS: &str = "\u{e713}";
    pub const COMMAND: &str = "\u{e756}";
    pub const ADD: &str = "\u{e710}";
    pub const MORE: &str = "\u{e712}";
    pub const SEARCH: &str = "\u{e721}";
    pub const FILTER: &str = "\u{e71c}";
    pub const REFRESH: &str = "\u{e72c}";
    pub const PLAY: &str = "\u{e768}";
    pub const PAUSE: &str = "\u{e769}";
    pub const STOP: &str = "\u{e71a}";
    pub const OPEN: &str = "\u{e8a7}";
    pub const EDIT: &str = "\u{e70f}";
    pub const COPY: &str = "\u{e8c8}";
    pub const CLOSE: &str = "\u{e711}";
    pub const BACK: &str = "\u{e72b}";
    pub const PIN: &str = "\u{e718}";
    pub const CHECK: &str = "\u{e73e}";
    pub const UP: &str = "\u{e70e}";
    pub const DOWN: &str = "\u{e70d}";
    pub const CODE: &str = "\u{e943}";
    pub const GLOBE: &str = "\u{e774}";
    pub const PACKAGE: &str = "\u{e7b8}";
    pub const CLEAR: &str = "\u{e74d}";
    pub const ERROR: &str = "\u{e783}";
    pub const INFO: &str = "\u{e946}";
    pub const EXPAND: &str = "\u{e740}";
    pub const COLLAPSE: &str = "\u{e73f}";
    pub const GRID: &str = "\u{e71d}";
}

pub type Color = u32;

#[derive(Clone, Copy)]
pub struct Colors {
    pub bg: Color,
    pub bar: Color,
    pub line: Color,
    pub edge: Color,
    pub text: Color,
    pub sub: Color,
    pub soft: Color,
    pub hover: Color,
    pub selected: Color,
    pub accent: Color,
    pub green: Color,
    pub red: Color,
    pub amber: Color,
    pub primary: Color,
    pub on_primary: Color,
    pub input: Color,
}

impl Colors {
    fn get(dark: bool) -> Self {
        if dark {
            Self {
                bg: 0x191b1e,
                bar: 0x202327,
                line: 0x303338,
                edge: 0x43474d,
                text: 0xf0f1f3,
                sub: 0xb9bec6,
                soft: 0x9ca3ad,
                hover: 0x2d3136,
                selected: 0x2b353d,
                accent: 0x91c9ef,
                green: 0x75d4ab,
                red: 0xff918a,
                amber: 0xf3c579,
                primary: 0xe9edf0,
                on_primary: 0x1b2024,
                input: 0x22252a,
            }
        } else {
            Self {
                bg: 0xffffff,
                bar: 0xf6f7f8,
                line: 0xe6e8eb,
                edge: 0xcdd1d7,
                text: 0x202329,
                sub: 0x4d545e,
                soft: 0x606974,
                hover: 0xeff1f4,
                selected: 0xe9f1f7,
                accent: 0x175e8c,
                green: 0x14764d,
                red: 0xb72d2b,
                amber: 0x905000,
                primary: 0x23282f,
                on_primary: 0xffffff,
                input: 0xffffff,
            }
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub const fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub fn pad(self, x: i32, y: i32) -> Self {
        rect(self.x + x, self.y + y, self.w - 2 * x, self.h - 2 * y)
    }
    pub fn right(self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(self) -> i32 {
        self.y + self.h
    }
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Font {
    Text,
    Small,
    Strong,
    Title,
    Medium,
    Mono,
    Icon(i32),
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
    Wrap,
    Path,
}

pub enum Paint {
    Box(Rect, i32, Color, Option<Color>),
    Text(Rect, String, Font, Color, Align),
}

pub struct Widget {
    pub key: Focus,
    pub rect: Rect,
    pub label: String,
    pub edit: Option<Edit>,
}

// Two buttons may perform the same action. Keep the actual hit area for
// pointer feedback while keyboard shortcuts still target the action.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ButtonHit {
    pub action: Action,
    pub rect: Rect,
}

pub struct Edit {
    pub text: String,
    pub hint: String,
    pub multiline: bool,
    pub secret: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Scroll {
    List,
    Output,
    Form,
    Palette,
}

pub struct Track {
    pub area: Rect,
    pub kind: Scroll,
    pub offset: usize,
    pub max: usize,
    pub visible: usize,
    pub thumb: Rect,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Style {
    Plain,
    Outline,
    Primary,
    Danger,
}

pub struct Frame {
    pub w: i32,
    pub h: i32,
    pub dark: bool,
    pub c: Colors,
    pub paint: Vec<Paint>,
    pub controls: Vec<Widget>,
    pub tracks: Vec<Track>,
    focus: Option<Focus>,
    keyboard: bool,
    hover: Option<ButtonHit>,
    pressed: Option<ButtonHit>,
}

impl Frame {
    pub fn new(w: i32, h: i32, app: &super::App) -> Self {
        let dark = app.dark();
        let c = Colors::get(dark);
        Self {
            w,
            h,
            dark,
            c,
            paint: vec![Paint::Box(rect(0, 0, w, h), 0, c.bg, None)],
            controls: vec![],
            tracks: vec![],
            focus: app.focus,
            keyboard: app.keyboard,
            hover: app.hover,
            pressed: app.pressed,
        }
    }

    pub fn fill(&mut self, r: Rect, color: Color) {
        self.paint.push(Paint::Box(r, 0, color, None));
    }

    pub fn panel(&mut self, r: Rect, radius: i32, color: Color, edge: Option<Color>) {
        self.paint.push(Paint::Box(r, radius, color, edge));
    }

    pub fn rule(&mut self, x: i32, y: i32, width: i32) {
        self.fill(rect(x, y, width, 1), self.c.line);
    }

    pub fn text(&mut self, r: Rect, text: impl Into<String>, font: Font, color: Color) {
        self.label(r, text, font, color, Align::Left);
    }

    pub fn label(
        &mut self,
        r: Rect,
        text: impl Into<String>,
        font: Font,
        color: Color,
        align: Align,
    ) {
        self.paint
            .push(Paint::Text(r, text.into(), font, color, align));
    }

    pub fn icon(&mut self, r: Rect, glyph: &str, size: i32, color: Color) {
        self.label(r, glyph, Font::Icon(size), color, Align::Center);
    }

    pub fn hot(&self, a: Action) -> bool {
        // Split rows share one highlight across all their clickable regions.
        self.hover.is_some_and(|hit| hit.action == a)
            || self.pressed.is_some_and(|hit| hit.action == a)
    }

    pub fn hot_at(&self, action: Action, rect: Rect) -> bool {
        let hit = Some(ButtonHit { action, rect });
        self.hover == hit || self.pressed == hit
    }

    pub fn target(&mut self, r: Rect, a: Action, label: impl Into<String>) {
        self.controls.push(Widget {
            key: Focus::Button(a),
            rect: r,
            label: label.into(),
            edit: None,
        });
    }

    pub fn button(&mut self, r: Rect, a: Action, glyph: &str, label: &str, style: Style) {
        let c = self.c;
        let hot = self.hot_at(a, r);
        let fg = match style {
            Style::Primary | Style::Danger => c.on_primary,
            Style::Plain if !hot => c.sub,
            _ => c.text,
        };
        let bg = match style {
            Style::Primary if hot => {
                if self.dark {
                    0xc9d5df
                } else {
                    0x3e454f
                }
            }
            Style::Primary => c.primary,
            Style::Danger => {
                if hot {
                    0xab2525
                } else {
                    0xbf3131
                }
            }
            _ if self.pressed == Some(ButtonHit { action: a, rect: r }) => c.selected,
            _ if hot => c.hover,
            _ => c.bg,
        };
        if style != Style::Plain || hot {
            self.panel(r, 5, bg, (style == Style::Outline).then_some(c.edge));
        }
        let fg = if style == Style::Danger { 0xffffff } else { fg };
        if glyph.is_empty() {
            self.label(r.pad(5, 0), label, Font::Medium, fg, Align::Center);
        } else if r.w <= 40 {
            self.icon(r, glyph, 15, fg);
        } else {
            self.icon(rect(r.x + 9, r.y, 19, r.h), glyph, 14, fg);
            self.text(rect(r.x + 34, r.y, r.w - 39, r.h), label, Font::Medium, fg);
        }
        self.target(r, a, label);
    }

    pub fn tool(&mut self, x: i32, y: i32, a: Action, glyph: &str, label: &str) {
        self.button(rect(x, y, 30, 30), a, glyph, label, Style::Plain);
    }

    pub fn input(
        &mut self,
        r: Rect,
        field: Field,
        label: &str,
        text: &str,
        hint: &str,
        secret: bool,
    ) {
        let active = self.focus == Some(Focus::Field(field));
        let c = self.c;
        self.panel(r, 5, c.input, Some(if active { c.accent } else { c.edge }));
        let search = matches!(field, Field::Search | Field::Command | Field::Logs);
        let multiline = field == Field::Env;
        let mut area = r.pad(10, if multiline { 7 } else { (r.h - 20) / 2 });
        if search {
            self.icon(rect(r.x + 8, r.y, 20, r.h), icon::SEARCH, 14, c.soft);
            area.x += 24;
            area.w -= 24;
        }
        if field == Field::Search && !text.is_empty() {
            area.w -= 25;
            self.tool(
                r.right() - 32,
                r.y + (r.h - 30) / 2,
                Action::ClearSearch,
                icon::CLOSE,
                "Clear search",
            );
        }
        self.controls.push(Widget {
            key: Focus::Field(field),
            rect: area,
            label: label.into(),
            edit: Some(Edit {
                text: text.to_owned(),
                hint: hint.to_owned(),
                multiline,
                secret,
            }),
        });
    }

    pub fn track(&mut self, area: Rect, kind: Scroll, total: usize, visible: usize, offset: usize) {
        let max = total.saturating_sub(visible);
        let offset = offset.min(max);
        let mut thumb = Rect::default();
        if max > 0 && area.h > 20 {
            let height = ((area.h as usize * visible / total) as i32)
                .max(22)
                .min(area.h);
            let top = ((area.h - height) as usize * offset / max) as i32;
            thumb = rect(area.right() - 8, area.y + top, 5, height);
            self.panel(thumb, 2, self.c.soft, None);
        }
        self.tracks.push(Track {
            area,
            kind,
            offset,
            max,
            visible,
            thumb,
        });
    }

    pub fn overlay(&mut self, r: Rect) {
        self.controls.clear();
        self.tracks.clear();
        // Dim the underlying drawing, including text, without allocating a
        // second bitmap or relying on display-driver alpha-blend support.
        let dim = |rgb: Color| {
            let factor = if self.dark { 125 } else { 175 };
            let channel = |shift: u32| (((rgb >> shift) & 255) * factor / 255) << shift;
            channel(0) | channel(8) | channel(16)
        };
        for op in &mut self.paint {
            match op {
                Paint::Box(_, _, color, edge) => {
                    *color = dim(*color);
                    *edge = edge.map(dim);
                }
                Paint::Text(_, _, _, color, _) => *color = dim(*color),
            }
        }
        self.panel(r, 8, self.c.bg, Some(self.c.edge));
    }

    pub fn finish(&mut self) {
        if self.keyboard
            && let Some(Focus::Button(action)) = self.focus
            && let Some(w) = self
                .controls
                .iter()
                .find(|w| w.key == Focus::Button(action))
        {
            // Draw outside the button so both bright primary buttons and
            // destructive actions retain a high-contrast keyboard outline.
            let r = w.rect.pad(-2, -2);
            for edge in [
                rect(r.x, r.y, r.w, 1),
                rect(r.x, r.bottom() - 1, r.w, 1),
                rect(r.x, r.y, 1, r.h),
                rect(r.right() - 1, r.y, 1, r.h),
            ] {
                self.fill(edge, self.c.accent);
            }
        }
    }
}
