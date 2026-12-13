use super::*;
use crate::desktop::Surface;
use std::sync::mpsc;

mod live;
mod performance;
#[path = "../../tests/support/mod.rs"]
mod support;

fn app_with_projects(n: u64) -> App {
    let mut cfg = Config::default();
    for id in 1..=n {
        cfg.projects.push(Project {
            id,
            name: format!("Server {id:02}"),
            directory: format!(r"C:\local projects\árvíz\{id}").into(),
            program: "node".into(),
            args: vec!["app.js".into()],
            ..Project::default()
        });
    }
    if n > 0 {
        cfg.workspaces.push(Workspace {
            id: n + 1,
            name: "Team".into(),
            projects: (1..=n).rev().collect(),
        });
    }
    let mut app = App::new(cfg, mpsc::channel().0, false);
    app.loaded = true;
    app
}

#[test]
fn both_add_project_buttons_respond_to_a_click_on_each_empty_page() {
    for page in [Page::Running, Page::Projects] {
        for index in 0..2 {
            let mut app = app_with_projects(0);
            app.navigate(page);
            crate::desktop::tests::click_button(&mut app, Action::NewProject, index);
            assert!(app.editor.is_some(), "{page:?} Add project button {index}");
            assert_eq!(app.set_focus, Some(Focus::Field(Field::Directory)));
        }
    }
}

#[test]
fn hovering_add_project_highlights_only_the_button_under_the_pointer() {
    let mut app = app_with_projects(0);
    let normal = app.view(1044, 691);
    let buttons: Vec<_> = normal
        .controls
        .iter()
        .filter(|widget| widget.key == Focus::Button(Action::NewProject))
        .map(|widget| widget.rect)
        .collect();
    assert_eq!(buttons.len(), 2);
    let fill = |frame: &Frame, area| {
        frame
            .paint
            .iter()
            .find_map(|op| match op {
                Paint::Box(r, _, color, _) if *r == area => Some(*color),
                _ => None,
            })
            .expect("missing button face")
    };
    for &hovered in &buttons {
        app.hover = Some(ButtonHit {
            action: Action::NewProject,
            rect: hovered,
        });
        let frame = app.view(1044, 691);
        for &button in &buttons {
            assert_eq!(
                fill(&frame, button) != fill(&normal, button),
                button == hovered
            );
        }
    }
}

#[test]
fn repeated_actions_in_the_toolbar_and_empty_list_do_not_steal_clicks() {
    for index in 0..2 {
        let mut app = app_with_projects(1);
        app.cfg.workspaces.clear();
        app.navigate(Page::Workspaces);
        crate::desktop::tests::click_button(&mut app, Action::NewWorkspace, index);
        assert_eq!(app.set_focus, Some(Focus::Field(Field::Name)));

        let mut app = app_with_projects(1);
        app.navigate(Page::Running);
        crate::desktop::tests::click_button(&mut app, Action::Page(Page::Projects), index);
        assert_eq!(app.page, Page::Projects);
    }
}

#[test]
fn native_controls_never_erase_with_a_light_brush_during_dark_transitions() {
    let mut app = app_with_projects(4);
    app.cfg.settings.theme = Theme::Dark;
    let mut frames = vec![("running", app.view(1044, 691))];
    app.filter_commands(String::new());
    frames.push(("palette", app.view(1044, 691)));
    app.palette = None;
    frames.push(("running after palette", app.view(1044, 691)));
    app.navigate(Page::Projects);
    frames.push(("projects", app.view(1044, 691)));
    app.select(Key::Project(1).into());
    frames.push(("details", app.view(1044, 691)));
    app.show_logs = true;
    frames.push(("logs", app.view(1044, 691)));
    app.show_logs = false;
    frames.push(("details again", app.view(1044, 691)));
    crate::desktop::check_transitions(frames);
}

fn assert_layout(frame: &Frame) {
    for (i, widget) in frame.controls.iter().enumerate() {
        let r = widget.rect;
        assert!(
            r.w > 0
                && r.h > 0
                && r.x >= 0
                && r.y >= 0
                && r.right() <= frame.w
                && r.bottom() <= frame.h,
            "{:?} at {r:?} outside {}×{}",
            widget.key,
            frame.w,
            frame.h
        );
        for other in &frame.controls[..i] {
            let b = other.rect;
            assert!(
                r.x >= b.right() || b.x >= r.right() || r.y >= b.bottom() || b.y >= r.bottom(),
                "{:?} {r:?} overlaps {:?} {b:?} at {}×{}",
                widget.key,
                other.key,
                frame.w,
                frame.h
            );
        }
    }
}

