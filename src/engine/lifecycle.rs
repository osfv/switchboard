use super::*;
use crate::runtime::LaunchSpec;

impl<F: Fn(Event)> Engine<F> {
    pub(super) fn control(&mut self, target: Target, op: Operation) {
        if let Operation::Force(instance) = op {
            let Target::Project(id) = target else {
                return;
            };
            if self
                .runs
                .get(&id)
                .is_none_or(|run| run.instance != instance || !run.phase.active())
            {
                return self.message(
                    Notice::Error,
                    "The original session ended. Review the current project before trying again.",
                );
            }
        }
        let (ids, name) = match target {
            Target::Project(id) => (vec![id], String::new()),
            Target::Workspace(id) => {
                let Some(ws) = self.config.workspaces.iter().find(|w| w.id == id) else {
                    return self.message(Notice::Error, "This workspace no longer exists.");
                };
                (ws.projects.clone(), ws.name.clone())
            }
            Target::All => (self.jobs.keys().copied().collect(), String::new()),
        };
        if op == Operation::Launch {
            if self
                .restart
                .as_ref()
                .is_some_and(|batch| ids.iter().any(|id| batch.ids.contains(id)))
            {
                return self.message(
                    Notice::Info,
                    "Wait for the restart to finish before launching this project.",
                );
            }
            self.launch_batch(ids, name);
            return;
        }
        if op == Operation::Restart {
            if self.restart.is_some() {
                return self.message(
                    Notice::Error,
                    "A restart is already in progress. Try again once it finishes.",
                );
            }
            self.restart = Some(Batch {
                ids: ids.clone(),
                name,
                since: Instant::now(),
            });
        } else if self
            .restart
            .as_ref()
            .is_some_and(|batch| ids.iter().any(|id| batch.ids.contains(id)))
        {
            // A new Stop must never allow a pending restart to resurrect the process.
            self.restart = None;
        }
        self.starting
            .retain(|batch| !ids.iter().any(|id| batch.ids.contains(id)));
        for &id in ids.iter().rev() {
            self.stop(id, matches!(op, Operation::Force(_)));
        }
        self.refresh();
    }

    pub(super) fn launch_batch(&mut self, ids: Vec<u64>, name: String) {
        let mut launched = 0;
        for &id in &ids {
            if self.jobs.contains_key(&id) {
                continue;
            }
            let Some(project) = self.config.projects.iter().find(|p| p.id == id).cloned() else {
                continue;
            };
            let logs = self
                .runs
                .get(&id)
                .map(|r| r.logs.clone())
                .unwrap_or_else(|| LogBuffer::new(self.config.settings.log_lines));
            self.sequence += 1;
            let mut run = Run {
                instance: Instance(self.sequence),
                phase: Phase::Starting,
                message: String::new(),
                logs,
                directory: project.directory.clone(),
                runtime: project.runtime.clone(),
                preview: project.command_preview(),
            };
            run.logs.note("Starting project");
            match self.launch(&project, run.logs.clone()) {
                Ok(job) => {
                    self.jobs.insert(
                        id,
                        Child {
                            job,
                            project,
                            started: Instant::now(),
                            stop_deadline: None,
                            stop_requested: false,
                            was_ready: false,
                        },
                    );
                    launched += 1;
                }
                Err(error) => {
                    run.phase = Phase::Failed;
                    run.logs.note(&error);
                    run.message = error.clone();
                    self.message(Notice::Error, format!("{} — {error}", project.name));
                }
            }
            self.runs.insert(id, run);
        }
        if !name.is_empty() && launched != 0 {
            self.starting.push(Batch {
                ids,
                name,
                since: Instant::now(),
            });
        } else if !ids.is_empty()
            && launched == 0
            && ids.iter().all(|id| self.jobs.contains_key(id))
        {
            self.message(Notice::Info, "Already running.");
        }
        self.refresh();
    }

    fn launch(&self, project: &Project, logs: LogBuffer) -> Result<Job, String> {
        project.validate()?;
        if Job::detached_running(&self.path, project.id)? {
            return Err(
                "This project was left running on exit. Stop the previous session before launching it again.".into(),
            );
        }
        let cwd = project.working_dir();
        if !project.directory.is_dir() || !cwd.is_dir() {
            return Err(
                "Folder not found or inaccessible. Edit the project and check both folder paths."
                    .into(),
            );
        }
        let expected = project.launch_port();
        for child in self.jobs.values() {
            let other = &child.project;
            if let Some(port) = expected
                && other.launch_port() == expected
            {
                return Err(format!(
                    "Port {port} is reserved by {}. Stop it or change the port.",
                    other.name
                ));
            }
            if project.program.eq_ignore_ascii_case(&other.program)
                && project.args == other.args
                && project.env == other.env
                && same_directory(&cwd, &other.working_dir())
            {
                return Err(format!(
                    "The same command is already running as {}.",
                    other.name
                ));
            }
        }
        if let Some(port) = expected
            && let Some(endpoint) = discovery::listeners()?.iter().find(|e| e.port == port)
        {
            return Err(format!(
                "Port {port} is in use by PID {}. Check Ports or change the project port.",
                endpoint.pid
            ));
        }
        Job::launch(
            &LaunchSpec {
                program: project.program.clone(),
                args: project.args.clone(),
                cwd,
                env: project.env.clone(),
            },
            logs,
        )
    }

