//! Local listeners and development processes. A scan is read-only. Ownership for
//! managed projects comes exclusively from Windows jobs, never from heuristics.

mod classify;
mod metadata;
mod native;
mod ports;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub use native::force_stop_external;
pub use ports::{Endpoint, listeners};

/// A PID alone can name a different process by the time a user clicks Stop.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProcessKey {
    pub pid: u32,
    /// Windows creation FILETIME, or zero when access was denied.
    pub created: u64,
}

#[derive(Debug, Default, Clone)]
pub struct Server {
    pub key: ProcessKey,
    pub name: String,
    pub runtime: String,
    pub exe: PathBuf,
    pub directory: Option<PathBuf>,
    /// Recognized launch tokens only. Never replay this preview as a command.
    pub command: Option<String>,
    pub endpoints: Vec<Endpoint>,
    pub pids: Vec<u32>,
    /// Percentage of total CPU capacity since the preceding sample.
    pub cpu: Option<f32>,
    /// Sum of the processes' private working sets in bytes.
    pub memory: Option<u64>,
    pub uptime: Option<Duration>,
    pub is_dev: bool,
    /// Snapshot-time eligibility only. The operation must recheck the handle.
    pub force_allowed: bool,
    // Most projects have one listener process, even with multiple ports.
    // Only allocate entries for distinct additional owners in the group.
    additional_owners: HashMap<u32, ListenerOwner>,
}

#[derive(Debug, Clone)]
struct ListenerOwner {
    exe: PathBuf,
    command: Option<&'static str>,
    runtime: &'static str,
}

impl Server {
    pub fn owner_runtime(&self, pid: u32) -> Option<&str> {
        if pid == self.key.pid {
            Some(&self.runtime)
        } else {
            self.additional_owners.get(&pid).map(|owner| owner.runtime)
        }
    }

    /// Return the executable of this exact listener, falling back to the
    /// process image name if Windows denied access to the full path.
    pub fn owner_exe(&self, pid: u32) -> Option<&Path> {
        let exe = if pid == self.key.pid {
            &self.exe
        } else {
            &self.additional_owners.get(&pid)?.exe
        };
        (!exe.as_os_str().is_empty()).then_some(exe.as_path())
    }

    /// Never reuse a sibling process's launch preview for a selected port.
    pub fn owner_command(&self, pid: u32) -> Option<&str> {
        if pid == self.key.pid {
            self.command.as_deref()
        } else {
            self.additional_owners.get(&pid)?.command
        }
    }

    /// Force-stop is deliberately unavailable for ambiguous groups of listeners.
    pub fn can_force_stop(&self) -> bool {
        self.force_allowed
            && self.is_dev
            && self.key.pid > 4
            && self.key.pid != std::process::id()
            && self.key.created != 0
            && !self.endpoints.is_empty()
            && self.endpoints.iter().all(|e| e.pid == self.key.pid)
    }
}

#[derive(Debug, Default, Clone)]
pub struct Snapshot {
    pub external: Vec<Server>,
    pub managed: HashMap<u64, Server>,
    pub warnings: Vec<String>,
}

#[derive(Default)]
pub struct Scanner {
    // Samples never survive a PID change or a scan in which the process is absent.
    previous: HashMap<ProcessKey, u64>,
    sampled_at: Option<Instant>,
}

#[derive(Default)]
struct Process {
    key: ProcessKey,
    parent: u32,
    exe: PathBuf,
    runtime: classify::Runtime,
    directory: Option<PathBuf>,
    ticks: Option<u64>,
    cpu: Option<f32>,
    memory: Option<u64>,
    force_allowed: bool,
}

impl Process {
    fn from_entry(entry: native::Entry) -> Self {
        Self {
            key: ProcessKey {
                pid: entry.pid,
                created: 0,
            },
            parent: entry.parent,
            exe: entry.image.into(),
            ..Self::default()
        }
    }
}