#[test]
fn controls_fit_on_all_pages_and_form_tabs() {
    for (w, h) in [
        (776, 451),
        (776, 533),
        (857, 586),
        (1044, 691),
        (1920, 1000),
    ] {
        for n in [0, 1, 25] {
            let mut app = app_with_projects(n);
            for page in Page::ALL {
                app.navigate(page);
                assert_layout(&app.view(w, h));
                if let Some(item) = app.items().last().copied() {
                    app.select(item);
                    assert_layout(&app.view(w, h));
                    app.show_logs = true;
                    assert_layout(&app.view(w, h));
                }
                app.changed(Field::Search, "unmatched".into());
                assert_layout(&app.view(w, h));
            }
            app.filter_commands("server".into());
            assert_layout(&app.view(w, h));
            app.palette = None;
            app.prompt_exit(4);
            assert_layout(&app.view(w, h));
            app.prompt = None;
            for (editor, tabs) in [
                (Editor::project(Project::default()), 3),
                (Editor::settings(Settings::default()), 4),
                (Editor::workspace(Workspace::default()), 1),
            ] {
                app.editor = Some(editor);
                for tab in 0..tabs {
                    app.editor.as_mut().unwrap().tab = tab;
                    assert_layout(&app.view(w, h));
                }
            }
        }
    }
}

#[test]
fn opening_details_keeps_selected_project_visible_after_the_list_shrinks() {
    let mut app = app_with_projects(19);
    app.navigate(Page::Projects);
    let dimensions = (776, 533);
    let frame = app.view(dimensions.0, dimensions.1);
    let visible = frame.tracks[0].visible;
    let item = app.items()[visible - 1];
    app.select(item);
    let frame = app.view(dimensions.0, dimensions.1);
    assert!(frame.tracks[0].visible < visible);
    assert!(
        frame
            .controls
            .iter()
            .any(|w| w.key == Focus::Button(Action::Select(item)))
    );
    app.scroll_to(Scroll::List, 0, visible);
    assert_eq!(app.view(dimensions.0, dimensions.1).tracks[0].offset, 0);
}

#[test]
fn changing_directory_discards_old_suggestions_and_protects_manual_fields() {
    let app = app_with_projects(1);
    let p = &app.cfg.projects[0];
    let mut editor = Editor::project(p.clone());
    let mut detected = p.clone();
    detected.runtime = "Node.js".into();
    detected.program = "npm".into();
    let data = switchboard::config::Detection {
        project: detected,
        commands: vec![("npm".into(), vec!["run".into(), "dev".into()])],
        warning: None,
    };
    editor.detected(data);
    assert_eq!(editor.fields[&Field::Program], "node");
    editor.set_field(Field::Directory, r"C:\another".into());
    let Draft::Project {
        project, commands, ..
    } = &editor.draft
    else {
        unreachable!()
    };
    assert!(commands.is_empty() && project.runtime.is_empty());
    let mut cfg = app.cfg.clone();
    assert_eq!(editor.apply(&mut cfg).unwrap(), Some(Key::Project(1)));
    assert_eq!(
        cfg.projects[0].directory,
        std::path::Path::new(r"C:\another")
    );
    assert_eq!(cfg.projects[0].args, p.args);
}

#[test]
fn folder_change_resets_only_fields_filled_by_detection() {
    let mut editor = Editor::project(Project::default());
    let project = app_with_projects(1).cfg.projects.pop().unwrap();
    editor.detected(switchboard::config::Detection {
        project,
        ..Default::default()
    });
    assert!(!editor.fields[&Field::Program].is_empty());
    editor.set_field(Field::Name, "User's name".into());
    editor.set_field(Field::Directory, r"C:\other".into());
    assert_eq!(editor.fields[&Field::Name], "User's name");
    assert!(editor.fields[&Field::Program].is_empty());
    assert!(editor.fields[&Field::Args].is_empty());
}

