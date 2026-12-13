# Architecture

switchboard is a Rust Windows executable. The library owns project definitions, discovery, supervision and output buffering. The executable owns the window, menus, tray icon, global shortcut and their presentation state.

## Why native Win32

The central interaction is a small table, a detail pane and a command palette. The app spends much of its lifetime hidden. A blocking Windows message loop, real edit controls, native menus and a single GDI backing bitmap fit that workload.

| Option evaluated | Tradeoff for this utility |
| --- | --- |
| [egui](https://github.com/emilk/egui) | Quick to iterate on custom layouts. Its immediate-mode widgets would still need Windows shell integration and a rendering backend. |
| [Slint](https://slint.dev/) | Declarative Rust UI with portable components. The project would still need a Windows-specific layer for process control, discovery and the tray. |
| [Wry](https://github.com/tauri-apps/wry) | Flexible HTML and CSS through WebView2 on Windows. The embedded browser would add a second UI runtime. |
| [windows-sys](https://github.com/microsoft/windows-rs) | Direct access to the window manager and process APIs. This keeps the distribution small and makes DPI layout, rendering and accessibility our responsibility. |

This was a design comparison. Only the implemented Win32 path was benchmarked. `rfd` and `raw-window-handle` supply a parented system folder dialog. Serde handles the encrypted profile’s JSON payload. `embed-resource` builds the application manifest, version and icon.

## Threads and data flow

- `src/main.rs` checks for the two private helper modes before entering the normal single-instance path.
- `src/desktop.rs` owns the message loop. The window procedure queues input so synchronous Windows notifications cannot re-enter a mutable borrow of application state. Windows handles and graphics resources stay on their owning thread.
- `src/ui` turns a snapshot and editing state into a display list and control descriptions. Only visible list rows get controls. Owner-drawn buttons present slices of the shared GDI buffer. The parent supplies a null brush for [button background erasure](https://learn.microsoft.com/en-us/windows/win32/controls/wm-ctlcolorbtn) to avoid a light flash during view changes. Text entry, selection, the caret and IME use Windows edits.
- `src/engine.rs` serializes commands on one worker. Discovery, recipe validation, profile writes, launch, graceful shutdown, timeouts and workspace transitions run there. A channel carries reports back. A posted window message wakes the UI without passing a Rust pointer across threads.
- `src/runtime/logs.rs` drains stdout and stderr independently. The viewer takes nonblocking snapshots of reference-counted lines. Its timer runs only for live visible output or expiring feedback. A paused viewer retains its current bounded snapshot while the underlying history advances.

The same action can have several controls. Both the toolbar and the empty list can offer **Add project**. A redraw reuses matching windows in their original order so a button stays under the pointer while it owns mouse capture. Hover follows the individual child window through [leave notifications](https://learn.microsoft.com/en-us/windows/win32/inputdev/wm-mouseleave). Keyboard focus still groups related regions of one action.

Single-line edits remove their cue text callback when Windows destroys the control. Folder and URL launches use a worker that [initializes COM for shell extensions](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shellexecutew) and releases it on the same thread.

## Discovery and identity

`src/discovery` reads both address families with [GetExtendedTcpTable](https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getextendedtcptable). It asks Windows for a process list, selects relevant owners and relatives, and probes available metadata. Basic system process information has a Tool Help fallback. The optional working-directory and command inspection can fail on protected processes or incompatible Windows layouts. The result then carries only the information that could be verified.

The scanner keys CPU samples by PID and creation time, sums private working sets, and normalizes CPU deltas across logical processors. A missing measurement stays unavailable. Each process contributes to at most one group. Managed groups come from jobs. External grouping uses process lineage, creation order, recognized runtimes and matching directories. Every port retains its actual PID, runtime and executable when known.

The default visible scan interval is three seconds. Once background scanning settles it uses 15 seconds with managed jobs and 60 seconds without them. Job completion checks are cheaper than full discovery. Startup and shutdown temporarily use shorter intervals. No port probing, HTTP requests or packet capture are part of discovery.

## Launch, shutdown and exit

`src/runtime/command.rs` resolves an executable from an explicit path or absolute PATH entries. It builds a Windows command line from individual arguments. Batch shims use the system command processor with AutoRun and delayed expansion disabled. Unsafe batch metacharacters are rejected. No observed external command line becomes an executable recipe.

Each managed project gets an unnamed [Windows job object](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects), a private hidden console and redirected pipes. Before launch, switchboard restores normal Ctrl+C processing in its own process. This clears an [inherited ignore flag](https://learn.microsoft.com/en-us/windows/console/setconsolectrlhandler) that can otherwise pass through to a new console. [Process creation attributes](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute) associate the job at creation and restrict inherited handles. [Kill on close](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-jobobject_basic_limit_information) normally ends the tree when the manager dies.

Windows delivers [Ctrl+C](https://learn.microsoft.com/en-us/windows/console/generateconsolectrlevent) across a console. A short-lived copy of the executable receives an inherited job handle, checks membership and refuses a visible or shared console before sending a signal. A timeout leaves the project alive. Confirmed force stop is tied to the exact managed launch instance. External force stop separately checks the retained process handle, creation timestamp, user, session, critical-process status, recognized launch and live listener. It never walks a parent tree.

Workspace members start in the configured sequence. The worker skips managed duplicates and checks explicit port hints. Launch order has no readiness dependency. Stop proceeds in reverse order. A restart waits for all affected jobs to end. A new Stop cancels a pending restart.

The worker makes the exit decision against its live jobs. If the user keeps them running, a separate helper takes over draining each project’s pipes before the kill-on-close limit is removed. A [Windows event](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-createeventw) marks that project while the helper is alive. This prevents a second auto-start during that time without granting a new manager ownership. Detached output is discarded.

## Persistence and security boundaries

`src/config` validates project and workspace IDs, paths, argument encoding, environment keys and loopback URLs. An invalid profile blocks startup without overwriting the original. The serialized data is protected with [per-user Windows DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata). Saving writes a new encrypted sibling, flushes it and uses [MoveFileExW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-movefileexw) for replacement. No plaintext profile is staged on disk.

Project settings, detection and view-state logic are separate from the Windows adapters. The distribution currently targets Windows x64 only. A port would require replacements for job ownership, console signaling, process metadata, profile protection, the window system and shell integrations.
