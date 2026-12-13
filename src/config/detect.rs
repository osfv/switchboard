//! Read bounded project metadata only. Never invoke a package manager, import
//! source, expand a shell string, or copy a script body into a launch command.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{self, Path};

use serde_json::Value;

use super::Project;

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Detection {
    pub project: Project,
    pub commands: Vec<(String, Vec<String>)>,
    pub warning: Option<String>,
}

impl std::fmt::Debug for Detection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Detection")
            .field("project", &self.project)
            .field("command_count", &self.commands.len())
            .field("warning", &self.warning)
            .finish()
    }
}

impl Detection {
    fn suggest(&mut self, runtime: &str, program: &str, args: &[&str], preferred: bool) {
        let args: Vec<_> = args.iter().map(|arg| (*arg).to_owned()).collect();
        if preferred && self.project.program.is_empty() {
            self.project.runtime = runtime.to_owned();
            self.project.program = program.to_owned();
            self.project.args = args.clone();
        }
        self.commands.push((program.to_owned(), args));
    }
}

pub fn detect(directory: &Path) -> Result<Detection, String> {
    let root =
        path::absolute(directory).map_err(|error| format!("Invalid project folder. {error}"))?;
    let entries = root
        .read_dir()
        .map_err(|error| format!("Cannot read this folder. {error}"))?;
    let name = root
        .file_name()
        .unwrap_or_else(|| root.as_os_str())
        .to_string_lossy()
        .into_owned();
    let mut result = Detection {
        project: Project {
            name,
            directory: root.clone(),
            ..Project::default()
        },
        ..Detection::default()
    };

    match read_metadata(&root.join("package.json"), 1024 * 1024) {
        Ok(Some(bytes)) => {
            let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
            match serde_json::from_slice::<Value>(bytes) {
                Ok(pkg) if pkg.is_object() => node_commands(&mut result, &root, &pkg),
                _ => {
                    result.warning =
                        Some("Invalid package.json. Enter the launch command manually.".into())
                }
            }
        }
        Ok(None) => {}
        Err(error) => result.warning = Some(format!("Cannot inspect package.json. {error}")),
    }
    if marker(&root, "Cargo.toml") {
        result.suggest("Rust", "cargo", &["run"], true);
    }
    if marker(&root, "go.mod") {
        result.suggest("Go", "go", &["run", "."], true);
    } else if marker(&root, "main.go") {
        result.suggest("Go", "go", &["run", "main.go"], true);
    }
    python_commands(&mut result, &root);

    // Avoid a recursive scan. Show explicit choices for a multi-project solution.
    let mut dotnet = Vec::new();
    for entry in entries.take(1024).flatten() {
        let path = entry.path();
        if let Some(ext) = path.extension().and_then(|s| s.to_str())
            && matches!(
                ext.to_ascii_lowercase().as_str(),
                "csproj" | "fsproj" | "vbproj"
            )
            && entry.file_type().is_ok_and(|kind| kind.is_file())
            && let Some(file) = path.file_name().and_then(|s| s.to_str())
        {
            dotnet.push(file.to_owned());
        }
    }
    dotnet.sort();
    for file in &dotnet {
        result.suggest(
            ".NET",
            "dotnet",
            &["run", "--project", file],
            dotnet.len() == 1,
        );
    }
    Ok(result)
}

fn marker(root: &Path, file: &str) -> bool {
    fs::symlink_metadata(root.join(file)).is_ok_and(|m| m.is_file())
}

fn read_metadata(path: &Path, limit: u64) -> io::Result<Option<Vec<u8>>> {
    let info = match path.symlink_metadata() {
        Ok(info) => info,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !info.is_file() || info.len() > limit {
        return Err(io::Error::other(
            "Choose a regular file within the size limit.",
        ));
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("The file grew beyond the size limit."));
    }
    Ok(Some(bytes))
}

