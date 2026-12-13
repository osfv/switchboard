use super::*;
use std::net::Ipv4Addr;

#[test]
fn classifies_only_recognized_invocations_and_hides_arguments() {
    let cases = [
        (
            "node",
            r#""C:\Program Files\nodejs\node.exe" "C:\Web app\node_modules\vite\bin\vite.js""#,
            "Vite",
        ),
        (
            "node",
            r"node node_modules\next\dist\bin\next dev",
            "Next.js",
        ),
        (
            "node",
            "node node_modules/react-scripts/scripts/start.js",
            "React",
        ),
        ("node", "node /bin/pnpm.cjs run dev", "pnpm"),
        ("node", "node /bin/npm-cli.js run dev", "npm"),
        ("node", "node /bin/yarn.js dev", "Yarn"),
        ("bun", "bun run server.ts", "Bun"),
        ("php", "php artisan serve", "Laravel"),
        ("deno", "deno run service.ts", "Deno"),
        ("python.exe", "python -u -m uvicorn service:app", "Uvicorn"),
        ("python3.13", "python -m fastapi dev", "FastAPI"),
        ("python", "python manage.py runserver", "Django"),
        ("python", "python -m flask run", "Flask"),
        ("python", "python -c 'flask'", "Python"),
        ("node", "node app.js --api-key vite.js", "Node.js"),
        ("node", "node -e 'vite.js'", "Node.js"),
        ("dotnet", "dotnet watch run", ".NET"),
        ("cmd.exe", "cmd /c node server.js", ""),
        ("wt.exe", "wt node server.js", ""),
    ];
    for (name, command, expected) in cases {
        let runtime = classify::refine(
            classify::by_name(name),
            &format!("{command} --token PRIVATE"),
        );
        assert_eq!(runtime.label, expected, "{command}");
        assert!(!runtime.preview.unwrap_or_default().contains("PRIVATE"));
    }
}

#[test]
fn compiled_listener_keeps_its_launcher_but_not_its_terminal() {
    let rows = [
        (10, 0, "pwsh.exe"),
        (20, 10, "cargo.exe"),
        (30, 20, "api.exe"),
    ]
    .into_iter()
    .map(|(pid, parent, image)| native::Entry {
        pid,
        parent,
        image: image.into(),
    })
    .collect::<Vec<_>>();
    let mut wanted = HashSet::from([30]);
    select_related(&rows, &mut wanted, false);
    assert_eq!(wanted, HashSet::from([20, 30]));
}

#[test]
fn a_process_created_after_the_socket_scan_cannot_claim_its_listener() {
    let entry = native::Entry {
        pid: std::process::id(),
        parent: 0,
        image: "stale.exe".into(),
    };
    let summary = native::inspect(entry, native::Owner::current().as_ref(), 1);
    assert_eq!(summary.key.created, 0);
    assert!(summary.exe.as_os_str().is_empty());
    assert!(!summary.force_allowed);
}

#[test]
fn compiled_runtime_paths_are_hints_not_stop_authority() {
    for (path, expected) in [
        (r"C:\app\target\debug\myapp.exe", "Rust"),
        (r"C:\Temp\go-build1234\b01\exe\worker.exe", "Go"),
        (r"C:\app\bin\Debug\net8.0\MyApi.exe", ".NET"),
        (r"C:\Apps\example.exe", ""),
    ] {
        let runtime = classify::by_path(path.as_ref());
        assert_eq!(runtime.label, expected);
        assert!(!runtime.stoppable);
        assert_eq!(runtime.path_hint, !expected.is_empty());
    }
}

fn process(pid: u32, parent: u32, cwd: &str) -> (u32, Process) {
    (
        pid,
        Process {
            key: ProcessKey {
                pid,
                created: pid.into(),
            },
            parent,
            exe: r"C:\Tools\node.exe".into(),
            runtime: classify::by_name("node"),
            directory: Some(cwd.into()),
            memory: Some(1_000),
            cpu: Some(1.0),
            force_allowed: true,
            ..Default::default()
        },
    )
}

fn endpoint(pid: u32, port: u16) -> Endpoint {
    Endpoint {
        pid,
        address: Ipv4Addr::LOCALHOST.into(),
        port,
    }
}

