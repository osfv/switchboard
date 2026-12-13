//! Run in isolation with --release --ignored --nocapture. These are measurements
//! of the optimized test process, including the manager, real native controls
//! and GDI rendering but excluding Explorer, desktop composition and child CPU.

use super::*;
use std::time::Duration;
use windows_sys::Win32::{
    Foundation::FILETIME,
    System::{ProcessStatus::*, Threading::*},
};

struct Sample {
    time: Instant,
    cpu: Duration,
    working: usize,
    private: usize,
    handles: u32,
    gdi: u32,
    user: u32,
}

impl Sample {
    fn now() -> Self {
        let ticks = |v: FILETIME| ((v.dwHighDateTime as u64) << 32) + v.dwLowDateTime as u64;
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let mut created = FILETIME::default();
        let mut exited = FILETIME::default();
        let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
        memory.cb = size_of_val(&memory) as u32;
        let mut handles = 0;
        // SAFETY: all queries target the current test process. All pointers
        // refer to writable output buffers of the requested Windows types.
        unsafe {
            let process = GetCurrentProcess();
            assert_ne!(
                GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user),
                0
            );
            assert_ne!(
                K32GetProcessMemoryInfo(process, (&raw mut memory).cast(), memory.cb),
                0
            );
            assert_ne!(GetProcessHandleCount(process, &mut handles), 0);
            Self {
                time: Instant::now(),
                cpu: Duration::from_nanos((ticks(kernel) + ticks(user)) * 100),
                working: memory.WorkingSetSize,
                private: memory.PrivateUsage,
                handles,
                gdi: GetGuiResources(process, GR_GDIOBJECTS),
                user: GetGuiResources(process, GR_USEROBJECTS),
            }
        }
    }

    fn report(&self, name: &str) -> Self {
        let after = Self::now();
        let elapsed = after.time.duration_since(self.time);
        let cpu = after.cpu - self.cpu;
        let processors = std::thread::available_parallelism().unwrap().get();
        let percent = 100.0 * cpu.as_secs_f64() / elapsed.as_secs_f64() / processors as f64;
        let mib = |n| n as f64 / 1048576.0;
        eprintln!(
            "{name} in {elapsed:.3?} with {cpu:?} CPU time ({percent:.4}% of {processors} CPUs)"
        );
        eprintln!(
            "  working {:.2} -> {:.2} MiB, private commit {:.2} -> {:.2} MiB, handles {} -> {}, GDI {} -> {}, USER {} -> {}",
            mib(self.working),
            mib(after.working),
            mib(self.private),
            mib(after.private),
            self.handles,
            after.handles,
            self.gdi,
            after.gdi,
            self.user,
            after.user
        );
        after
    }
}

fn idle(surface: &mut Surface, app: &mut App, events: &mpsc::Receiver<Event>, seconds: u64) {
    let before = Sample::now();
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut scans = 0;
    while let Ok(event) = events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        match event {
            Event::Update(report) => {
                app.apply_report(report);
                assert_eq!(app.report.managed_count(), 3);
                if !app.hidden {
                    surface.render(app.view(1044, 691), 96);
                }
                scans += 1;
            }
            Event::Message(Notice::Error, e) => panic!("Fixture failed: {e}"),
            _ => (),
        }
    }
    assert!(scans > 0);
    before.report(&format!(
        "{} with {scans} scans",
        if app.hidden {
            "Hidden"
        } else {
            "Visible model"
        }
    ));
}

#[test]
#[ignore = "release measurement with npm, Node.js and Python, takes about a minute"]
fn measure_workspace() {
    live::with_workspace(|surface, app, events, _| {
        app.select(Key::Project(2).into());
        surface.render(app.view(1044, 691), 96);
        idle(surface, app, events, 16);
        app.visibility(false);
        idle(surface, app, events, 32);
        app.visibility(true);

        // Warm both views before looking for leaked controls and GDI objects.
        let cycle = |app: &mut App, surface: &mut Surface| {
            let t = Instant::now();
            app.filter_commands(String::new());
            surface.render(app.view(1044, 691), 96);
            let elapsed = t.elapsed();
            app.palette = None;
            surface.render(app.view(1044, 691), 96);
            elapsed
        };
        cycle(app, surface);
        let start = Sample::now();
        let mut timings = (0..200).map(|_| cycle(app, surface)).collect::<Vec<_>>();
        let end = start.report("200 palette open / close cycles");
        timings.sort_unstable();
        eprintln!(
            "  palette open median {:?}, p95 {:?}",
            timings[99], timings[189]
        );
        assert!(end.gdi <= start.gdi + 2 && end.user <= start.user + 2);

        app.show_logs = true;
        app.changed(Field::Logs, "completed".into());
        let port = app.report.snapshot.managed[&2].endpoints[0].port;
        let start = Sample::now();
        live::request(port, "/flood", 200);
        let mut longest = Duration::ZERO;
        let mut frames = 0;
        loop {
            let t = Instant::now();
            if app.tick() {
                surface.render(app.view(1044, 691), 96);
                frames += 1;
            }
            longest = longest.max(t.elapsed());
            if app
                .logs
                .lines
                .last()
                .is_some_and(|l| l.text == "Finished 250000 requests")
            {
                break;
            }
            assert!(start.time.elapsed() < Duration::from_secs(12));
            std::thread::sleep(Duration::from_millis(160));
        }
        start.report("250000 lines through a real stdout pipe, filter enabled");
        assert_eq!(app.logs.lines.len(), 2000);
        assert_eq!(app.logs.matches.len(), 1999);
        eprintln!("  refreshes {frames}, longest snapshot/filter/render {longest:?}");
        sustained_output(surface, app, port);
    });
}

fn sustained_output(surface: &mut Surface, app: &mut App, port: u16) {
    let start = Sample::now();
    live::request(port, "/stream", 200);
    app.changed(Field::Logs, "batch".into());
    let mut refreshes = 0;
    let mut longest = Duration::ZERO;
    let mut paused = false;
    loop {
        std::thread::sleep(Duration::from_millis(160));
        let t = Instant::now();
        if app.tick() {
            surface.render(app.view(1044, 691), 96);
            refreshes += 1;
        }
        longest = longest.max(t.elapsed());
        if app
            .logs
            .lines
            .last()
            .is_some_and(|l| l.text == "Stream complete")
        {
            break;
        }
        // Scrolling into earlier output pins the view while the producer
        // continues to evict older entries from the bounded history.
        if !paused && refreshes == 3 {
            app.scroll_to(Scroll::Output, 0, 5);
            let revision = app.logs.revision;
            let first = app.logs.lines[0].id;
            std::thread::sleep(Duration::from_millis(480));
            assert!(!app.tick());
            assert_eq!(app.logs.lines[0].id, first);
            assert_eq!(app.logs.revision, revision);
            assert_ne!(Some(app.report.runs[&2].logs.revision()), revision);
            app.logs.paused = false;
            paused = true;
        }
        assert!(start.time.elapsed() < Duration::from_secs(15));
    }
    start.report("120000 additional lines, including a 480 ms pause");
    eprintln!("  refreshes {refreshes}, longest snapshot/filter/render {longest:?}");
    assert!(paused && refreshes >= 5);
    assert_eq!(app.logs.lines.len(), 2000);
    assert_eq!(app.logs.matches.len(), 1999);
    assert!(app.logs.lines[0].text.contains("batch 118"));
}
