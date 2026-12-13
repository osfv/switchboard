//! Runtime recognition is intentionally conservative. No argument supplied by
//! another process is copied into a result, including unexpected positional ones.

use std::path::Path;

use crate::config::parse_args;

#[derive(Clone, Copy, Default)]
pub(super) struct Runtime {
    pub label: &'static str,
    pub preview: Option<&'static str>,
    pub worker: bool,
    pub stoppable: bool,
    /// A compiled executable in a build directory is not the launcher.
    pub path_hint: bool,
}

impl Runtime {
    fn new(label: &'static str) -> Self {
        Self {
            label,
            ..Self::default()
        }
    }

    fn launch(label: &'static str, preview: &'static str) -> Self {
        Self {
            label,
            preview: Some(preview),
            worker: false,
            stoppable: true,
            path_hint: false,
        }
    }

    fn worker(label: &'static str, preview: &'static str) -> Self {
        Self {
            worker: true,
            ..Self::launch(label, preview)
        }
    }

    fn launcher(label: &'static str, preview: &'static str) -> Self {
        Self {
            preview: Some(preview),
            ..Self::new(label)
        }
    }

    pub fn known(&self) -> bool {
        !self.label.is_empty()
    }
}

/// Cheap first pass, before requesting anything beyond process name and metrics.
pub(super) fn by_name(name: &str) -> Runtime {
    let lower = name.to_ascii_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    Runtime::new(match stem {
        "node" | "nodejs" => "Node.js",
        "npm" | "npx" => "npm",
        "pnpm" => "pnpm",
        "yarn" => "Yarn",
        "bun" => "Bun",
        "deno" => "Deno",
        "esbuild" => "esbuild",
        "python" | "pythonw" | "python3" | "pypy" | "pypy3" => "Python",
        name if name
            .strip_prefix("python3.")
            .is_some_and(|v| v.parse::<u8>().is_ok()) =>
        {
            "Python"
        }
        "flask" => "Flask",
        "django-admin" => "Django",
        "uvicorn" => "Uvicorn",
        "hypercorn" => "Hypercorn",
        "fastapi" => "FastAPI",
        "celery" => "Celery",
        "cargo" | "cargo-watch" => "Cargo",
        "go" => "Go",
        "dotnet" => ".NET",
        "php" => "PHP",
        "ruby" => "Ruby",
        "java" => "Java",
        _ => "",
    })
}

/// Compiled servers often have a project-specific executable name. Only use
/// characteristic build paths. A port number is never evidence of a framework.
pub(super) fn by_path(exe: &Path) -> Runtime {
    let name = exe.file_name().unwrap_or_default().to_string_lossy();
    let explicit = by_name(&name);
    if explicit.known() {
        return explicit;
    }
    let path = exe.to_string_lossy().to_ascii_lowercase();
    let label = if path.contains(r"\target\debug\") || path.contains(r"\target\release\") {
        "Rust"
    } else if path.contains(r"\go-build") && path.contains(r"\exe\") {
        "Go"
    } else if path.contains(r"\bin\debug\net") || path.contains(r"\bin\release\net") {
        ".NET"
    } else {
        return Runtime::default();
    };
    Runtime {
        path_hint: true,
        ..Runtime::new(label)
    }
}

/// Recognize a launch from the initial tokens, never from a substring search
/// over a whole command line. In particular, ignore inline scripts and secrets.
pub(super) fn refine(base: Runtime, command: &str) -> Runtime {
    let Ok(parsed) = parse_args(command) else {
        return base;
    };
    let mut args = parsed
        .iter()
        .skip(1)
        .map(|arg| arg.to_ascii_lowercase().replace('\\', "/"));
    if base.label == "Python" {
        return python(args);
    }
    let Some(arg) = args.next() else {
        return base;
    };
    match base.label {
        "Node.js" => node(&arg),
        "Bun" if arg == "--watch" => Runtime::worker("Bun", "bun --watch …"),
        "Bun" if arg == "run" => Runtime::launch("Bun", "bun run …"),
        "Bun" if !arg.starts_with('-') => Runtime::launch("Bun", "bun …"),
        "FastAPI" if matches!(arg.as_str(), "dev" | "run") => {
            Runtime::launch("FastAPI", "fastapi …")
        }
        "Flask" if arg == "run" => Runtime::launch("Flask", "flask run …"),
        "Uvicorn" => Runtime::launch("Uvicorn", "uvicorn …"),
        "Hypercorn" => Runtime::launch("Hypercorn", "hypercorn …"),
        "Celery" => Runtime::worker("Celery", "celery …"),
        ".NET" if arg == "run" => Runtime::launch(".NET", "dotnet run …"),
        ".NET" if arg == "watch" => Runtime::worker(".NET", "dotnet watch …"),
        ".NET" if arg.ends_with(".dll") => Runtime::launch(".NET", "dotnet …"),
        "Cargo" if arg == "watch" => Runtime::worker("Cargo", "cargo watch …"),
        "Cargo" if arg == "run" => Runtime::launcher("Cargo", "cargo run …"),
        "Go" if arg == "run" => Runtime::launcher("Go", "go run …"),
        "Deno" if matches!(arg.as_str(), "run" | "serve") => Runtime::launch("Deno", "deno …"),
        "PHP" if parsed[1] == "-S" => Runtime::launch("PHP", "php -S …"),
        "PHP"
            if arg.rsplit('/').next() == Some("artisan")
                && args.next().as_deref() == Some("serve") =>
        {
            Runtime::launch("Laravel", "php artisan serve …")
        }
        _ => base,
    }
}