#[test]
fn related_listeners_share_resources_once_without_extending_stop_scope() {
    let mut processes = HashMap::from([
        process(10, 0, "project"),
        process(20, 10, "project"),
        process(30, 20, "project"),
        process(40, 10, "different"),
        process(5, 10, "project"), // An older process with a now-reused parent PID.
    ]);
    let backend = processes.get_mut(&30).unwrap();
    backend.exe = r"C:\Tools\python.exe".into();
    backend.runtime = classify::refine(
        classify::by_name("python"),
        "python app.py --secret PRIVATE",
    );
    let endpoints = vec![
        endpoint(20, 3010),
        endpoint(20, 3020),
        endpoint(30, 3030),
        endpoint(40, 3040),
        endpoint(5, 3050),
    ];
    let result = group(&processes, &HashMap::new(), endpoints, false);
    assert_eq!(result.external.len(), 3);
    let project = &result.external[1];
    assert_eq!(project.pids, [10, 20, 30]);
    assert_eq!(project.key.pid, 20);
    assert_eq!(project.memory, Some(3_000));
    assert_eq!(project.cpu, Some(3.0));
    assert_eq!(project.endpoints.len(), 3);
    assert!(!project.can_force_stop());
    assert_eq!(project.owner_exe(20), Some(Path::new(r"C:\Tools\node.exe")));
    assert_eq!(
        project.owner_exe(30),
        Some(Path::new(r"C:\Tools\python.exe"))
    );
    assert_eq!(project.owner_command(30), Some("python app.py …"));
    assert_eq!(project.owner_command(20), None);
    assert_eq!(project.owner_exe(40), None);
    assert_eq!(project.owner_command(40), None);
}

#[test]
fn jobs_take_priority_over_process_trees_even_without_a_listener() {
    let processes = HashMap::from([
        process(10, 0, "project"),
        process(20, 10, "project"),
        process(30, 20, "project"),
    ]);
    let jobs = HashMap::from([(20, 7), (30, 8)]);
    let result = group(
        &processes,
        &jobs,
        vec![endpoint(10, 3000), endpoint(30, 3040)],
        true,
    );
    assert_eq!(result.external.len(), 1);
    assert_eq!(result.external[0].pids, [10]);
    assert!(result.managed[&7].endpoints.is_empty());
    assert_eq!(result.managed[&8].pids, [30]);
    assert!(!result.managed[&8].can_force_stop());
}

#[test]
fn only_high_confidence_workers_are_opt_in() {
    let mut processes = HashMap::from([process(10, 0, "one"), process(20, 0, "two")]);
    let worker = processes.get_mut(&20).unwrap();
    worker.runtime = classify::refine(worker.runtime, "node worker.js");
    let jobs = HashMap::new();
    assert!(group(&processes, &jobs, vec![], false).external.is_empty());
    let result = group(&processes, &jobs, vec![], true);
    assert_eq!(result.external.len(), 1);
    assert_eq!(result.external[0].key.pid, 20);
    assert!(!result.external[0].can_force_stop());
}

#[test]
fn reused_pids_never_inherit_cpu_history() {
    let mut scanner = Scanner::default();
    let mut first = HashMap::from([process(1, 0, "old")]);
    first.get_mut(&1).unwrap().ticks = Some(15);
    scanner.sample_cpu(&mut first);
    let mut second = HashMap::from([process(1, 0, "new")]);
    let proc = second.get_mut(&1).unwrap();
    proc.ticks = Some(100);
    proc.cpu = None;
    proc.key.created += 1;
    scanner.sample_cpu(&mut second);
    assert!(second[&1].cpu.is_none());
    assert_eq!(scanner.previous.len(), 1);
    scanner.sample_cpu(&mut HashMap::new());
    assert!(scanner.previous.is_empty());
}

#[test]
fn unverified_or_self_stop_is_refused() {
    assert!(force_stop_external(ProcessKey::default()).is_err());
    assert!(
        force_stop_external(ProcessKey {
            pid: std::process::id(),
            created: 1
        })
        .is_err()
    );
}
