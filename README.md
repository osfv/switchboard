<p align="center">
  <img src="docs/images/header.png" width="1000" alt="switchboard">
</p>

<p align="center">
  <strong>Find the process on a port. Restart a server. Launch a whole workspace.</strong><br>
  A native Windows 11 tray app for local development, built in Rust.
</p>

<p align="center">
  <a href="https://github.com/osfv/switchboard/releases/latest/download/switchboard-windows-x64.zip"><strong>Download for Windows x64</strong></a>
  &nbsp; · &nbsp; <a href="https://github.com/osfv/switchboard/releases/latest">Release notes &amp; checksums</a>
  &nbsp; · &nbsp; <a href="docs/getting-started.md">User guide</a>
  &nbsp; · &nbsp; <a href="#build-from-source">Build from source</a>
</p>

![The Running page shows four projects. The selected catalog API owns ports 3000 and 9090.](docs/images/running.png)

## Who’s using port 3000?

Open **Ports** and type `3000`. Select the result to see the process ID, executable, project folder and other listeners Windows can identify. From there you can copy the address, open the folder or jump into your editor.

switchboard also finds servers you started in a terminal. You can try it before saving a single project.

## Get started

1. **Extract the [portable ZIP](https://github.com/osfv/switchboard/releases/latest/download/switchboard-windows-x64.zip)** and open `switchboard.exe`. It runs as a standard user. The current build is unsigned.
2. **Add a project** with <kbd>Ctrl</kbd> + <kbd>N</kbd>. Pick a trusted folder, review the detected command, then save. Saving a command leaves it stopped.
3. **Start a session.** Use the play button to launch a project, or open **Workspaces** to group an API, worker and frontend in launch order.

Your projects use the tools already on your machine. switchboard recognizes common Node.js, Python, Rust, Go and .NET projects and accepts custom commands.

## From your keyboard

Press <kbd>Ctrl</kbd> + <kbd>K</kbd> in switchboard or <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd> from another app. Search by project, command, port or PID. Type `restart api`, check the selected action and press Enter.

![The command palette offers browser, project, restart, stop, folder, editor and terminal actions.](docs/images/palette.png)

| Shortcut | Action |
| --- | --- |
| <kbd>Ctrl</kbd> + <kbd>1</kbd> through <kbd>4</kbd> | Switch between Running, Projects, Workspaces and Ports |
| <kbd>Ctrl</kbd> + <kbd>F</kbd> | Search the list or filter the current log |
| <kbd>Ctrl</kbd> + <kbd>L</kbd> | Switch between Details and Logs |
| <kbd>Ctrl</kbd> + <kbd>,</kbd> | Change appearance, shortcuts, tools and tray behavior |
| <kbd>Ctrl</kbd> + <kbd>Q</kbd> | Exit switchboard |

## When a request fails

Select a managed project and open **Logs**. Filter stdout and stderr by route or status code, pause to inspect a line, then choose **Latest** to catch up. The default history holds 2,000 lines per project in memory.

![The light theme shows a 404 response in the catalog API’s live log.](docs/images/logs.png)

<details>
<summary><strong>More screenshots</strong> · Workspaces, Ports, Settings and a compact window</summary>

### Workspaces

![The API, worker and frontend in launch order.](docs/images/workspace.png)

### Ports

![IPv4 listeners grouped by the project and process that owns each socket.](docs/images/ports.png)

### Settings

![Theme, startup, tray and exit preferences.](docs/images/settings.png)

### Compact window

![Project details at a smaller window size.](docs/images/compact.png)

</details>

## What happens when you stop a project?

| How it started | What switchboard can do |
| --- | --- |
| **Managed** · launched here | Capture output, request a graceful stop with Ctrl+C, and restart after the process tree exits. A stalled shutdown requires confirmation before a force stop. |
| **External** · launched elsewhere | Inspect listeners and available metadata. Use the original terminal for graceful shutdown. Eligible listeners offer a confirmed force stop for one verified process. There’s no captured terminal history or restart action. |

Closing the window keeps the app in the tray by default. **Exit** asks what to do with managed processes. **Keep running** leaves an output helper per project. You lose live control and cannot reattach later.

Discovery stays on your computer. There’s no account, analytics or telemetry. Windows encrypts saved settings and commands for your user profile. Check project output for secrets before sharing it.

## Build from source

[![Windows build and tests](https://github.com/osfv/switchboard/actions/workflows/windows.yml/badge.svg?branch=main)](https://github.com/osfv/switchboard/actions/workflows/windows.yml)

Use Windows 11 x64, Rust 1.92 or newer with the `x86_64-pc-windows-msvc` toolchain, Visual Studio C++ Build Tools, and a Windows SDK with the resource compiler.

```powershell
git clone https://github.com/osfv/switchboard.git
Set-Location switchboard
cargo build --locked --release
.\target\release\switchboard.exe
```

To build the portable distribution, run `.\tools\package.ps1`. The script runs the standard release tests and writes the executable, ZIP and SHA-256 checksums to `dist\`. Add `-Offline` if the locked crates are already cached.

[Contributing](CONTRIBUTING.md) · [Architecture](docs/architecture.md) · [Tests and performance](docs/verification.md) · [MIT license](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.md)
