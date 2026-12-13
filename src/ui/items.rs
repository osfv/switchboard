//! Shared list and palette queries. Operates entirely on the latest local report.

use super::*;
use std::cmp::Ordering;

impl App {
    pub(super) fn filters(&self) -> [&'static str; 3] {
        match self.page {
            Page::Projects => ["All projects", "Pinned only", "Stopped or failed"],
            Page::Ports => ["All TCP listeners", "Development only", "Loopback only"],
            _ => ["All running projects", "Managed only", "External only"],
        }
    }

    pub(super) fn items(&self) -> Vec<Item> {
        let mut items = vec![];
        match self.page {
            Page::Workspaces => items.extend(
                self.cfg
                    .workspaces
                    .iter()
                    .map(|w| Item::from(Key::Workspace(w.id))),
            ),
            Page::Projects => items.extend(
                self.cfg
                    .projects
                    .iter()
                    .map(|p| Item::from(Key::Project(p.id))),
            ),
            Page::Running | Page::Ports => {
                let ports = self.page == Page::Ports;
                let mut add = |key| {
                    if ports {
                        if let Some(s) = self.server(key) {
                            items.extend(s.endpoints.iter().map(|&e| Item {
                                key,
                                endpoint: Some(e),
                            }));
                        }
                    } else {
                        items.push(Item::from(key));
                    }
                };
                for p in &self.cfg.projects {
                    if self.report.active(p.id) {
                        add(Key::Project(p.id));
                    }
                }
                for server in &self.report.snapshot.external {
                    if ports || server.is_dev {
                        add(Key::External(server.key));
                    }
                }
            }
        }
        let q = self.search.trim().to_lowercase();
        items.retain(|i| {
            let show = match (self.page, self.filter) {
                (Page::Running, 1) => matches!(i.key, Key::Project(_)),
                (Page::Running, 2) => matches!(i.key, Key::External(_)),
                (Page::Projects, 1) => self.pinned(i.key),
                (Page::Projects, 2) => !self.phase(i.key).active(),
                (Page::Ports, 1) => {
                    matches!(i.key, Key::Project(_)) || self.server(i.key).is_some_and(|s| s.is_dev)
                }
                (Page::Ports, 2) => i.endpoint.is_some_and(|e| e.address.is_loopback()),
                _ => true,
            };
            show && (q.is_empty() || self.searchable(*i).to_lowercase().contains(&q))
        });
        items.sort_by(|a, b| {
            let (s, t) = (self.server(a.key), self.server(b.key));
            let ord = match self.sort {
                Sort::Name => Ordering::Equal,
                Sort::Port => self.port(*a).cmp(&self.port(*b)),
                Sort::Memory => s.and_then(|s| s.memory).cmp(&t.and_then(|s| s.memory)),
                Sort::Cpu => s
                    .and_then(|s| s.cpu)
                    .unwrap_or(-1.0)
                    .total_cmp(&t.and_then(|s| s.cpu).unwrap_or(-1.0)),
                Sort::Uptime => s.and_then(|s| s.uptime).cmp(&t.and_then(|s| s.uptime)),
                Sort::Pid => self.pid(*a).cmp(&self.pid(*b)),
                Sort::Runtime => self.runtime(*a).cmp(self.runtime(*b)),
                Sort::Status => self.phase(a.key).label().cmp(self.phase(b.key).label()),
            }
            .then_with(|| {
                self.name(a.key)
                    .to_lowercase()
                    .cmp(&self.name(b.key).to_lowercase())
            });
            let ord = if self.desc { ord.reverse() } else { ord };
            if self.page == Page::Projects {
                self.pinned(b.key).cmp(&self.pinned(a.key)).then(ord)
            } else {
                ord
            }
        });
        items
    }

    pub(super) fn pinned(&self, key: Key) -> bool {
        matches!(key,Key::Project(id) if self.project(id).is_some_and(|p|p.pinned))
    }

    pub(super) fn runtime(&self, item: Item) -> &str {
        let key = item.key;
        if let Some(endpoint) = item.endpoint {
            return self
                .server(key)
                .and_then(|s| s.owner_runtime(endpoint.pid))
                .filter(|label| !label.is_empty())
                .unwrap_or("—");
        }
        if let Key::Project(id) = key {
            if let Some(run) = self.report.runs.get(&id).filter(|r| r.phase.active()) {
                if !run.runtime.is_empty() {
                    return &run.runtime;
                }
            } else if let Some(p) = self.project(id)
                && !p.runtime.is_empty()
            {
                return &p.runtime;
            }
        }
        self.server(key)
            .map(|s| s.runtime.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("—")
    }

    pub(super) fn pid(&self, item: Item) -> Option<u32> {
        item.endpoint
            .map(|e| e.pid)
            .or_else(|| self.server(item.key).map(|s| s.key.pid))
            .filter(|&p| p != 0)
    }

    pub(super) fn port(&self, item: Item) -> Option<u16> {
        self.endpoint(item)
            .map(|e| e.port)
            .or_else(|| match item.key {
                Key::Project(id) => self.project(id)?.expected_port(),
                _ => None,
            })
    }

    pub(super) fn searchable(&self, i: Item) -> String {
        let mut text = format!("{} {}", self.name(i.key), self.runtime(i));
        if let Some(s) = self.server(i.key) {
            let owner = self
                .pid(i)
                .and_then(|pid| s.owner_exe(pid))
                .unwrap_or(&s.exe);
            text.push_str(&format!(
                " {}",
                owner.file_name().unwrap_or_default().to_string_lossy()
            ));
            if let Some(e) = i.endpoint {
                text.push_str(&format!(" {} {} {}", e.port, e.address, e.pid));
            } else {
                for e in &s.endpoints {
                    text.push_str(&format!(" {} {}", e.port, e.address));
                }
                for pid in &s.pids {
                    text.push_str(&format!(" {pid}"));
                }
            }
        }
        if let Key::Project(id) = i.key
            && let Some(p) = self.project(id)
        {
            text.push_str(&format!(" {}", p.command_preview()));
            if i.endpoint.is_none()
                && let Some(port) = p.expected_port()
            {
                text.push_str(&format!(" {port}"));
            }
        }
        if let Key::Workspace(id) = i.key
            && let Some(w) = self.workspace(id)
        {
            for id in &w.projects {
                text.push_str(&format!(" {}", self.name(Key::Project(*id))));
            }
        }
        text
    }
}
