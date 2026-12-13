use super::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

impl App {
    pub fn changed(&mut self, key: Field, text: String) {
        match key {
            Field::Command => self.filter_commands(text),
            Field::Search => {
                self.search = text;
                self.scroll = 0;
                self.deselect();
            }
            Field::Logs => {
                self.logs.filter = text;
                self.logs.refilter();
                self.logs.scroll = 0;
            }
            _ => {
                if let Some(editor) = &mut self.editor {
                    editor.set_field(key, text);
                }
            }
        }
    }

    pub fn background_click(&mut self, x: i32, y: i32) {
        if self
            .palette
            .as_ref()
            .is_some_and(|p| !p.bounds.contains(x, y))
        {
            self.palette = None;
        }
    }

    pub fn scroll_to(&mut self, kind: Scroll, offset: usize, visible: usize) {
        match kind {
            Scroll::List => self.scroll = offset,
            Scroll::Output => {
                self.logs.paused = true;
                self.logs.scroll = offset;
            }
            Scroll::Form => {
                if let Some(e) = &mut self.editor {
                    e.scroll = offset;
                }
            }
            Scroll::Palette => {
                if let Some(p) = &mut self.palette {
                    p.offset = offset;
                    p.index = p.index.clamp(offset, offset + visible.saturating_sub(1));
                }
            }
        }
    }

