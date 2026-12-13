# Contributing to switchboard

## Report a problem

[Open an issue](https://github.com/osfv/switchboard/issues/new) with your switchboard version, Windows build, steps to reproduce, and the result you expected. For a display issue, include the theme and display scaling. For a process issue, tell us whether switchboard started the project and which runtime or package manager it used.

Use a minimal test project if you can. Remove secrets, environment variables, private paths and unrelated process details from logs and screenshots. Keep `settings.dat` private.

## Test a change

Follow the [build instructions](README.md#build-from-source), then run these checks from the repository root.

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

The Windows tests launch their own temporary processes. For discovery, live servers, rendering or performance changes, run the relevant [opt-in checks](docs/verification.md#reproduce) too. They need Node.js, npm and Python on PATH.

Keep changes focused. Include a regression test for a bug fix, screenshots for visible changes, and a short description of what you verified. For a process control change, explain how you checked that unrelated servers and terminals remain unaffected.

The [architecture notes](docs/architecture.md) describe ownership, shutdown, discovery and the UI thread. The [user guide](docs/getting-started.md) covers the behavior users rely on.
