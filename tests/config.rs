mod support;

use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;

use support::Folder;
use switchboard::config::{
    Config, ExitPolicy, Project, Settings, Theme, Workspace, detect, format_args, parse_args,
    parse_env, validate_url,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

fn project(id: u64) -> Project {
    Project {
        id,
        name: format!("Példa {id}"),
        directory: PathBuf::from(r"C:\moved projects\示例"),
        program: r"C:\Program Files\node.exe".into(),
        args: vec!["app.js".into(), "argument-secret".into()],
        cwd: Some("services".into()),
        env: parse_env("KEY=environment-secret\nPORT=4100").unwrap(),
        url: "http://127.0.0.1:4100/api?key=url-secret".into(),
        ..Project::default()
    }
}

fn config() -> Config {
    Config {
        projects: vec![project(1), project(2)],
        workspaces: vec![Workspace {
            id: 3,
            name: "Web".into(),
            projects: vec![2, 1],
        }],
        settings: Settings {
            theme: Theme::Dark,
            exit: ExitPolicy::Keep,
            ..Settings::default()
        },
        window: Some([-1200, 100, 1000, 720]),
        page: "projects".into(),
        sort: "port".into(),
    }
}

#[test]
fn windows_arguments_round_trip() {
    let args = [
        "",
        "café",
        "a b",
        "\t",
        r#"a"b"#,
        r#"c\"d"#,
        r"C:\with space\",
        r"\\",
    ]
    .map(str::to_owned);
    assert_eq!(parse_args(&format_args(&args)).unwrap(), args);
    assert_eq!(
        parse_args(r#" "ab\"c" "\\" d"#).unwrap(),
        [r#"ab"c"#, r"\", "d"]
    );
    assert_eq!(
        parse_args(r#"a\\\b d"e f"g h"#).unwrap(),
        [r"a\\\b", "de fg", "h"]
    );
    assert_eq!(
        parse_args(r#""a""b" "" & echoes"#).unwrap(),
        [r#"a"b"#, "", "&", "echoes"]
    );
    assert!(parse_args(r#"a "unfinished"#).is_err());
    assert!(parse_args("line1\nline2").is_err());
    assert!(parse_args("  \t").unwrap().is_empty());
}

#[test]
fn environment_values_are_literal_and_names_unique_on_windows() {
    let env = parse_env("# Comment\r\nA=  a=b  \r\nB=\r\nC=100% %HOME%").unwrap();
    assert_eq!(env["A"], "  a=b  ");
    assert_eq!(env["B"], "");
    assert_eq!(env["C"], "100% %HOME%");
    for bad in [
        "missing", "A=1\na=2", "A=1\nA=2", "=no name", "A=x\0", "A B=c",
    ] {
        assert!(parse_env(bad).is_err());
    }
}

#[test]
fn browser_targets_must_be_unambiguous_loopback_http_addresses() {
    for good in [
        "http://localhost",
        "HTTPS://LOCalhost:8443/path?lang=fr#help",
        "http://127.0.0.2:1",
        "https://[::1]:65535/docs",
        "http://[0:0:0:0:0:0:0:1]/",
    ] {
        validate_url(good).unwrap();
    }
    for bad in [
        "",
        "file:///C:/Windows",
        "javascript:void(0)",
        "http://localhost.evil.test",
        "http://localhost@evil.test/",
        "http://localhost:3000@evil.test",
        "http://localhost%2Etest/",
        "http://127.0.0.1:0",
        "http://localhost:65536",
        "https://127.1",
        "http://localhost:",
        r"http://localhost\@evil.test",
        "http://localhost/abc\nmore",
        "http://[::1]evil",
        "http://[::]",
        "https://10.0.0.1",
    ] {
        assert!(validate_url(bad).is_err(), "{bad}");
    }
}

#[test]
fn explicit_port_hints_take_precedence_without_guessing_framework_defaults() {
    let mut p = project(1);
    p.url = "https://localhost:5000/path".into();
    for (flags, number) in [
        ("--port=4200", 4200),
        ("--port 4201", 4201),
        ("-m http.server 4202", 4202),
        ("manage.py runserver 127.0.0.1:4203", 4203),
        ("serve", 4100),
    ] {
        p.args = parse_args(flags).unwrap();
        assert_eq!(p.expected_port(), Some(number));
    }
    p.env.clear();
    assert_eq!(p.expected_port(), Some(5000));
    assert_eq!(
        p.launch_port(),
        None,
        "A browser URL does not reserve a port"
    );
    p.url.clear();
    p.runtime = "Next.js".into();
    assert_eq!(p.expected_port(), None);
    p.args = parse_args("--port 0").unwrap();
    p.env.insert("PORT".into(), "9000".into());
    assert_eq!(p.expected_port(), None);
}

#[test]
fn preview_only_contains_unambiguous_executable_names_and_known_public_tokens() {
    let mut recipe = project(1);
    recipe.program = r"C:\Program Files\nodejs\npm.cmd".into();
    recipe.args = vec!["run".into(), "dev".into(), "--token=PRIVATE".into()];
    assert_eq!(recipe.command_preview(), "npm.cmd run dev …");
    recipe.program = "node server.js --token PRIVATE".into();
    assert_eq!(recipe.command_preview(), "Custom command");
    recipe.program = "python".into();
    recipe.args = vec!["-m".into(), "PRIVATE".into()];
    assert_eq!(recipe.command_preview(), "python …");
}

#[test]
fn malformed_recipes_and_workspace_references_are_rejected() {
    let mut cfg = config();
    cfg.validate().unwrap();
    assert_eq!(cfg.next_id(), 4);
    for ids in [vec![1, 1], vec![1, 99]] {
        cfg.workspaces[0].projects = ids;
        assert!(cfg.validate().is_err());
    }
    cfg.workspaces.clear();
    cfg.projects.push(project(1));
    assert!(cfg.validate().is_err());
    let mut p = project(1);
    assert_eq!(p.working_dir(), p.directory.join("services"));
    p.cwd = Some(r"D:\tools".into());
    assert_eq!(p.working_dir(), PathBuf::from(r"D:\tools"));
    p.cwd = Some(r"D:relative".into());
    assert!(p.validate().is_err());
    p.cwd = None;
    p.program = "node\0malformed".into();
    assert!(p.validate().is_err());
}

#[test]
fn dpapi_round_trip_preserves_unicode_order_and_private_values() {
    let folder = Folder::new();
    let path = folder.path().join("nested/settings.dat");
    assert_eq!(Config::load(&path).unwrap(), Config::default());
    let mut cfg = config();
    cfg.save(&path).unwrap();
    assert_eq!(Config::load(&path).unwrap(), cfg);
    let raw = fs::read(&path).unwrap();
    assert!(!String::from_utf8_lossy(&raw).contains("-secret"));
    assert!(!format!("{cfg:?}").contains("-secret"));
    cfg.settings.theme = Theme::Light;
    cfg.projects[1].pinned = true;
    cfg.save(&path).unwrap();
    assert_eq!(Config::load(&path).unwrap(), cfg);
}

#[test]
fn an_interrupted_or_unreadable_config_is_never_replaced_by_defaults() {
    let folder = Folder::new();
    let path = folder.path().join("settings.dat");
    Config::default().save(&path).unwrap();
    let mut damaged = fs::read(&path).unwrap();
    damaged.truncate(damaged.len() / 2);
    for bytes in [
        damaged,
        b"wrong version".to_vec(),
        vec![],
        vec![0; 4 * 1024 * 1024 + 1],
    ] {
        fs::write(&path, &bytes).unwrap();
        assert!(Config::load(&path).is_err());
        assert!(Config::default().save(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn failed_windows_replacement_preserves_existing_file_and_cleans_up_staging() {
    let folder = Folder::new();
    let path = folder.path().join("settings.dat");
    Config::default().save(&path).unwrap();
    let original = fs::read(&path).unwrap();
    // Let reads succeed but block the final replacement by denying delete sharing.
    let lock = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(&path)
        .unwrap();
    let next = config();
    assert!(next.save(&path).is_err());
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(folder.path().read_dir().unwrap().count(), 1);
    drop(lock);
    next.save(&path).unwrap();
    assert_eq!(Config::load(&path).unwrap(), next);
}

#[test]
fn node_detection_lists_names_without_executing_or_exposing_script_bodies() {
    let folder = Folder::new();
    folder.write("pnpm-lock.yaml", "");
    folder.write(
        "package.json",
        r#"{
        "name":"@local/demo", "devDependencies":{"vite":"1"},
        "scripts":{"build":"vite build", "dev":"echo SHOULD-NOT-RUN > marker.txt",
                   "serve":"vite preview", "--help":"ignored", "oops & shell":"ignored"}
    }"#,
    );
    let detected = detect(folder.path()).unwrap();
    assert_eq!(detected.project.name, "@local/demo");
    assert_eq!(detected.project.runtime, "Vite");
    assert_eq!(detected.project.program, "pnpm");
    assert_eq!(detected.project.args, ["run", "dev"]);
    assert!(!detected.project.auto_start);
    assert_eq!(detected.commands.len(), 3);
    assert!(detected.warning.is_some());
    assert!(!folder.path().join("marker.txt").exists());
    assert!(!format!("{:?}", detected.commands).contains("SHOULD-NOT-RUN"));
    folder.write(
        "package.json",
        r#"{"packageManager":"bun@1.2.0","scripts":{"deploy":"deploy"}}"#,
    );
    let other = detect(folder.path()).unwrap();
    assert_eq!(other.commands[0].0, "bun");
    assert!(other.project.program.is_empty());
}

#[test]
fn invalid_or_oversized_manifest_still_allows_manual_setup() {
    let folder = Folder::new();
    for contents in [b"invalid".to_vec(), vec![b' '; 1024 * 1024 + 1]] {
        folder.write("package.json", contents);
        let draft = detect(folder.path()).unwrap();
        assert!(draft.warning.is_some());
        assert!(draft.commands.is_empty());
        assert!(draft.project.program.is_empty());
        assert_eq!(draft.project.directory, folder.path());
    }
}

#[test]
fn python_virtual_environments_and_common_frameworks_are_recognized() {
    let folder = Folder::new();
    folder.write(r".venv\Scripts\python.exe", "");
    folder.write("main.py", "from fastapi import FastAPI\napp = FastAPI()\n");
    folder.write("app.py", "from flask import Flask\napp = Flask(__name__)");
    let draft = detect(folder.path()).unwrap();
    assert_eq!(draft.project.program, r".venv\Scripts\python.exe");
    assert_eq!(draft.project.runtime, "FastAPI");
    assert_eq!(
        draft.project.args,
        ["-m", "uvicorn", "main:app", "--reload"]
    );
    assert_eq!(draft.commands[1].1, ["-m", "flask", "--app", "app", "run"]);
    folder.write("manage.py", "");
    let django = detect(folder.path()).unwrap();
    assert_eq!(django.project.runtime, "Django");
    assert_eq!(django.project.args, ["manage.py", "runserver"]);
}

#[test]
fn polyglot_folders_offer_multiple_launch_choices() {
    let folder = Folder::new();
    for name in ["Cargo.toml", "go.mod", "API Server.csproj"] {
        folder.write(name, "");
    }
    let draft = detect(folder.path()).unwrap();
    assert_eq!(draft.commands.len(), 3);
    assert_eq!(draft.project.program, "cargo");
    assert_eq!(draft.commands[1].1, ["run", "."]);
    assert_eq!(
        draft.commands[2].1,
        ["run", "--project", "API Server.csproj"]
    );
}