impl Scanner {
    /// Call on the background worker. Job membership is supplied by the
    /// supervisor, so access-denied images and launchers that have exited do
    /// not reassign the remaining processes to an unrelated project.
    pub fn scan(
        &mut self,
        managed: &[(u64, Vec<u32>)],
        include_workers: bool,
    ) -> Result<Snapshot, String> {
        // A newly reused PID must not inherit a socket from an earlier process.
        // If a server started mid-scan, it can be identified on the next pass.
        let started = native::now();
        let (endpoints, mut warnings) = ports::snapshot()?;
        let mut jobs = HashMap::new();
        for (id, pids) in managed {
            for &pid in pids {
                jobs.entry(pid).or_insert(*id);
            }
        }
        let mut wanted: HashSet<u32> = endpoints.iter().map(|ep| ep.pid).collect();
        wanted.extend(jobs.keys().copied());
        let entries = native::entries().unwrap_or_else(|error| {
            warnings.push(format!(
                "Process names and child processes may be unavailable. {error}"
            ));
            Vec::new()
        });
        select_related(&entries, &mut wanted, include_workers);
        let owner = native::Owner::current();
        if owner.is_none() {
            warnings
                .push("Cannot verify process ownership. External controls are unavailable.".into());
        }
        let mut processes = HashMap::new();
        for entry in entries {
            if wanted.remove(&entry.pid) {
                // A private console belongs to a job but its Windows host is
                // not part of the project and may outlive the launcher.
                if jobs.contains_key(&entry.pid)
                    && (entry.image.eq_ignore_ascii_case("conhost.exe")
                        || entry.image.eq_ignore_ascii_case("OpenConsole.exe"))
                    && !endpoints.iter().any(|ep| ep.pid == entry.pid)
                {
                    continue;
                }
                processes.insert(entry.pid, native::inspect(entry, owner.as_ref(), started));
            }
        }
        // The socket and process lists cannot be read atomically. Preserve a
        // missing listener as a PID only, without guessing at its current owner.
        for pid in wanted {
            let entry = native::Entry {
                pid,
                parent: 0,
                image: String::new(),
            };
            processes.insert(pid, Process::from_entry(entry));
        }
        self.sample_cpu(&mut processes);
        let mut snapshot = group(&processes, &jobs, endpoints, include_workers);
        snapshot.warnings = warnings;
        Ok(snapshot)
    }

    fn sample_cpu(&mut self, processes: &mut HashMap<u32, Process>) {
        let now = Instant::now();
        let elapsed = self
            .sampled_at
            .replace(now)
            .map(|previous| now.duration_since(previous));
        let capacity =
            elapsed.map(|d| d.as_secs_f64() * 10_000_000.0 * native::processors() as f64);
        let mut next = HashMap::with_capacity(processes.len());
        for process in processes.values_mut() {
            let Some(ticks) = process.ticks else { continue };
            if let Some(&before) = self.previous.get(&process.key)
                && let Some(delta) = ticks.checked_sub(before)
                && let Some(total) = capacity.filter(|&value| value > 0.0)
            {
                process.cpu = Some((delta as f64 * 100.0 / total).min(100.0) as f32);
            }
            next.insert(process.key, ticks);
        }
        self.previous = next;
    }
}

/// Unless background workers are enabled, only inspect the connected runtime
/// processes of actual listeners. Stop at terminal and shell boundaries.
fn select_related(entries: &[native::Entry], wanted: &mut HashSet<u32>, include_workers: bool) {
    let candidates: HashSet<_> = entries
        .iter()
        .filter(|entry| classify::by_name(&entry.image).known())
        .map(|entry| entry.pid)
        .collect();
    if include_workers {
        wanted.extend(candidates);
        return;
    }
    let mut links: HashMap<u32, Vec<u32>> = HashMap::new();
    for entry in entries {
        // A compiled listener can have a project-specific executable name
        // even though its immediate launcher is recognizable (e.g. Cargo).
        if (candidates.contains(&entry.pid) || wanted.contains(&entry.pid))
            && candidates.contains(&entry.parent)
        {
            links.entry(entry.pid).or_default().push(entry.parent);
            links.entry(entry.parent).or_default().push(entry.pid);
        }
    }
    let mut queue: Vec<_> = wanted.iter().copied().collect();
    while let Some(pid) = queue.pop() {
        if let Some(adjacent) = links.get(&pid) {
            queue.extend(adjacent.iter().copied().filter(|next| wanted.insert(*next)));
        }
    }
}

