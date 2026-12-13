use super::*;
use std::time::Duration;

impl App {
    pub(super) fn apply_report(&mut self, report: Report) {
        let first = !self.loaded;
        self.report = report;
        self.loaded = true;
        // Opening the palette from the tray requests a fresh scan. The first
        // list may still describe the previous minute's background snapshot.
        self.refresh_palette();
        if first && self.page == Page::Running && self.selected.is_none() {
            self.selected = self.items().first().copied();
        }
        let Some(item) = self.selected else { return };
        if let Some(endpoint) = item.endpoint
            && self
                .server(item.key)
                .is_none_or(|s| !s.endpoints.contains(&endpoint))
        {
            self.deselect();
            return;
        }
        match item.key {
            Key::External(_) if self.server(item.key).is_none() => self.deselect(),
            Key::Project(id) if !self.report.active(id) && self.page == Page::Running => {
                if self.phase(item.key) == Phase::Failed && self.editor.is_none() {
                    self.locate(item);
                    self.show_logs = true;
                } else {
                    self.deselect();
                }
            }
            _ => (),
        }
    }

    pub fn event(&mut self, event: Event, desktop: &mut Desktop) {
        match event {
            Event::Update(report) => {
                self.apply_report(report);
                self.update_tray(desktop, false);
            }
            Event::Message(kind, text) => {
                let error = kind == Notice::Error;
                let notify = match kind {
                    Notice::Error => self.cfg.settings.notify_errors,
                    Notice::Workspace => self.cfg.settings.notify_workspace,
                    Notice::Ready => self.cfg.settings.notify_ready,
                    Notice::Info => false,
                };
                if notify && self.hidden {
                    desktop.tray.notify(&text, error);
                }
                if error {
                    self.error(text);
                } else if self.feedback.as_ref().is_none_or(|m| !m.error) {
                    self.feedback(text);
                }
            }
            Event::Detected(result) => {
                let Some(path) = self.detecting.take() else {
                    return;
                };
                if self
                    .editor
                    .as_ref()
                    .and_then(|e| e.fields.get(&Field::Directory))
                    .is_none_or(|current| std::path::Path::new(current.trim()) != path)
                {
                    return self
                        .feedback("Folder changed. Detect commands again for the new folder.");
                }
                match result {
                    Ok(data) => {
                        if let Some(editor) = &mut self.editor {
                            let count = data.commands.len();
                            let warning = data.warning.clone();
                            editor.detected(*data);
                            if let Some(e) = warning {
                                self.error(e);
                            } else if count == 0 {
                                self.feedback("No launch command detected. Enter an executable and arguments.");
                            } else {
                                self.feedback(format!(
                                    "Found {count} {}. Review the command before saving.",
                                    if count == 1 { "command" } else { "commands" }
                                ));
                            }
                        }
                    }
                    Err(e) => self.error(e),
                }
            }
            Event::Saved(result) => {
                let save = self.saving.take();
                match result {
                    Ok(cfg) => {
                        self.cfg = *cfg;
                        if let Some(Saving::Editor(key)) = save {
                            self.editor = None;
                            if let Some(key) = key {
                                self.locate(key.into());
                            }
                            self.feedback("Saved.");
                        } else if let Some(Saving::Update) = save {
                            if let Some(item) = self.selected
                                && !self.items().contains(&item)
                            {
                                self.deselect();
                            }
                            self.feedback("Updated.");
                        }
                    }
                    Err(mut e) => {
                        if !matches!(save, Some(Saving::Geometry))
                            && self.pending_exit.take().is_some()
                        {
                            self.exiting = false;
                            self.reveal(desktop);
                        }
                        if let Some(Saving::Editor(None)) = save {
                            if let Err(rollback) =
                                desktop.change_shortcut(&self.cfg.settings.shortcut)
                            {
                                e.push_str(&format!(" {rollback}"));
                            }
                            if let Some(Editor {
                                draft: Draft::Settings(s),
                                ..
                            }) = &self.editor
                                && s.startup != self.cfg.settings.startup
                                && let Err(rollback) = shell::startup(self.cfg.settings.startup)
                            {
                                e.push_str(&format!(" {rollback}"));
                            }
                        }
                        self.error(e);
                    }
                }
                if let Some(policy) = self.pending_exit.take() {
                    self.send(Command::Exit(policy));
                }
            }
            Event::ConfirmExit(count) => {
                self.exiting = false;
                self.reveal(desktop);
                self.prompt_exit(count);
            }
            Event::ExitBlocked => {
                self.exiting = false;
                self.reveal(desktop);
                self.navigate(Page::Running);
                self.error("Couldn’t exit. Check the running projects and retry Stop, or confirm Force stop for the affected project.");
            }
            Event::ExitReady => self.done = true,
        }
    }