    fn stop(&mut self, id: u64, force: bool) {
        let Some(child) = self.jobs.get_mut(&id) else {
            return;
        };
        if !force && child.stop_deadline.is_some() {
            return;
        }
        let result = if force {
            child.job.force_stop()
        } else {
            child.job.request_stop()
        };
        match result {
            Ok(()) => {
                child.stop_requested = true;
                child.stop_deadline = Some(
                    Instant::now() + Duration::from_secs(self.config.settings.grace_seconds.into()),
                );
                if let Some(run) = self.runs.get_mut(&id) {
                    run.phase = Phase::Stopping;
                    run.message.clear();
                    run.logs.note(if force {
                        "Force-stop requested"
                    } else {
                        "Shutdown requested"
                    });
                }
            }
            Err(error) => self.unresponsive(id, error),
        }
    }

    fn unresponsive(&mut self, id: u64, error: String) {
        if let Some(job) = self.jobs.get_mut(&id) {
            job.stop_deadline = None;
            let name = job.project.name.clone();
            if let Some(run) = self.runs.get_mut(&id) {
                run.phase = Phase::Unresponsive;
                run.message = error.clone();
                run.logs.note(&error);
            }
            if self.restart.as_ref().is_some_and(|b| b.ids.contains(&id)) {
                self.restart = None;
            }
            self.message(Notice::Error, format!("{name} — {error}"));
            self.refresh();
        }
    }

    pub(super) fn reap(&mut self) {
        let mut exits = Vec::new();
        let mut issues = Vec::new();
        for (&id, child) in &mut self.jobs {
            match child.job.exit_code() {
                Ok(Some(code)) => exits.push((id, code, child.stop_requested)),
                Err(error) if self.runs[&id].phase != Phase::Unresponsive => {
                    issues.push((id, error))
                }
                _ if child.stop_deadline.is_some_and(|d| Instant::now() >= d) => {
                    issues.push((id, "Shutdown timed out. Retry Stop or choose Force stop from the project menu.".into()));
                }
                _ => (),
            }
        }
        for (id, error) in issues {
            self.unresponsive(id, error);
        }
        for (id, code, requested) in exits {
            let Some(child) = self.jobs.remove(&id) else {
                continue;
            };
            let run = self.runs.get_mut(&id).expect("a job always has a run");
            run.phase = if requested {
                Phase::Stopped
            } else if code == 0 {
                Phase::Finished
            } else {
                Phase::Failed
            };
            run.message = if requested {
                "Stopped by request.".into()
            } else {
                format!("Launcher exited with code {code}.")
            };
            run.logs.note(&run.message);
            if run.phase == Phase::Failed {
                self.message(
                    Notice::Error,
                    format!(
                        "{} launcher exited with code {code}. Open its logs for details.",
                        child.project.name
                    ),
                );
            }
            self.refresh();
        }
        if self
            .restart
            .as_ref()
            .is_some_and(|batch| batch.ids.iter().all(|id| !self.jobs.contains_key(id)))
            && let Some(batch) = self.restart.take()
        {
            self.launch_batch(batch.ids, batch.name);
        }
    }

    pub(super) fn finish_batches(&mut self) {
        self.starting.retain(|batch| {
            if batch.since.elapsed() < Duration::from_secs(2) {
                return true;
            }
            let active = batch
                .ids
                .iter()
                .filter(|id| self.jobs.contains_key(id))
                .count();
            if self.config.settings.notify_workspace {
                (self.send)(Event::Message(
                    Notice::Workspace,
                    format!("{} — {active} of {} running.", batch.name, batch.ids.len()),
                ));
            }
            false
        });
    }

    pub(super) fn exit(&mut self, policy: ExitPolicy) {
        // The last UI snapshot can predate an in-flight launch, including
        // auto-start. Decide whether confirmation is needed on the job owner.
        if policy == ExitPolicy::Ask && !self.jobs.is_empty() {
            (self.send)(Event::ConfirmExit(self.jobs.len()));
            return;
        }
        self.restart = None;
        self.starting.clear();
        self.exiting = true;
        if policy == ExitPolicy::Keep {
            let mut errors = Vec::new();
            self.jobs
                .retain(|&id, child| match child.job.detach(&self.path, id) {
                    Ok(()) => false,
                    Err(error) => {
                        errors.push(error);
                        true
                    }
                });
            if !errors.is_empty() {
                self.exiting = false;
                self.runs
                    .retain(|id, run| !run.phase.active() || self.jobs.contains_key(id));
                self.message(Notice::Error, errors.join(" "));
                (self.send)(Event::ExitBlocked);
                self.refresh();
            }
        } else {
            self.control(Target::All, Operation::Stop);
        }
    }
}

fn same_directory(a: &std::path::Path, b: &std::path::Path) -> bool {
    a == b
        || a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
        || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
}