#[derive(PartialEq, Eq, Hash, Copy, Clone)]
enum Group {
    Job(u64),
    External(u32),
}

/// External grouping is presentational only. Restrict it to verified runtime
/// relatives in the same working directory. Reused (younger) parents are
/// rejected. Strictly decreasing creation times also prevent cycles.
fn group_for(
    process: &Process,
    processes: &HashMap<u32, Process>,
    jobs: &HashMap<u32, u64>,
) -> Group {
    if let Some(&id) = jobs.get(&process.key.pid) {
        return Group::Job(id);
    }
    let mut root = process;
    while let Some(parent) = processes.get(&root.parent) {
        if jobs.contains_key(&root.parent)
            || parent.key.created == 0
            || parent.key.created >= root.key.created
            || !parent.runtime.known()
            || !root.runtime.known()
            || root.directory.is_none()
            || parent.directory != root.directory
        {
            break;
        }
        root = parent;
    }
    Group::External(root.key.pid)
}

fn group(
    processes: &HashMap<u32, Process>,
    jobs: &HashMap<u32, u64>,
    endpoints: Vec<Endpoint>,
    include_workers: bool,
) -> Snapshot {
    let mut groups: HashMap<Group, Server> = HashMap::new();
    for process in processes.values() {
        let id = group_for(process, processes, jobs);
        groups.entry(id).or_default().pids.push(process.key.pid);
    }
    for endpoint in endpoints {
        let id = group_for(&processes[&endpoint.pid], processes, jobs);
        groups.entry(id).or_default().endpoints.push(endpoint);
    }
    let now = native::now();
    let mut snapshot = Snapshot::default();
    for (id, mut server) in groups {
        server.pids.sort_unstable();
        let managed = matches!(id, Group::Job(_));
        let primary = server.endpoints.first().map(|ep| ep.pid).or_else(|| {
            server.pids.iter().copied().find(|pid| {
                let runtime = processes[pid].runtime;
                (include_workers && runtime.worker) || (managed && runtime.known())
            })
        });
        if primary.is_none() && !managed {
            continue;
        }
        let process = &processes[&primary.unwrap_or(server.pids[0])];
        server.key = process.key;
        server.exe = process.exe.clone();
        server.runtime = process.runtime.label.into();
        server.directory = process.directory.clone();
        server.command = process.runtime.preview.map(String::from);
        for endpoint in &server.endpoints {
            if endpoint.pid != server.key.pid {
                server
                    .additional_owners
                    .entry(endpoint.pid)
                    .or_insert_with(|| {
                        let owner = &processes[&endpoint.pid];
                        ListenerOwner {
                            exe: owner.exe.clone(),
                            command: owner.runtime.preview,
                            runtime: owner.runtime.label,
                        }
                    });
            }
        }
        server.name = server
            .directory
            .as_ref()
            .and_then(|path| path.file_name())
            .or_else(|| server.exe.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("PID {}", server.key.pid));
        server.is_dev = managed || process.runtime.known();
        server.force_allowed = !managed && process.force_allowed;
        if process.key.created > 0 {
            server.uptime = now
                .checked_sub(process.key.created)
                .map(|elapsed| Duration::from_micros(elapsed / 10));
        }
        server.cpu = server
            .pids
            .iter()
            .map(|pid| processes[pid].cpu)
            .sum::<Option<f32>>()
            .map(|total| total.min(100.0));
        server.memory = server.pids.iter().map(|pid| processes[pid].memory).sum();
        match id {
            Group::Job(project) => {
                snapshot.managed.insert(project, server);
            }
            Group::External(_) => snapshot.external.push(server),
        }
    }
    snapshot.external.sort_unstable_by_key(|s| s.key.pid);
    snapshot
}
