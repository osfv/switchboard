//! Exercise real button capture and notification on a private hidden parent.
//! No application profile, desktop input or global shortcut is involved.
use super::*;
use window::repaint::TestParent;

#[test]
fn hover_rearms_and_ignores_a_previous_buttons_leave() {
    let parent = TestParent::new();
    let mut desktop = Desktop::new(parent.0, null_mut()).unwrap();
    let mut app = App::new(Config::default(), mpsc::channel().0, false);
    desktop.render(&mut app).unwrap();
    let controls = &mut desktop.controls;
    let first = controls.items[0].hwnd;
    let second = controls.items[1].hwnd;

    // These controls are hidden, so requesting leave tracking posts a
    // notification immediately without moving the system pointer.
    let leave = |button| {
        let mut msg = MSG::default();
        // SAFETY: this reads only messages for our own hidden button.
        assert_ne!(
            unsafe { PeekMessageW(&mut msg, button, WM_MOUSELEAVE, WM_MOUSELEAVE, PM_REMOVE) },
            0
        );
        msg.hwnd
    };
    assert!(controls.mouse_move(first));
    assert!(!controls.mouse_move(first));
    assert!(controls.mouse_move(second));
    assert!(!controls.mouse_leave(leave(first)));
    assert_eq!(controls.hovered_button(), controls.button(second));
    assert!(controls.mouse_leave(leave(second)));
    assert_eq!(controls.hovered_button(), None);
    assert!(controls.mouse_move(second));
    assert!(controls.mouse_leave(leave(second)));
}

pub(crate) fn click_button(app: &mut App, action: Action, occurrence: usize) {
    let parent = TestParent::new();
    let mut desktop = Desktop::new(parent.0, null_mut()).unwrap();
    desktop.render(app).unwrap();
    let button = desktop
        .controls
        .items
        .iter()
        .filter(|child| child.spec.key == Focus::Button(action))
        .nth(occurrence)
        .expect("missing button")
        .hwnd;
    assert!(desktop.controls.mouse_move(button));
    desktop.render(app).unwrap();

    // A real click keeps its screen position as the pressed state redraws.
    // BM_CLICK would skip that redraw and hide a moving control.
    // SAFETY: all messages target a live child of our hidden test window.
    unsafe {
        let mut area = RECT::default();
        assert_ne!(GetWindowRect(button, &mut area), 0);
        let point = POINT {
            x: (area.left + area.right) / 2,
            y: (area.top + area.bottom) / 2,
        };
        let local = || {
            let mut p = point;
            assert_ne!(ScreenToClient(button, &mut p), 0);
            (p.x as u16 as isize) | ((p.y as u16 as isize) << 16)
        };
        app.pressed = desktop.controls.button(button);
        SendMessageW(button, WM_LBUTTONDOWN, 1, local());
        desktop.render(app).unwrap();
        // Windows recomputes hover after moving a window under a stationary mouse.
        SendMessageW(button, WM_MOUSEMOVE, 1, local());
        app.pressed = None;
        SendMessageW(button, WM_LBUTTONUP, 0, local());
        assert_eq!(IsWindowVisible(parent.0), 0);
        let mut after = RECT::default();
        assert_ne!(GetWindowRect(button, &mut after), 0);
        assert_eq!(
            (area.left, area.top),
            (after.left, after.top),
            "button moved during mouse capture"
        );
    }
    while let Some(input) = window::next_input() {
        desktop.dispatch(app, input);
    }
}