    pub fn update_tray(&mut self, desktop: &mut Desktop, restarted: bool) {
        if let Err(error) = desktop.tray.update(self.count(), restarted) {
            if self.hidden {
                self.reveal(desktop);
            }
            self.error(error);
        }
    }

    pub fn visibility(&mut self, visible: bool) {
        if self.hidden == visible {
            self.hidden = !visible;
            self.send(Command::Visible(visible));
        }
    }

    pub fn reveal(&mut self, desktop: &Desktop) {
        desktop.show();
        if self.hidden {
            self.visibility(true);
        } else {
            self.send(Command::Refresh);
        }
    }

    pub fn close(&mut self, desktop: &mut Desktop) {
        if self.exiting {
            return;
        }
        if self.cfg.settings.tray && desktop.tray.present() {
            self.remember(desktop);
            self.visibility(false);
            desktop.hide();
        } else {
            self.action(Action::Quit, desktop);
        }
    }

    fn placement(&self, cfg: &mut Config, desktop: &Desktop) {
        cfg.window = desktop.placement().or(self.cfg.window);
        cfg.page = self.page.title().to_string();
        cfg.sort = format!("{}{}", if self.desc { "-" } else { "" }, self.sort.label());
    }

    pub fn remember(&mut self, desktop: &mut Desktop) {
        if self.saving.is_some() || self.exiting {
            return;
        }
        let mut cfg = self.cfg.clone();
        self.placement(&mut cfg, desktop);
        if cfg != self.cfg {
            self.save(cfg, Saving::Geometry, desktop);
        }
    }

    pub(super) fn save(&mut self, mut cfg: Config, kind: Saving, desktop: &mut Desktop) {
        if self.saving.is_some() {
            return self.error("A save is in progress. Try again in a moment.");
        }
        self.placement(&mut cfg, desktop);
        if let Saving::Editor(None) = kind {
            if let Err(e) = desktop.change_shortcut(&cfg.settings.shortcut) {
                return self.error(e);
            }
            if self.cfg.settings.startup != cfg.settings.startup
                && let Err(e) = shell::startup(cfg.settings.startup)
            {
                let rollback = desktop.change_shortcut(&self.cfg.settings.shortcut);
                return self.error(
                    rollback
                        .err()
                        .map_or_else(|| e.clone(), |r| format!("{e} {r}")),
                );
            }
        }
        self.saving = Some(kind);
        self.send(Command::Save(Box::new(cfg)));
    }

    pub(super) fn exit(&mut self, policy: ExitPolicy, desktop: &mut Desktop) {
        self.remember(desktop);
        self.exiting = true;
        if self.saving.is_some() {
            self.pending_exit = Some(policy);
        } else {
            self.send(Command::Exit(policy));
        }
    }

    pub fn needs_timer(&self) -> bool {
        self.feedback.is_some()
            || (self.show_logs
                && !self.logs.paused
                && self.editor.is_none()
                && matches!(self.selected,Some(Item{key:Key::Project(id),..}) if self.report.active(id)))
    }

    pub fn tick(&mut self) -> bool {
        let mut dirty = false;
        if self
            .feedback
            .as_ref()
            .is_some_and(|m| m.at.elapsed() > Duration::from_secs(if m.error { 14 } else { 4 }))
        {
            self.feedback = None;
            dirty = true;
        }
        dirty || self.sync_logs()
    }
}
