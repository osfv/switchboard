//! A project is one Windows job, including any workers left by its launcher.

mod command;
mod helper;
mod logs;
mod windows;

use command::CommandLine;
pub use helper::{run_helper, set_helper_executable};
pub use logs::{LogBuffer, LogLine, Stream};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, PipeReader};
use std::os::windows::io::OwnedHandle;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// One executable and its individual arguments. Do not log this struct:
/// environment overrides and command arguments may contain credentials.
#[derive(Clone)]
pub struct LaunchSpec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
}

/// Closing this handle, including on an app crash, ends the managed tree
/// unless the user explicitly chose to detach it.
pub struct Job {
    job: OwnedHandle,
    root: OwnedHandle,
    output: PipeReader,
    error: PipeReader,
    readers: [std::thread::JoinHandle<()>; 2],
    batch_start: Option<Instant>,
    detached: bool,
}

impl Job {
    pub fn launch(spec: &LaunchSpec, logs: LogBuffer) -> Result<Self, String> {
        let command = CommandLine::new(spec)?;
        Self::spawn(command, &logs)
            .map_err(|error| format!("Windows could not start this project. {error}"))
    }

    fn spawn(command: CommandLine, logs: &LogBuffer) -> io::Result<Self> {
        let job = windows::new_job()?;
        let (output, stdout) = io::pipe()?;
        let (error, stderr) = io::pipe()?;
        let streams = [File::open("NUL")?.into(), stdout.into(), stderr.into()];
        let readers = [
            logs.listen(&output, Stream::Stdout)?,
            logs.listen(&error, Stream::Stderr)?,
        ];
        let batch_start = command.batch.then(Instant::now);
        let root = windows::spawn(Some(&job), command, streams)?;
        Ok(Self {
            job,
            root,
            output,
            error,
            readers,
            batch_start,
            detached: false,
        })
    }

    pub fn pids(&self) -> Result<Vec<u32>, String> {
        windows::pids(&self.job).map_err(|err| format!("Could not list project processes. {err}"))
    }

    /// Return the launcher's exit code only after all descendants have exited.
    pub fn exit_code(&mut self) -> Result<Option<u32>, String> {
        let code = windows::exit_code(&self.root, &self.job)
            .map_err(|err| format!("Could not check the project exit status. {err}"))?;
        // The last pipe writes can outlive the last job member. Don't append an
        // exit marker or start a replacement until the two readers reach EOF.
        // Poll, rather than joining here, so other projects can still be managed.
        Ok(code.filter(|_| self.readers.iter().all(|reader| reader.is_finished())))
    }

    /// Request a single Ctrl+C on the worker thread. A server may ignore it,
    /// so the manager owns the timeout and offers a separate confirmed force stop.
    pub fn request_stop(&self) -> Result<(), String> {
        self.require_managed()?;
        // npm.cmd runs a short prefix lookup before it spawns the real server.
        // Interrupting that lookup can leave the subsequent launch running.
        // Bound this grace to the first second of a batch wrapper's lifetime.
        if let Some(started) = self.batch_start
            && let Some(delay) = Duration::from_secs(1).checked_sub(started.elapsed())
        {
            windows::wait_for_wrapper(&self.root, delay)
                .map_err(|error| format!("Could not check the launcher's status. {error}"))?;
        }
        helper::request_stop(&self.job)
            .map_err(|err| format!("Could not send Ctrl+C. {err}. Force stop is available."))
    }

    /// Call only after explicit user confirmation.
    pub fn force_stop(&self) -> Result<(), String> {
        self.require_managed()?;
        windows::terminate(&self.job)
            .map_err(|err| format!("Could not stop the project processes. {err}"))
    }

    /// The output helper outlives the manager. Its readiness event stays alive
    /// with the inherited pipes, so a new manager can reject a duplicate launch
    /// without ever reopening a job or assuming control of another process.
    pub fn detached_running(profile: &Path, id: u64) -> Result<bool, String> {
        helper::detached_running(profile, id)
            .map_err(|err| format!("Could not check the previous project session. {err}"))
    }

    /// Transfer the pipes and remove kill-on-close when leaving a project running.
    pub fn detach(&mut self, profile: &Path, id: u64) -> Result<(), String> {
        self.require_managed()?;
        helper::detach(&self.job, &self.output, &self.error, profile, id)
            .map_err(|err| format!("Could not leave this project running. {err}"))?;
        self.detached = true;
        Ok(())
    }

    fn require_managed(&self) -> Result<(), String> {
        if self.detached {
            Err("The project is no longer managed by switchboard.".into())
        } else {
            Ok(())
        }
    }
}
