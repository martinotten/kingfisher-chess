//! Moving the keyboard focus with Tab, freely or kept inside a dialog.

use gpui::{App, FocusHandle, KeyDownEvent, Window};

/// Whether the key moves the focus, and if so whether backwards.
fn direction(event: &KeyDownEvent) -> Option<bool> {
    let modifiers = event.keystroke.modifiers;
    let plain = !modifiers.control && !modifiers.alt && !modifiers.platform;
    (event.keystroke.key == "tab" && plain).then_some(modifiers.shift)
}

fn step(backwards: bool, window: &mut Window, cx: &mut App) {
    if backwards {
        window.focus_prev(cx);
    } else {
        window.focus_next(cx);
    }
}

/// Moves the focus to the next control on Tab, to the previous one on Shift+Tab.
pub fn move_focus(event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    if let Some(backwards) = direction(event) {
        cx.stop_propagation();
        step(backwards, window, cx);
    }
}

/// Like [`move_focus`], but starts again at the other end of `dialog` instead of
/// leaving it. The dialog element has to track `dialog`.
pub fn move_focus_inside(
    dialog: &FocusHandle,
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(backwards) = direction(event) else {
        return;
    };
    cx.stop_propagation();
    step(backwards, window, cx);
    if dialog.contains_focused(window, cx) {
        return;
    }
    if backwards {
        focus_last_inside(dialog, window, cx);
    } else {
        window.focus(dialog, cx);
        window.focus_next(cx);
    }
}

/// Walks the tab order once. It ends when the focus leaves the dialog or comes
/// back to a control it has seen, so a lone dialog cannot loop forever.
fn focus_last_inside(dialog: &FocusHandle, window: &mut Window, cx: &mut App) {
    window.focus(dialog, cx);
    let mut visited = vec![dialog.clone()];
    loop {
        window.focus_next(cx);
        let Some(focused) = window.focused(cx) else {
            break;
        };
        if visited.contains(&focused) || !dialog.contains(&focused, window) {
            break;
        }
        visited.push(focused);
    }
    if let Some(last) = visited.last() {
        window.focus(last, cx);
    }
}