    pub fn key(&mut self, vk: u16, ctrl: bool, shift: bool, desktop: &mut Desktop) -> bool {
        const K: u16 = b'K' as u16;
        const F: u16 = b'F' as u16;
        const S: u16 = b'S' as u16;
        const N: u16 = b'N' as u16;
        const Q: u16 = b'Q' as u16;
        const L: u16 = b'L' as u16;
        if self.prompt.is_some() {
            if vk == VK_ESCAPE {
                self.action(Action::Cancel, desktop);
            } else if vk == VK_RETURN
                && let Some(Focus::Button(a)) = self.focus
            {
                self.action(a, desktop);
            } else {
                return false;
            }
            return true;
        }
        if ctrl && vk == K {
            self.action(Action::Palette, desktop);
            return true;
        }
        if let Some(p) = &mut self.palette {
            let last = p.items.len().saturating_sub(1);
            let visible = desktop.track(Scroll::Palette).map_or(7, |t| t.visible);
            let focused = if let Some(Focus::Button(Action::PaletteResult(i))) = self.focus {
                p.index = i.min(last);
                true
            } else {
                false
            };
            match vk {
                VK_DOWN => p.index = if p.index >= last { 0 } else { p.index + 1 },
                VK_UP => p.index = if p.index == 0 { last } else { p.index - 1 },
                VK_PRIOR => p.index = p.index.saturating_sub(visible),
                VK_NEXT => p.index = (p.index + visible).min(last),
                VK_HOME if ctrl || focused => p.index = 0,
                VK_END if ctrl || focused => p.index = last,
                F if ctrl => {
                    self.set_focus = Some(Focus::Field(Field::Command));
                    return true;
                }
                VK_ESCAPE => self.palette = None,
                VK_RETURN if !p.items.is_empty() => {
                    let selected = p.index;
                    self.action(Action::PaletteResult(selected), desktop);
                }
                _ => return false,
            }
            if focused && let Some(p) = &self.palette {
                self.set_focus = Some(Focus::Button(Action::PaletteResult(p.index)));
            }
            return true;
        }
        if vk == VK_RETURN
            && let Some(Focus::Button(action)) = self.focus
        {
            self.action(action, desktop);
            return true;
        }
        if let Some(editor) = &mut self.editor {
            match vk {
                VK_UP | VK_DOWN | VK_NEXT | VK_PRIOR | VK_HOME | VK_END => {
                    let (
                        Draft::Workspace(workspace),
                        Some(track),
                        Some(Focus::Button(Action::ToggleMember(id) | Action::MoveMember(id, _))),
                    ) = (&editor.draft, desktop.track(Scroll::Form), self.focus)
                    else {
                        return false;
                    };
                    let ids = editor::workspace_order(workspace, &self.cfg);
                    if let Some(at) = ids.iter().position(|&n| n == id) {
                        let index = next(vk, at, ids.len() - 1, track.visible);
                        editor.scroll = editor
                            .scroll
                            .min(index)
                            .max((index + 1).saturating_sub(track.visible));
                        self.set_focus = Some(Focus::Button(Action::ToggleMember(ids[index])));
                    }
                }
                VK_ESCAPE => self.action(Action::Cancel, desktop),
                S if ctrl => self.action(Action::Save, desktop),
                VK_TAB if ctrl => {
                    let n = match editor.draft {
                        Draft::Project { .. } => 3,
                        Draft::Settings(_) => 4,
                        Draft::Workspace(_) => 1,
                    };
                    editor.tab = (editor.tab + if shift { n - 1 } else { 1 }) % n;
                }
                VK_RETURN if self.focus == Some(Focus::Field(Field::Directory)) => {
                    self.action(Action::Detect, desktop)
                }
                _ => return false,
            }
            return true;
        }
        if ctrl {
            match vk {
                N => self.action(
                    if self.page == Page::Workspaces {
                        Action::NewWorkspace
                    } else {
                        Action::NewProject
                    },
                    desktop,
                ),
                Q => self.action(Action::Quit, desktop),
                F => {
                    self.set_focus = Some(Focus::Field(if self.show_logs {
                        Field::Logs
                    } else {
                        Field::Search
                    }))
                }
                L if self
                    .selected
                    .is_some_and(|i| matches!(i.key, Key::Project(_))) =>
                {
                    self.show_logs = !self.show_logs
                }
                VK_OEM_COMMA => self.action(Action::Settings, desktop),
                49..=52 => self.navigate(Page::ALL[vk as usize - 49]),
                VK_TAB => {
                    self.navigate(Page::ALL[(self.page as usize + if shift { 3 } else { 1 }) % 4])
                }
                _ => return false,
            }
            return true;
        }
        match vk {
            VK_ESCAPE if self.show_logs && !self.logs.filter.is_empty() => {
                self.changed(Field::Logs, String::new())
            }
            VK_ESCAPE if !self.search.is_empty() => self.action(Action::ClearSearch, desktop),
            VK_ESCAPE => self.deselect(),
            VK_F5 => self.action(Action::Refresh, desktop),
            VK_APPS | VK_F10 if vk == VK_APPS || shift => {
                let item = match self.focus {
                    Some(Focus::Button(
                        Action::Select(i) | Action::More(i) | Action::Tool(i, _),
                    )) => Some(i),
                    Some(Focus::Field(_)) => return false,
                    _ => self.selected,
                };
                if let Some(i) = item {
                    self.action(Action::More(i), desktop);
                }
            }
            VK_RETURN => {
                if let Some(i) = self.selected.or_else(|| self.items().first().copied()) {
                    self.select(i);
                }
            }
            VK_DOWN | VK_UP | VK_NEXT | VK_PRIOR | VK_HOME | VK_END => {
                if matches!(self.focus, Some(Focus::Field(_))) && matches!(vk, VK_HOME | VK_END) {
                    return false;
                }
                let output = self.show_logs && self.focus == Some(Focus::Field(Field::Logs));
                let Some(t) = desktop.track(if output { Scroll::Output } else { Scroll::List })
                else {
                    return false;
                };
                if output {
                    let i = next(vk, t.offset, t.max, t.visible);
                    self.scroll_to(Scroll::Output, i, t.visible);
                    return true;
                }
                let items = self.items();
                if items.is_empty() {
                    return true;
                }
                let current = self
                    .selected
                    .and_then(|selected| items.iter().position(|&i| i == selected));
                let index = current.map_or(
                    if vk == VK_UP || vk == VK_END {
                        items.len() - 1
                    } else {
                        0
                    },
                    |i| next(vk, i, items.len() - 1, t.visible),
                );
                self.select(items[index]);
                if !matches!(self.focus, Some(Focus::Field(_))) {
                    self.set_focus = Some(Focus::Button(Action::Select(items[index])));
                }
            }
            _ => return false,
        }
        true
    }
}

fn next(vk: u16, i: usize, max: usize, step: usize) -> usize {
    match vk {
        VK_UP => i.saturating_sub(1),
        VK_DOWN => (i + 1).min(max),
        VK_PRIOR => i.saturating_sub(step),
        VK_NEXT => (i + step).min(max),
        VK_HOME => 0,
        _ => max,
    }
}
