//! Opt-in integration test and client-area screenshot fixture. The sample
//! projects live only in this test and bind to ephemeral loopback ports.

use super::{support::Folder, *};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command as Process, Stdio};
use std::time::Duration;
use switchboard::{config, engine, runtime};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

const SERVER: &str = r#"
const http = require("node:http");
for (const name of process.argv.slice(2)) {
    const server = http.createServer(async (req, res) => {
        const status = req.url === "/missing" ? 404 : 200;
        res.writeHead(status, {"Content-Type": "application/json"});
        res.end(JSON.stringify({name, status}));
        const log = status === 200 ? console.log : console.error;
        log(req.method, req.url, status);
        if (req.url === "/flood") {
            for (let i = 0; i < 250000; i++) {
                if (!process.stdout.write("Request " + i + " completed\n")) {
                    await new Promise(resolve => process.stdout.once("drain", resolve));
                }
            }
            console.log("Finished 250000 requests");
        }
        if (req.url === "/stream") {
            for (let batch = 0; batch < 120; batch++) {
                const lines = "Output from batch " + batch + "\n";
                if (!process.stdout.write(lines.repeat(1000))) {
                    await new Promise(resolve => process.stdout.once("drain", resolve));
                }
                await new Promise(resolve => setTimeout(resolve, 25));
            }
            console.log("Stream complete");
        }
    });
    server.listen(0, "127.0.0.1", () => {
        console.log(name, "listening on http://127.0.0.1:" + server.address().port);
    });
}
setTimeout(() => process.exit(1), 120000).unref();
"#;

fn projects(folder: &Folder) -> Config {
    let mut cfg = Config::default();
    cfg.settings.theme = Theme::Dark;
    folder.write(
        "atlas-web/package.json",
        r#"{"name":"atlas-web","scripts":{"dev":"node server.js Web"}}"#,
    );
    folder.write("atlas-web/server.js", SERVER);
    folder.write("catalog-api/server.js", SERVER);
    folder.write(
        "event-worker/worker.js",
        "console.log('Waiting for events'); setTimeout(() => process.exit(0), 120000);",
    );
    let mut web = config::detect(&folder.path().join("atlas-web"))
        .unwrap()
        .project;
    assert_eq!(web.args, ["run", "dev"]);
    web.id = 1;
    web.env.insert("npm_config_offline".into(), "true".into());
    web.env
        .insert("npm_config_update_notifier".into(), "false".into());
    cfg.projects.push(web);
    for (id, name, args) in [
        (2, "catalog-api", vec!["server.js", "Catalog", "Metrics"]),
        (3, "event-worker", vec!["worker.js"]),
    ] {
        cfg.projects.push(Project {
            id,
            name: name.into(),
            program: "node".into(),
            directory: folder.path().join(name),
            args: args.into_iter().map(String::from).collect(),
            ..Default::default()
        });
    }
    for p in &mut cfg.projects {
        p.env.insert("NODE_OPTIONS".into(), String::new());
    }
    cfg.workspaces.push(Workspace {
        id: 4,
        name: "Atlas development".into(),
        projects: vec![2, 3, 1],
    });
    cfg.validate().unwrap();
    cfg
}

