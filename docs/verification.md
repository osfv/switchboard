# Windows verification

Tested on 13 December 2026 on Windows 11 Pro x64, build 26200. The machine had a Core i5-11400F with 12 logical processors and 16 GB of RAM. The build used Rust and Cargo 1.92.0 with the x64 MSVC target. Live tests used Node.js 22.18.0, npm 10.9.3 and Python 3.11.15.

## Release artifacts for 0.1.1

| Artifact | Size | SHA-256 |
| --- | ---: | --- |
| `switchboard.exe` | 1,468,928 bytes | `fd5b98dcdf30f9e714570e81533b3c8559f64544b93281cf4d3f0c951cc6a543` |
| `switchboard-windows-x64.zip` | 696,293 bytes | `e9c5e3424416fd3179b7ea19a884461f0497c04d058d6184afb79ad378134a0c` |

The executable is an unsigned Windows GUI PE for x64. `dumpbin` showed Windows system imports with no separate MSVC runtime DLL dependency. The embedded manifest extracted with `mt.exe` requests `asInvoker`, Per-Monitor V2 DPI awareness and long path support. The version resource identifies switchboard 0.1.1. The portable ZIP contains the tested executable, getting-started guide, MIT license and third-party notices. Each archived entry matched its source by SHA-256. A byte scan found no local builder profile paths after release path remapping.

## What ran

**67 standard tests and five opt-in tests passed** in the optimized build. Rustfmt and Clippy passed with warnings denied. The opt-in suites use real local processes and write temporary fixtures. The helper tests execute the release `switchboard.exe` through its private console and output-draining modes.

| Area | Evidence |
| --- | --- |
| Discovery | IPv4 and IPv6 loopback, two ports on one child, independent Python and Node servers, executable and runtime for each PID, private working set and CPU deltas. A separate mixed-runtime assertion supplies a simulated job membership list to the scanner. |
| Ownership | Rejected stale creation times and a managed PID submitted for external termination. Successfully stopped a freshly spawned external test listener, rejected its now-stale identity and confirmed a second test server was still alive. |
| Workspaces | Started a real npm wrapper and child, a two-port API and a worker without a listener. An external Python server stayed independent. Verified nine HTTP responses across four listening sockets, including a deliberate 404 recorded on stderr. |
| Lifecycle | Concurrent launch requests, duplicate paths, port collisions, missing folders and executables, nonzero exits, restart ordering, cancellation, delayed graceful shutdown, refusal to exit on timeout, and an explicitly requested force stop. Checked job cleanup after the last handle closed and that unrelated test consoles survived Ctrl+C. |
| Exit and restart | Prompt requested during startup, persisted automatic launch, output drain after the original host exited, duplicate prevention on reopening a detached project, and stale force confirmation after a restart. |
| Settings | Unicode paths with spaces, argument round trips, environment validation, loopback URL restrictions, DPAPI round trips, malformed or oversized files, interrupted writes and a blocked file replacement. Detection tests covered package scripts, virtual environments, framework markers and polyglot folders. |
| Logs | Both pipes, ANSI and OSC across reads, partial UTF-8, CRLF, clear, truncation and retention bounds, busy snapshots, a real process returning 259, a burst and a sustained stream. |
| Rendering | Main pages and editor tabs at five logical sizes from 776 × 451 to 1920 × 1000. Separate GDI tests exercised 96, 120, 144 and 192 DPI with light and dark colors. Tested selection after resizing the list, Tab order, command search and refreshing stale tray results. |

## Windows regressions in 0.1.1

- **Add project** could lose clicks when the toolbar and the empty list offered the same command. A redraw moved the captured button from the toolbar to the center of the page. A test sends a press, redraws the window, then sends a move and release at the original screen position. The test failed on the old control order. With stable ordering, both buttons on Running and Projects open the project editor and request focus in the directory field. The same check covers New workspace and View projects.
- **Pointer feedback** now distinguishes two buttons with the same action. A rendering test checks which button changes color. Hidden child windows receive real mouse-leave notifications. Tests check re-entry and a delayed leave after moving to another control.
- **Graceful Stop** could time out under a launcher that disables Ctrl+C. A separate Windows process group reproduced the failure. After the fix, the target handles Ctrl+C and the neighboring project stays running. An independent check used a GUI launcher to relay the same test from a process that ignored Ctrl+C.
- **Windows integration** tests verify that a text control removes its custom callback before forwarding its final destruction message. A shell worker test verifies nested single-threaded COM initialization and cleanup without opening a browser or folder.

The four pointer and click tests passed in ten fresh test processes. All 40 Add project clicks reached the editor.

## Visual checks and transient paint regression

A 0.1.0 debug build was exercised interactively on Windows with a temporary profile. Checks included dark and light appearance, the normal-size window, an empty list and a populated workspace, typing a Unicode folder path, npm command detection, saving without launching, Ctrl+N, Ctrl+S, Ctrl+comma, the registered Ctrl+Alt+Space shortcut, fuzzy search and Enter. Closing to the tray left the process alive. Launching again restored the original window. With tray hiding disabled, closing exited the idle application.

Opening commands, changing pages and toggling Details and Logs could briefly flash white. An isolated Windows test sent the native background-erase message to each owner-drawn button using a memory bitmap. Before the fix, Windows painted `#f0f0f0` on 10 buttons on Running, 9 in the palette, 25 on Projects and 33 in each inspector state. The fix supplies a null background brush and leaves painting to the existing shared image. The regression test now covers the search fields and the return from the palette to Running as well. It records **zero light background fills** across those transitions. This checks an intermediate step that a settled screenshot misses.