fn node(arg: &str) -> Runtime {
    if arg == "--watch" {
        return Runtime::worker("Node.js", "node --watch …");
    }
    if arg.starts_with('-') {
        return Runtime::new("Node.js");
    }
    if arg.ends_with("/next/dist/bin/next")
        || arg.ends_with("/next/dist/server/lib/start-server.js")
    {
        return Runtime::launch("Next.js", "node …/next/dist/…");
    }
    if arg.ends_with("/react-scripts/scripts/start.js")
        || arg.ends_with("/react-scripts/bin/react-scripts.js")
    {
        return Runtime::launch("React", "node …/react-scripts/…");
    }
    let file = arg.rsplit('/').next().unwrap_or_default();
    match file {
        "vite.js" | "vite" => Runtime::launch("Vite", "node …/vite …"),
        "npm-cli.js" => Runtime::launcher("npm", "node …/npm-cli.js …"),
        "npx-cli.js" => Runtime::launcher("npm", "node …/npx-cli.js …"),
        "pnpm.cjs" | "pnpm.js" => Runtime::launcher("pnpm", "node …/pnpm …"),
        "yarn.js" | "yarn.cjs" => Runtime::launcher("Yarn", "node …/yarn …"),
        "worker.js" => Runtime::worker("Node.js", "node …worker.js …"),
        "worker.ts" => Runtime::worker("Node.js", "node …worker.ts …"),
        "worker.mjs" => Runtime::worker("Node.js", "node …worker.mjs …"),
        "server.js" if arg == file => Runtime::launch("Node.js", "node server.js …"),
        "index.js" if arg == file => Runtime::launch("Node.js", "node index.js …"),
        "app.js" if arg == file => Runtime::launch("Node.js", "node app.js …"),
        _ if [".js", ".mjs", ".cjs", ".ts"]
            .iter()
            .any(|extension| file.ends_with(extension)) =>
        {
            Runtime::launch("Node.js", "node …")
        }
        _ => Runtime::new("Node.js"),
    }
}

fn python(mut args: impl Iterator<Item = String>) -> Runtime {
    let base = Runtime::new("Python");
    let Some(arg) = args.find(|s| !matches!(s.as_str(), "-u" | "-b" | "-o" | "-i" | "-e" | "-s"))
    else {
        return base;
    };
    let next = args.next();
    if arg == "-m" {
        return match next.as_deref() {
            Some("flask") => Runtime::launch("Flask", "python -m flask …"),
            Some("django") => Runtime::launch("Django", "python -m django …"),
            Some("fastapi") => Runtime::launch("FastAPI", "python -m fastapi …"),
            Some("uvicorn") => Runtime::launch("Uvicorn", "python -m uvicorn …"),
            Some("hypercorn") => Runtime::launch("Hypercorn", "python -m hypercorn …"),
            Some("http.server") => Runtime::launch("Python", "python -m http.server …"),
            Some("celery") => Runtime::worker("Celery", "python -m celery …"),
            _ => base,
        };
    }
    if arg.starts_with('-') {
        return base;
    }
    let file = arg.rsplit('/').next().unwrap_or_default();
    match file {
        "manage.py" if next.as_deref() == Some("runserver") => {
            Runtime::launch("Django", "python manage.py runserver …")
        }
        "uvicorn.exe" => Runtime::launch("Uvicorn", "python …/uvicorn.exe …"),
        "flask.exe" => Runtime::launch("Flask", "python …/flask.exe …"),
        "fastapi.exe" => Runtime::launch("FastAPI", "python …/fastapi.exe …"),
        "celery.exe" => Runtime::worker("Celery", "python …/celery.exe …"),
        "worker.py" => Runtime::worker("Python", "python worker.py …"),
        "app.py" if arg == file => Runtime::launch("Python", "python app.py …"),
        "main.py" if arg == file => Runtime::launch("Python", "python main.py …"),
        "server.py" if arg == file => Runtime::launch("Python", "python server.py …"),
        _ if file.ends_with(".py") => Runtime::launch("Python", "python …"),
        _ => base,
    }
}