#[test]
fn listener_click_uses_displayed_port_and_disappearing_port_closes_its_inspector() {
    let mut app = app_with_projects(0);
    let mut server = Server::default();
    server.key = ProcessKey {
        pid: 100,
        created: 1,
    };
    server.name = "Listener".into();
    server.is_dev = true;
    let endpoint = Endpoint {
        address: "127.0.0.1".parse().unwrap(),
        pid: 100,
        port: 3211,
    };
    server.endpoints.push(endpoint);
    let item = Item {
        key: Key::External(server.key),
        endpoint: Some(endpoint),
    };
    app.report.snapshot.external.push(server);
    let frame = app.view(776, 533);
    assert_layout(&frame);
    assert!(
        frame
            .controls
            .iter()
            .any(|w| w.key == Focus::Button(Action::Tool(item, Tool::Browser)))
    );
    app.locate(item);
    assert_eq!(app.page, Page::Ports);
    assert_layout(&app.view(776, 533));
    let mut report = std::mem::take(&mut app.report);
    report.snapshot.external[0].endpoints.clear();
    app.apply_report(report);
    assert!(app.selected.is_none());
}

#[test]
fn palette_refreshes_stale_tray_results_and_preserves_a_highlighted_action() {
    let mut app = app_with_projects(0);
    app.filter_commands("65340".into());
    assert!(app.palette.as_ref().unwrap().items.is_empty());
    let mut report = Report::default();
    let mut server = Server::default();
    server.key = ProcessKey {
        pid: 100,
        created: 1,
    };
    server.name = "Preview".into();
    server.is_dev = true;
    server.endpoints.push(Endpoint {
        address: "127.0.0.1".parse().unwrap(),
        pid: 100,
        port: 65340,
    });
    report.snapshot.external.push(server);
    app.apply_report(report);
    assert!(!app.palette.as_ref().unwrap().items.is_empty());
    app.filter_commands(String::new());
    let p = app.palette.as_mut().unwrap();
    p.index = p
        .items
        .iter()
        .position(|choice| choice.action == Action::Settings)
        .unwrap();
    app.apply_report(Report::default());
    let p = app.palette.as_ref().unwrap();
    assert_eq!(p.items[p.index].action, Action::Settings);
    app.view(1044, 691);
    app.background_click(530, 82);
    assert!(app.palette.is_some());
    app.background_click(12, 82);
    assert!(app.palette.is_none());
}

#[test]
fn gdi_resizes_buffers_and_switches_theme_at_multiple_dpi_scales() {
    let mut app = app_with_projects(8);
    let mut canvas = Surface::new();
    app.locate(Key::Project(3).into());
    for (dpi, w, h) in [
        (96, 1044, 691),
        (120, 776, 533),
        (144, 920, 600),
        (192, 1060, 730),
    ] {
        for theme in [Theme::Light, Theme::Dark] {
            app.cfg.settings.theme = theme;
            let frame = app.view(w, h);
            assert_layout(&frame);
            canvas.render(frame, dpi);
        }
    }
}

#[test]
fn theme_text_and_status_colors_are_readable_on_rows_and_fields() {
    fn luminance(color: Color) -> f64 {
        let channel = |shift: u32| {
            let s = ((color >> shift) & 255) as f64 / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }
    let ratio = |a, b| {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    };
    let mut app = app_with_projects(0);
    for theme in [Theme::Light, Theme::Dark] {
        app.cfg.settings.theme = theme;
        let c = Frame::new(1044, 691, &app).c;
        for foreground in [c.text, c.sub, c.soft, c.green, c.red, c.amber, c.accent] {
            for background in [c.bg, c.bar, c.hover, c.selected, c.input] {
                assert!(
                    ratio(foreground, background) >= 4.5,
                    "low contrast for #{foreground:06x} on #{background:06x}"
                );
            }
        }
        assert!(ratio(c.on_primary, c.primary) >= 4.5);
    }
}

#[test]
#[ignore = "writes a GDI client capture into the test output directory"]
fn capture_empty_state() {
    let mut app = app_with_projects(0);
    app.cfg.settings.theme = Theme::Dark;
    let dir = std::path::Path::new("target/verification");
    std::fs::create_dir_all(dir).unwrap();
    Surface::new().save(app.view(1044, 691), 96, &dir.join("empty.bmp"));
}