fn node_commands(result: &mut Detection, root: &Path, pkg: &Value) {
    let manager = pkg["packageManager"]
        .as_str()
        .and_then(|s| s.split('@').next())
        .filter(|s| matches!(*s, "npm" | "pnpm" | "yarn" | "bun"))
        .unwrap_or_else(|| {
            if marker(root, "pnpm-lock.yaml") {
                "pnpm"
            } else if marker(root, "yarn.lock") {
                "yarn"
            } else if marker(root, "bun.lock") || marker(root, "bun.lockb") {
                "bun"
            } else {
                "npm"
            }
        });
    if let Some(name) = pkg["name"].as_str()
        && !name.is_empty()
        && name.len() <= 214
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || "@/_-.".contains(c))
    {
        result.project.name = name.to_owned();
    }
    let runtime = [
        ("next", "Next.js"),
        ("nuxt", "Nuxt"),
        ("@sveltejs/kit", "SvelteKit"),
        ("astro", "Astro"),
        ("vite", "Vite"),
        ("@angular/core", "Angular"),
        ("react", "React"),
        ("vue", "Vue"),
        ("express", "Express"),
    ]
    .into_iter()
    .find(|(dependency, _)| {
        pkg["dependencies"].get(*dependency).is_some()
            || pkg["devDependencies"].get(*dependency).is_some()
    })
    .map(|(_, label)| label)
    .unwrap_or(if manager == "bun" { "Bun" } else { "Node.js" });
    result.project.runtime = runtime.into();
    let Some(scripts) = pkg["scripts"].as_object() else {
        return;
    };
    const COMMON: [&str; 4] = ["dev", "start", "serve", "preview"];
    let mut names = Vec::new();
    for (name, body) in scripts {
        // A script key is data, never an option or a shell expression.
        if name.is_empty()
            || name.len() > 128
            || name.starts_with('-')
            || !name
                .chars()
                .all(|c| c.is_alphanumeric() || "_-.:/".contains(c))
            || !body.is_string()
        {
            result.warning =
                Some("Some script names could not be offered as launch commands.".into());
            continue;
        }
        names.push(name.as_str());
    }
    names.sort_by_key(|name| {
        COMMON
            .iter()
            .position(|key| key == name)
            .unwrap_or(COMMON.len())
    });
    if names.len() > 256 {
        result.warning = Some("Showing the first 256 package scripts.".into());
    }
    for name in names.into_iter().take(256) {
        result.suggest(runtime, manager, &["run", name], COMMON.contains(&name));
    }
}

fn python_commands(result: &mut Detection, root: &Path) {
    let python = [
        r".venv\Scripts\python.exe",
        r"venv\Scripts\python.exe",
        r"env\Scripts\python.exe",
    ]
    .into_iter()
    .find(|path| marker(root, path))
    .unwrap_or("python");
    if marker(root, "manage.py") {
        result.suggest("Django", python, &["manage.py", "runserver"], true);
    }
    for (module, file) in [("main", "main.py"), ("app", "app.py")] {
        if !marker(root, file) {
            continue;
        }
        // An import alone does not establish a runnable ASGI/WSGI object.
        let content = read_metadata(&root.join(file), 64 * 1024)
            .ok()
            .flatten()
            .unwrap_or_default();
        let source = String::from_utf8_lossy(&content);
        let defines_app = |constructor: &str| {
            source.lines().any(|line| {
                line.split_once('=').is_some_and(|(key, value)| {
                    key.trim_end() == "app" && value.trim_start().starts_with(constructor)
                })
            })
        };
        if defines_app("FastAPI(") {
            result.suggest(
                "FastAPI",
                python,
                &["-m", "uvicorn", &format!("{module}:app"), "--reload"],
                true,
            );
        } else if defines_app("Flask(") {
            result.suggest(
                "Flask",
                python,
                &["-m", "flask", "--app", module, "run"],
                true,
            );
        } else {
            result.suggest("Python", python, &[file], true);
        }
    }
    if result.project.runtime.is_empty()
        && (python != "python"
            || ["pyproject.toml", "requirements.txt", "Pipfile"]
                .iter()
                .any(|file| marker(root, file)))
    {
        result.project.runtime = "Python".into();
    }
}