fn start_external(folder: &Folder) -> (Child, u32) {
    folder.write(
        "docs-preview/app.py",
        r#"
from http.server import BaseHTTPRequestHandler, HTTPServer
import os, sys, threading
class Docs(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b'docs')
    def log_message(self, *args):
        pass
with HTTPServer(('127.0.0.1',0), Docs) as server:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    print(os.getpid(), flush=True)
    sys.stdin.buffer.read(1)
    server.shutdown()
"#,
    );
    let mut child = Process::new("python.exe")
        .current_dir(folder.path().join("docs-preview"))
        .args(["-I", "-S", "app.py"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    (child, line.trim().parse().unwrap())
}

pub(super) fn request(port: u16, path: &str, code: u16) {
    let destination = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let timeout = Duration::from_secs(3);
    let mut tcp = TcpStream::connect_timeout(&destination, timeout).unwrap();
    tcp.set_read_timeout(Some(timeout)).unwrap();
    write!(
        tcp,
        "GET {path} HTTP/1.0\r\nHost: localhost\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    tcp.read_to_string(&mut response).unwrap();
    assert!(
        response
            .lines()
            .next()
            .unwrap()
            .contains(&format!(" {code} ")),
        "{response}"
    );
}

fn next_report(rx: &mpsc::Receiver<Event>, external: u32) -> Report {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap()
        {
            Event::Update(mut report) => {
                // Capture only known fixture PIDs. Never include a developer's
                // own services, file paths or command lines in public images.
                report.snapshot.external.retain(|s| s.key.pid == external);
                assert!(report.snapshot.warnings.is_empty());
                return report;
            }
            Event::Message(Notice::Error, e) => panic!("Fixture failed: {e}"),
            _ => (),
        }
    }
}

fn capture(surface: &mut Surface, app: &mut App, name: &str, w: i32, h: i32, dpi: i32) {
    let dir = Path::new("target/verification");
    std::fs::create_dir_all(dir).unwrap();
    let frame = app.view(w, h);
    assert_layout(&frame);
    surface.save(frame, dpi, &dir.join(format!("{name}.bmp")));
}

pub(super) fn with_workspace(
    run: impl FnOnce(&mut Surface, &mut App, &mpsc::Receiver<Event>, u32),
) {
    static HELPER: std::sync::Once = std::sync::Once::new();
    HELPER.call_once(|| {
        let binary = std::env::current_exe().unwrap();
        let helper = binary
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("switchboard.exe");
        assert!(helper.is_file(), "Build switchboard first");
        runtime::set_helper_executable(helper).unwrap();
    });
    let folder = Folder::new();
    let mut surface = Surface::new();
    let cfg = projects(&folder);
    let (mut docs, pid) = start_external(&folder);
    let (out, rx) = mpsc::channel();
    let (tx, worker) = engine::spawn(
        folder.path().join("settings.dat"),
        cfg.clone(),
        true,
        move |event| {
            let _ = out.send(event);
        },
    )
    .unwrap();
    let mut app = App::new(cfg, tx.clone(), false);
    tx.send(Command::Control(Target::Workspace(4), Operation::Launch))
        .unwrap();
    let started = Instant::now();
    loop {
        let report = next_report(&rx, pid);
        let ready = report
            .snapshot
            .managed
            .get(&1)
            .is_some_and(|s| s.endpoints.len() == 1)
            && report
                .snapshot
                .managed
                .get(&2)
                .is_some_and(|s| s.endpoints.len() == 2)
            && report
                .runs
                .get(&3)
                .is_some_and(|r| r.phase == Phase::Running)
            && report.snapshot.external.len() == 1;
        app.apply_report(report);
        if ready {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "Timeout waiting for the workspace"
        );
    }
    assert!(app.report.snapshot.managed[&1].pids.len() > 1);
    assert_eq!(app.report.snapshot.external[0].runtime, "Python");
    for server in app
        .report
        .snapshot
        .managed
        .values()
        .chain(&app.report.snapshot.external)
    {
        for endpoint in &server.endpoints {
            assert!(endpoint.address.is_loopback());
            request(endpoint.port, "/", 200);
        }
    }
    let api = app.report.snapshot.managed[&2].endpoints[0].port;
    for path in [
        "/health",
        "/products",
        "/products/12",
        "/missing",
        "/categories",
    ] {
        request(api, path, if path == "/missing" { 404 } else { 200 });
    }
    // Let the normal refresh interval sample CPU and both output pipes.
    app.apply_report(next_report(&rx, pid));
    assert_eq!(app.count(), 4);
    assert!(
        app.report.runs[&2]
            .logs
            .shared_snapshot()
            .iter()
            .any(|line| line.stream == runtime::Stream::Stderr && line.text.contains("404"))
    );
    eprintln!("3 managed projects, 1 external, 4 real TCP listeners, 9 HTTP responses verified");
    run(&mut surface, &mut app, &rx, pid);
    tx.send(Command::Exit(ExitPolicy::Stop)).unwrap();
    loop {
        match rx.recv_timeout(Duration::from_secs(15)).unwrap() {
            Event::ExitReady => break,
            Event::ExitBlocked | Event::Message(Notice::Error, _) => {
                panic!("Failed to stop workspace")
            }
            _ => (),
        }
    }
    worker.join().unwrap();
    assert!(docs.try_wait().unwrap().is_none());
    assert!(docs.wait().unwrap().success());
}

#[test]
#[ignore = "requires a matching cargo build, npm, Node.js and Python on PATH"]
fn capture_live_views() {
    with_workspace(|surface, app, _, _| {
        app.select(Key::Project(2).into());
        capture(surface, app, "running", 1044, 691, 96);
        capture(surface, app, "compact", 776, 533, 120);
        capture(surface, app, "running-hidpi", 1044, 691, 144);
        app.filter_commands(String::new());
        app.focus = Some(Focus::Field(Field::Command));
        capture(surface, app, "palette", 1044, 691, 96);
        app.palette = None;
        app.focus = None;
        app.show_logs = true;
        app.cfg.settings.theme = Theme::Light;
        capture(surface, app, "logs", 1044, 691, 96);
        app.logs.expanded = true;
        capture(surface, app, "expanded", 1044, 691, 96);
        app.changed(Field::Logs, "missing".into());
        assert_eq!(app.logs.matches.len(), 1);
        app.locate(Key::Workspace(4).into());
        capture(surface, app, "workspace", 1044, 691, 96);
        app.navigate(Page::Ports);
        assert_eq!(app.items().len(), 4);
        app.select(app.items()[0]);
        capture(surface, app, "ports", 1044, 691, 96);
        app.cfg.settings.theme = Theme::Dark;
        app.editor = Some(Editor::settings(app.cfg.settings.clone()));
        capture(surface, app, "settings", 1044, 691, 96);
        capture(surface, app, "settings-small", 776, 451, 96);
        app.editor = Some(Editor::project(Project::default()));
        capture(surface, app, "project-small", 776, 451, 96);
        app.editor.as_mut().unwrap().tab = 1;
        capture(surface, app, "options-small", 776, 451, 96);
    });
}
