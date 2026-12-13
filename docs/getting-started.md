# Using switchboard

## First run

Extract the ZIP to a folder you want to keep, then open `switchboard.exe`. The Windows 11 x64 build runs as your Windows user. It needs no installer, background service or separate runtime. Your projects still need their own tools, dependencies and environment.

**Updating an existing copy?** Press **Ctrl+Q** in the old window, or choose **Exit** from its tray menu. Check the exit prompt if you have projects running. Launching another copy while the first is running just brings the first window forward. You can replace the executable after exit and keep your saved projects.

**Running** shows recognized development servers. **Ports** shows the local TCP listening table, including programs that switchboard cannot identify as development tools. Search by port number, project, runtime, executable name or PID. Select a row for details or right-click for actions. A dash means information is unavailable. CPU needs two samples.

Click an address to try that listener in your browser. The browser shortcut for a wildcard bind uses loopback. A listening socket tells you a process accepted a bind. It does not guarantee HTTP, a successful response or a healthy application.

## Save and launch a project

1. Choose **Projects → Add project**. Browse to a folder, or paste its full path and press Enter to detect commands.
2. Check the display name, launch command and arguments. Use **Choose command** when there are multiple suggestions. A package script can execute arbitrary code. Review unfamiliar scripts in your editor before launching.
3. Set a working folder, preferred browser URL, icon, pin or automatic launch under **Options**. The working folder defaults to the project folder. A relative working folder is resolved from there.
4. Under **Environment**, enter one `NAME=value` per line. These values override the environment inherited by the process. Text after the first equals sign is literal. Blank lines and lines beginning with `#` are ignored.
5. Press **Ctrl+S**. Saving does not run the command. Use the play button to launch. If you enable automatic launch, the project starts the next time switchboard starts.

Use a separate field for arguments. For example, each of these rows describes one project.

| Launch command | Arguments |
| --- | --- |
| `npm` | `run dev` |
| `cargo` | `run` |
| `python` | `-m http.server 8000 --bind 127.0.0.1` |
| `.venv\Scripts\python.exe` | `-m uvicorn main:app --reload` |
| `dotnet` | `run --project "My API.csproj"` |

Enter executable paths without enclosing quotes. Quote individual arguments that contain spaces. A bare executable name is resolved from absolute entries on PATH. Use an explicit relative path such as `.\bin\server.exe` for code inside a project. Batch launchers such as `npm.cmd` reject shell metacharacters that Windows could expand. Put complex steps in a trusted script and launch that script explicitly.

A preferred browser URL must use HTTP or HTTPS on `localhost`, a loopback IPv4 address or `[::1]`. Use the project menu or command palette to open it. Clicking a specific listener opens that exact address. An explicit port in the launch arguments or `PORT` environment variable allows switchboard to check for conflicts before launch. The browser URL alone does not reserve a port.

Right-click a saved project to edit, pin, duplicate or remove it. Edits take effect at the next launch. If a folder moves, edit the existing project and check its working folder too. Removing a project also removes it from workspaces. Files on disk are left alone.

## Work with several projects

Open **Workspaces → New workspace**, give the workspace a name, check its projects and adjust the order with the arrow buttons. Launch starts the members in order and skips projects already running under switchboard. The order controls when each command starts. It does not wait for a server to become ready.

Select the workspace to inspect individual results. Stop requests shutdown in reverse order. Restart waits for the managed processes to finish before launching again. Changes affect shared projects in every workspace that includes them. Stop and restart ask for confirmation at workspace scope.

## Logs and shutdown

Select a managed project and open **Logs**. The viewer separates output, errors and switchboard messages. Search filters the displayed text. Click a line to copy its complete retained text or use Copy to copy all matching lines. Scrolling back or pressing **Pause** holds the current view while capture continues. **Latest** resumes live output. Clear removes the in-memory history after confirmation.

The default history is 2,000 lines per project, with a 4 MiB text limit. Individual lines are capped at 16 KiB before a truncation marker. Terminal color and control codes are stripped. A program may buffer its output when writing to pipes. Logs disappear when switchboard exits. Check output for secrets before sharing it.

| Project type | Available control |
| --- | --- |
| **Managed** | Stop requests Ctrl+C on the private project console. Restart waits for the job to finish. If shutdown stalls, retry Stop or explicitly confirm **Force stop** to end the managed tree immediately. |
| **External** | Inspect the live process and listeners. Use its original terminal to shut it down normally. An eligible, verified development listener may offer **Force stop external process** for that one PID. A parent can start it again. External processes have no replayable command, restart action or captured terminal history. |

A timeout never causes an automatic force stop. Closing the window hides it in the tray by default. Click the tray icon to reopen, or right-click for quick actions and **Exit**. The Exit setting applies to managed projects only.

- **Ask each time** offers a choice when managed projects are running.
- **Stop managed** requests shutdown. If a project stays alive, switchboard remains open so you can review it.
- **Keep running** leaves a small hidden copy of switchboard per project to drain its output pipes. Live control and logs end. Reopening does not reconnect to those jobs. A new launch of the same saved project is blocked while its output helper is still active.

Unexpected termination of switchboard normally ends its managed process trees. Use **Keep running** before exiting if you need them to survive.

## Keyboard shortcuts

| Keys | Action |
| --- | --- |
| Ctrl+Alt+Space | Open commands from another application, if Windows registered the shortcut |
| Ctrl+K | Toggle commands in the main window |
| Up / Down, Page Up / Page Down, Enter | Navigate results and execute the highlighted command |
| Ctrl+1 / 2 / 3 / 4 | Running, Projects, Workspaces, Ports |
| Ctrl+Tab / Ctrl+Shift+Tab | Cycle pages or editor tabs |
| Ctrl+F | Focus list search, or log search when Logs is open |
| Ctrl+L | Switch between Details and Logs for the selected saved project |
| F5 | Refresh local discovery |
| Ctrl+N | Add a project, or a workspace on Workspaces |
| Ctrl+, | Open Settings |
| Ctrl+S | Save the current form |
| Tab / Shift+Tab | Move between controls |
| Shift+F10 / Menu | Open actions for the focused row or selection |
| Esc | Cancel a dialog, close commands, clear a search or close details |
| Ctrl+Q | Exit from the main window |

## Settings, updates and removal

In **Settings → Tools & shortcuts**, choose an editor and terminal by executable name or full `.exe` path. The defaults are `code` and `wt.exe`. The editor receives the folder as an argument. Terminals start with the folder as their working directory. Leave the global shortcut blank to disable it. If another application owns the shortcut, Ctrl+K is still available in the main window.

The process refresh interval, shutdown timeout, log retention and optional detection of non-listening workers are under **Processes**. Optional notifications appear while the window is hidden. Windows notification preferences and Do not disturb can silence them.

The executable is portable. Your projects and settings stay in `%LOCALAPPDATA%\switchboard\settings.dat`, encrypted for your Windows profile. Other software running as you may be able to decrypt them. Keep copies private. If the file cannot be opened, switchboard leaves it in place. Restore a known good backup or rename the file while the application is closed to start with a clean profile.

Before moving the executable, disable **Start switchboard in the tray when I sign in to Windows** if you enabled it. Exit, move or replace the executable, then re-enable startup from the new location. To uninstall, disable startup and exit before removing the extracted files. Keep the settings folder if you want to reuse your projects later.