The [running list](images/running.png), [palette](images/palette.png), [logs](images/logs.png), [ports](images/ports.png), [workspace](images/workspace.png), [settings](images/settings.png) and [compact view](images/compact.png) come from the optimized 0.1.1 Windows client renderer. The capture session used an isolated profile, temporary projects on loopback ports 3000, 5173, 8000 and 9090, and a live workspace restart. The renderer drew into a Windows GDI bitmap with hidden native controls. Only test services appear in the captures. The automated rerun uses ephemeral ports. The images omit title bars, the system caret and desktop composition. No example projects ship in the application.

Inspection found a truncated ownership label, an abbreviated multi-port indicator and overlapping notification hit areas at small sizes. Adjusted columns and spacing were checked again at reduced dimensions. Normal text, secondary text and status colors measured at least 4.88 to 1 against the tested field, row, hover and selection backgrounds. This color check covers design values, not the appearance of every antialiased pixel or a complete accessibility audit.

## Measurements

These are observations from this machine. CPU is process time divided by wall time and 12 logical processors. Working set includes shared pages. Private commit is a separate measure. Child runtimes are outside the measured process.

The optimized harness ran the scanner, supervisor, actual jobs, log readers, view layout, GDI rendering and native control reconciliation in a Windows test process. It had three managed projects, one external server and four listening ports. The visible-mode test drew the client into memory. Explorer, the tray icon, foreground activation, desktop presentation and the ordinary window message loop were outside the benchmark.

| Check | Observed result |
| --- | --- |
| TCP and process discovery | Initial scan 1.51 ms. Across 100 subsequent scans, median 0.78 ms and p95 1.24 ms. The handle count was 85 before and after the run. |
| Visible model, 16 s, five scans | 31.25 ms process CPU, about 0.016% of total capacity or 0.20% of one logical processor. Working set 13.75 → 13.99 MiB, private commit 3.53 → 3.87 MiB. |
| Hidden mode, 32 s, three scans | No measurable increase in the CPU counter. Working set 13.99 → 14.04 MiB, private commit 3.87 → 4.04 MiB. Work below the measurement resolution can register as zero. |
| 200 palette open and close cycles | Opening took 18.10 ms median and 30.41 ms p95. Kernel handles remained at 195, GDI objects at 19 and USER objects at 53. |
| 250,000-line burst from Node stdout | The completion marker reached the filtered viewer in 484 ms, including the 160 ms polling cadence. The one visible refresh took 10.41 ms. The viewer retained exactly 2,000 lines. |
| 120,000 more lines over 3.16 s | 16 live refreshes, longest snapshot, filter and render 8.48 ms. A 480 ms pause held the displayed history while the writer advanced. Resuming reached the last batch. |
| Original 0.1.0 debug application | A 24.12 s sample after interactive testing ended at 38.47 MiB working set and 8.35 MiB private commit with 458 handles throughout and no measurable CPU counter increase. The window state was uncontrolled. |

The scanner and performance tests are short runs. Timing changes with machine load, available process metadata, number of listeners and runtime behavior. These figures do not establish cold startup time, end-to-end keyboard latency, a production working set or leak freedom over days.

## Known limits and remaining checks

- The release helper modes ran directly. The original 0.1.0 release window also opened and responded. The 0.1.1 click and paint checks ran on private hidden Windows controls. They did not involve physical mouse input or a foreground session in the patched build.
- The tray menu actions, notifications under different Windows policies, Explorer restart recovery, real Windows sign-in, shell launches into different editor and terminal installations, screen readers and moving between physical monitors at different DPI remain unverified. Automated resizing and DPI rendering used logical sizes and Windows memory surfaces. No real startup preference was changed during testing.
- Discovery covers local TCP listeners, not UDP or processes hidden inside other operating systems. Process metadata can be missing. Runtime and external process grouping are best-effort. An external listener is never adopted as a managed job.
- A port can change owners after a scan. Preflight sees explicit launch hints and cannot predict every framework default, dynamic bind or shared port. Listening is a socket state. Workspace launch order does not check HTTP health.
- Managed exit status is the launcher’s exit code after the job empties. A successful wrapper can hide a later worker failure. Programs using multiple consoles or ignoring Ctrl+C may need explicit intervention. Detached sessions cannot be reattached. The duplicate guard for a detached project lasts while its pipe helper is alive.
- Noninteractive programs work best. Standard input is closed to the project, output is decoded as UTF-8 with replacement, and an interactive terminal emulator is outside the scope of the viewer. Commands can print sensitive output. The settings file is tied to the Windows profile.
- The binary has no Authenticode signature. No installer, update service or third-party publishing step is involved. Validation was limited to the specified Windows x64 environment.

## Reproduce

Run the following from the repository root on Windows with the toolchain in the [README](../README.md). Live tests additionally need `node.exe`, `npm.cmd` and `python.exe` on PATH. The external termination test checks the PID, live handle, directory and ports of its own newly spawned fixture before requesting termination. The top-level desktop app does not need to be open.

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked --release
cargo test --locked --release --all-targets
cargo test --locked --release --test discovery -- --ignored --nocapture --test-threads=1
cargo test --locked --release --bin switchboard -- --ignored --nocapture --test-threads=1
.\tools\package.ps1
```

The screenshot tests write BMP files under `target\verification`. The package script writes the executable, ZIP and checksums to `dist`. Use `--offline` with Cargo and `-Offline` with the package script to use a populated local crate cache. Metadata, timestamps, changing local ports and process IDs can differ on reruns.
