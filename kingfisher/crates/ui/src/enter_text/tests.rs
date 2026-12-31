use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AppContext, EntityInputHandler, InteractiveElement, IntoElement, Modifiers as GpuiModifiers,
    MouseButton, ParentElement, Styled, TestAppContext,
};

use super::edit_field::TextEditor;
use super::read_positions::{
    grapheme_count, line_end, line_start, next_grapheme, next_word, previous_grapheme,
    previous_word, sanitize_insert, truncate_graphemes, utf8_to_utf16, utf16_to_utf8,
    vertical_offset,
};
use super::render_text_input::TextInputView;
use crate::apply_theme::{Theme, ThemeSettings, apply_theme};
use crate::translate_text::Language;

fn editor_with(text: &str) -> TextEditor {
    let mut editor = TextEditor::new(false);
    editor.set_text(text);
    editor
}

#[test]
fn grapheme_movement_handles_emoji_and_combining_marks() {
    let text = "a😀e\u{301}b";
    let editor = editor_with(text);
    assert_eq!(editor.text(), text);
    assert_eq!(next_grapheme("x", 0), 1);
    assert_eq!(previous_grapheme("x", 1), 0);
    assert_eq!(grapheme_count("a😀e\u{301}b"), 4);
    assert_eq!(grapheme_count("e\u{301}"), 1);
    assert_eq!(line_start("ab\ncd", 4), 3);
    assert_eq!(line_end("ab\ncd", 1), 2);
    assert_eq!(line_end("ab\ncd", 3), 5);
}

#[test]
fn grapheme_editing_deletes_whole_clusters() {
    let mut editor = editor_with("a😀e\u{301}b");
    editor.move_end(false);
    assert!(editor.backspace());
    assert_eq!(editor.text(), "a😀e\u{301}");
    assert!(editor.backspace());
    assert_eq!(editor.text(), "a😀");
}

#[test]
fn delete_removes_next_grapheme_and_empty_edges() {
    let mut editor = editor_with("a😀e\u{301}b");
    editor.set_selection(0, 0);
    assert!(editor.delete());
    assert_eq!(editor.text(), "😀e\u{301}b");
    editor.set_selection(editor.text().len(), editor.text().len());
    assert!(editor.backspace());
    assert_eq!(editor.text(), "😀e\u{301}");
    let mut empty = TextEditor::new(false);
    assert!(!empty.delete());
    assert!(!empty.backspace());
}

#[test]
fn utf8_to_utf16_handles_emoji_and_combining_marks() {
    let text = "a😀e\u{301}b";
    assert_eq!(utf8_to_utf16(text, 0), 0);
    assert_eq!(utf8_to_utf16(text, 1), 1);
    assert_eq!(utf8_to_utf16(text, 5), 3);
    assert_eq!(utf8_to_utf16(text, 8), 5);
    assert_eq!(utf8_to_utf16(text, text.len()), 6);
}

#[test]
fn utf16_to_utf8_handles_emoji_and_combining_marks() {
    let text = "a😀e\u{301}b";
    assert_eq!(utf16_to_utf8(text, 0), 0);
    assert_eq!(utf16_to_utf8(text, 1), 1);
    assert_eq!(utf16_to_utf8(text, 3), 5);
    assert_eq!(utf16_to_utf8(text, 5), 8);
    assert_eq!(utf16_to_utf8(text, 6), text.len());
}

#[test]
fn editor_converts_utf16_ranges_and_text() {
    let text = "a😀e\u{301}b";
    let mut editor = editor_with(text);
    assert_eq!(editor.to_utf16(5), 3);
    assert_eq!(editor.from_utf16(3), 5);
    editor.set_selection(1, 8);
    assert_eq!(editor.range_to_utf16(&editor.selection()), 1..5);
    assert_eq!(editor.range_from_utf16(&(1..5)), 1..8);
    assert_eq!(editor.text_for_utf16_range(1..3), "😀");
    editor.select_all();
    assert_eq!(editor.copy(), Some(text.to_owned()));
}

#[test]
fn word_boundaries_move_over_punctuation_and_spaces() {
    let text = "  foo_bar-baz  ";
    assert_eq!(next_word(text, 0), 9);
    assert_eq!(next_word(text, 9), 10);
    assert_eq!(next_word(text, 10), 13);
    assert_eq!(next_word(text, 13), 15);
    assert_eq!(previous_word(text, 15), 10);
    assert_eq!(previous_word(text, 10), 9);
    assert_eq!(previous_word(text, 9), 2);
    assert_eq!(previous_word(text, 2), 0);
}

#[test]
fn editor_word_moves_and_extends_selection() {
    let text = "  foo_bar-baz  ";
    let mut editor = editor_with(text);
    editor.set_selection(0, 0);
    editor.move_word_right(false);
    assert_eq!(editor.cursor(), 9);
    editor.move_word_left(false);
    assert_eq!(editor.cursor(), 2);
    editor.move_word_right(true);
    assert_eq!(editor.selection(), 2..9);
    editor.move_word_right(false);
    assert_eq!(editor.selection(), 9..9);
}

#[test]
fn vertical_offset_preserves_columns_and_clamps() {
    let text = "abcd\nxy\nz";
    assert_eq!(vertical_offset(text, 1, true), 1);
    assert_eq!(vertical_offset(text, 3, false), 7);
    assert_eq!(vertical_offset(text, 1, false), 6);
    assert_eq!(vertical_offset(text, 6, true), 1);
    assert_eq!(vertical_offset(text, 8, true), 5);
    assert_eq!(vertical_offset(text, 9, false), 9);
    assert_eq!(vertical_offset(text, 8, false), 8);
}

#[test]
fn line_and_vertical_editor_moves() {
    let text = "abcd\nxy\nz";
    let mut editor = TextEditor::new(true);
    editor.set_text(text);
    editor.set_selection(3, 3);
    editor.move_vertical(false, false);
    assert_eq!(editor.cursor(), 7);
    editor.move_home(false);
    assert_eq!(editor.cursor(), 5);
    editor.move_end(false);
    assert_eq!(editor.cursor(), 7);
    editor.move_vertical(true, true);
    assert_eq!(editor.selection(), 2..7);
    editor.move_home(false);
    assert_eq!(editor.cursor(), 0);
    editor.move_end(false);
    assert_eq!(editor.cursor(), 4);
}

#[test]
fn sanitize_and_truncate_respect_mode_and_graphemes() {
    assert_eq!(sanitize_insert("a\r\nb\nc", false), "a b c");
    assert_eq!(sanitize_insert("a\r\nb\nc", true), "a\nb\nc");
    assert_eq!(sanitize_insert("a\u{0007}b\t", true), "ab");
    assert_eq!(sanitize_insert("a\u{0007}b\t", false), "ab");
    assert_eq!(truncate_graphemes("a😀e\u{301}b", 0), "");
    assert_eq!(truncate_graphemes("a😀e\u{301}b", 2), "a😀");
    assert_eq!(truncate_graphemes("a😀e\u{301}b", 9), "a😀e\u{301}b");
    assert_eq!(sanitize_insert("", true), "");
}

#[test]
fn selection_operations_copy_cut_and_insert() {
    let mut editor = editor_with("hello");
    editor.set_selection(5, 1);
    assert!(editor.selection_reversed());
    assert_eq!(editor.selection(), 1..5);
    assert_eq!(editor.copy(), Some("ello".to_owned()));
    assert!(editor.insert("i"));
    assert_eq!(editor.text(), "hi");
    assert_eq!(editor.cursor(), 2);
    editor.select_all();
    assert_eq!(editor.cut(), Some("hi".to_owned()));
    assert_eq!(editor.text(), "");
}

#[test]
fn empty_selection_copy_cut_and_delete() {
    let mut editor = editor_with("hi");
    editor.set_selection(1, 1);
    assert_eq!(editor.copy(), None);
    assert_eq!(editor.cut(), None);
    editor.paste("new");
    assert_eq!(editor.text(), "hnewi");
    editor.select_all();
    assert!(editor.delete());
    assert_eq!(editor.text(), "");
    editor.paste("x");
    editor.select_all();
    assert!(editor.backspace());
    assert_eq!(editor.text(), "");
}

#[test]
fn undo_restores_and_enables_redo() {
    let mut editor = TextEditor::new(false);
    assert!(!editor.undo());
    assert!(!editor.redo());
    assert!(editor.insert("a"));
    assert!(editor.insert("b"));
    assert!(editor.undo());
    assert_eq!(editor.text(), "a");
    assert!(editor.can_undo());
    assert!(editor.can_redo());
}

#[test]
fn redo_reapplies_the_undone_edit() {
    let mut editor = TextEditor::new(false);
    assert!(editor.insert("a"));
    assert!(editor.insert("b"));
    assert!(editor.undo());
    assert!(editor.redo());
    assert_eq!(editor.text(), "ab");
    assert!(!editor.can_redo());
}

#[test]
fn new_edit_clears_redo_history() {
    let mut editor = TextEditor::new(false);
    assert!(editor.insert("a"));
    assert!(editor.undo());
    assert!(editor.insert("b"));
    assert!(!editor.can_redo());
    assert_eq!(editor.text(), "b");
}

#[test]
fn undo_stops_at_an_empty_editor() {
    let mut editor = TextEditor::new(false);
    assert!(editor.insert("a"));
    assert!(editor.undo());
    assert_eq!(editor.text(), "");
    assert!(!editor.undo());
}

#[test]
fn undo_history_is_bounded_to_one_hundred_steps() {
    let mut editor = TextEditor::new(false);
    for _ in 0..105 {
        assert!(editor.insert("a"));
    }
    let mut undone = 0usize;
    while editor.undo() {
        undone += 1;
    }
    assert_eq!(undone, 100);
    assert_eq!(editor.text().len(), 5);
}

#[test]
fn disabled_rejects_text_edits() {
    let mut editor = editor_with("abc").with_disabled(true);
    assert!(editor.is_disabled());
    assert!(!editor.insert("x"));
    assert!(!editor.backspace());
    assert!(!editor.delete());
    assert!(!editor.paste("x"));
    assert_eq!(editor.text(), "abc");
}

#[test]
fn disabled_rejects_cut_and_history() {
    let mut editor = TextEditor::new(false);
    editor.set_text("abc");
    editor.set_disabled(true);
    assert_eq!(editor.cut(), None);
    assert!(!editor.undo());
    assert!(!editor.redo());
    assert!(!editor.replace_range(0..1, "x"));
    assert_eq!(editor.text(), "abc");
}

#[test]
fn disabled_rejects_utf16_replacements_then_recovers() {
    let mut editor = TextEditor::new(false);
    editor.set_text("abc");
    editor.set_disabled(true);
    assert!(!editor.replace_utf16_range(None, "x"));
    assert!(!editor.replace_and_mark_utf16(None, "x", None));
    assert_eq!(editor.copy(), None);
    editor.set_disabled(false);
    assert!(editor.insert("d"));
    assert_eq!(editor.text(), "abcd");
}

#[test]
fn max_length_truncates_insertions_by_grapheme() {
    let mut editor = TextEditor::new(false).with_max_length(4);
    assert_eq!(editor.max_length(), Some(4));
    assert!(editor.insert("a😀e\u{301}bc"));
    assert_eq!(editor.text(), "a😀e\u{301}b");
    assert!(!editor.insert("z"));
    editor.set_selection(1, 1);
    assert!(!editor.insert("xy"));
    editor.select_all();
    assert!(editor.insert("1234"));
    assert_eq!(editor.text(), "1234");
}

#[test]
fn changing_max_length_truncates_and_clears_history() {
    let mut editor = editor_with("abcdef");
    editor.set_max_length(Some(3));
    assert_eq!(editor.text(), "abc");
    assert_eq!(editor.cursor(), 3);
    assert!(!editor.can_undo());
    editor.set_max_length(None);
    assert!(editor.insert("def"));
    assert_eq!(editor.text(), "abcdef");
}

#[test]
fn insert_rejects_control_only_and_deletes_selection_with_empty_text() {
    let mut editor = editor_with("abc");
    editor.select_all();
    assert!(!editor.insert("\u{0007}"));
    assert_eq!(editor.text(), "abc");
    assert!(editor.insert(""));
    assert_eq!(editor.text(), "");
    editor.set_text("abc");
    editor.select_all();
    assert!(editor.replace_range(0..3, ""));
    assert_eq!(editor.text(), "");
}

#[test]
fn replace_range_sanitizes_newlines_by_mode() {
    let mut editor = TextEditor::new(false);
    editor.set_text("hello");
    assert!(editor.replace_range(0..5, "a\r\nb"));
    assert_eq!(editor.text(), "a b");
    editor.set_text("hello");
    assert!(editor.replace_range(1..2, "\n"));
    assert_eq!(editor.text(), "h llo");
    assert!(!editor.replace_range(0..0, ""));
}

#[test]
fn multiline_insert_allows_newlines_and_sanitizes_crlf() {
    let mut editor = TextEditor::new(true);
    assert!(editor.is_multiline());
    assert!(editor.insert("a\r\nb"));
    assert_eq!(editor.text(), "a\nb");
    assert!(editor.insert("\n"));
    assert_eq!(editor.text(), "a\nb\n");
    assert!(editor.backspace());
    assert_eq!(editor.text(), "a\nb");
}

#[test]
fn replace_utf16_range_uses_selection_and_clamped_ranges() {
    let mut editor = editor_with("a😀b");
    editor.set_selection(1, 5);
    assert!(editor.replace_utf16_range(Some(1..3), "X"));
    assert_eq!(editor.text(), "aXb");
    editor.set_selection(1, 2);
    assert!(editor.replace_utf16_range(None, "!"));
    assert_eq!(editor.text(), "a!b");
    assert!(editor.replace_range(99..100, "?"));
    assert_eq!(editor.text(), "a!b?");
}

#[test]
fn replace_utf16_range_prefers_the_marked_range() {
    let mut editor = editor_with("a!b?");
    editor.set_selection(4, 4);
    assert!(editor.replace_and_mark_utf16(None, "日", None));
    assert_eq!(editor.text(), "a!b?日");
    assert_eq!(editor.marked_range(), Some(4..7));
    assert!(editor.replace_utf16_range(None, "本"));
    assert_eq!(editor.text(), "a!b?本");
    assert_eq!(editor.marked_range(), None);
}

#[test]
fn ime_marking_tracks_composition_range_and_selection() {
    let mut editor = TextEditor::new(false);
    assert!(editor.replace_and_mark_utf16(None, "に", Some(1..1)));
    assert_eq!(editor.text(), "に");
    assert_eq!(editor.marked_range(), Some(0..3));
    assert_eq!(editor.selection(), 3..3);
    assert!(editor.replace_and_mark_utf16(None, "にほん", None));
    assert_eq!(editor.text(), "にほん");
    assert_eq!(editor.marked_range(), Some(0..9));
}

#[test]
fn unmark_clears_marked_range_and_undo_steps_back() {
    let mut editor = TextEditor::new(false);
    assert!(editor.replace_and_mark_utf16(None, "に", Some(1..1)));
    assert!(editor.replace_and_mark_utf16(None, "にほん", None));
    editor.unmark();
    assert_eq!(editor.marked_range(), None);
    assert!(editor.undo());
    assert_eq!(editor.text(), "に");
    assert!(editor.undo());
    assert_eq!(editor.text(), "");
}

#[test]
fn replace_and_mark_selects_relative_range() {
    let mut editor = TextEditor::new(false).with_max_length(3);
    assert!(editor.insert("abc"));
    editor.set_selection(1, 2);
    assert!(editor.replace_and_mark_utf16(Some(1..2), "X", Some(0..1)));
    assert_eq!(editor.text(), "aXc");
    assert_eq!(editor.marked_range(), Some(1..2));
    assert_eq!(editor.selection(), 1..2);
    assert!(editor.replace_and_mark_utf16(None, "x", Some(0..1)));
    assert_eq!(editor.text(), "axc");
}

#[test]
fn replace_and_mark_rejects_limits_disabled_and_empty() {
    let mut full = TextEditor::new(false).with_max_length(2);
    assert!(full.insert("ab"));
    full.set_selection(0, 0);
    assert!(!full.replace_and_mark_utf16(None, "xyz", None));
    assert_eq!(full.text(), "ab");
    let mut disabled = TextEditor::new(false).with_disabled(true);
    assert!(!disabled.replace_and_mark_utf16(None, "x", None));
    assert!(disabled.marked_range().is_none());
    let mut empty = TextEditor::new(false);
    assert!(!empty.replace_and_mark_utf16(None, "", None));
}

#[test]
fn moving_without_extension_collapses_or_leaves_ends() {
    let mut editor = editor_with("hello world");
    editor.select_all();
    editor.move_left(false);
    assert_eq!(editor.selection(), 0..0);
    editor.select_all();
    editor.move_right(false);
    assert_eq!(editor.cursor(), 11);
    editor.select_all();
    editor.move_word_left(false);
    assert_eq!(editor.cursor(), 0);
    editor.select_all();
    editor.move_word_right(false);
    assert_eq!(editor.cursor(), 11);
    editor.select_all();
    editor.move_home(false);
    assert_eq!(editor.cursor(), 0);
    editor.select_all();
    editor.move_end(false);
    assert_eq!(editor.cursor(), 11);
}

#[test]
fn reverse_selection_and_clamping_offsets() {
    let mut editor = editor_with("e\u{301}x");
    editor.set_selection(99, 1);
    assert_eq!(editor.selection(), 1..4);
    assert!(editor.selection_reversed());
    editor.select_to(0, true);
    assert_eq!(editor.selection(), 0..4);
    editor.select_to(99, false);
    assert_eq!(editor.selection(), 4..4);
    editor.unmark();
    assert!(editor.marked_range().is_none());
}

struct ViewLog {
    changes: Vec<String>,
    submits: Vec<String>,
}

fn install_theme(cx: &mut TestAppContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
}

fn fixture(
    cx: &mut TestAppContext,
    multiline: bool,
    build: impl FnOnce(TextInputView) -> TextInputView + 'static,
) -> (
    gpui::Entity<TextInputView>,
    Rc<RefCell<ViewLog>>,
    gpui::VisualTestContext,
) {
    install_theme(cx);
    let log = Rc::new(RefCell::new(ViewLog {
        changes: Vec::new(),
        submits: Vec::new(),
    }));
    let change_log = Rc::clone(&log);
    let submit_log = Rc::clone(&log);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let view = TextInputView::new(cx, "Type here", "Field name", multiline)
            .on_change(move |text, _| change_log.borrow_mut().changes.push(text))
            .on_submit(move |text, _, _| submit_log.borrow_mut().submits.push(text));
        build(view)
    });
    let visual = visual.clone();
    (view, log, visual)
}

fn focus(view: &gpui::Entity<TextInputView>, visual: &mut gpui::VisualTestContext) {
    visual.update(|window, cx| {
        view.update(cx, |view, cx| view.focus(window, cx));
    });
}

#[gpui::test]
async fn gpui_text_input_types_and_reports_changes(cx: &mut TestAppContext) {
    let (view, log, mut visual) = fixture(cx, false, |view| view);
    focus(&view, &mut visual);
    visual.simulate_input("hi");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "hi");
    assert_eq!(log.borrow().changes.last().map(String::as_str), Some("hi"));
    visual.simulate_keystrokes("left");
    visual.simulate_input("!");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "h!i");
    visual.simulate_keystrokes("enter");
    assert_eq!(log.borrow().submits.last().map(String::as_str), Some("h!i"));
}

#[gpui::test]
async fn gpui_text_input_supports_selection_clipboard_and_undo(cx: &mut TestAppContext) {
    let (view, _log, mut visual) = fixture(cx, false, |view| view);
    focus(&view, &mut visual);
    visual.simulate_input("hello world");
    visual.simulate_keystrokes("ctrl-a");
    assert_eq!(
        visual.read(|cx| view.read(cx).editor().selection().len()),
        11
    );
    visual.simulate_keystrokes("ctrl-c");
    visual.simulate_keystrokes("home");
    visual.simulate_keystrokes("delete");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "ello world");
    visual.simulate_keystrokes("ctrl-z");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "hello world");
    visual.simulate_keystrokes("ctrl-shift-z");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "ello world");
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_keystrokes("ctrl-v");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "hello world");
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_keystrokes("ctrl-x");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "");
    assert_eq!(
        visual.read_from_clipboard().and_then(|item| item.text()),
        Some("hello world".to_owned())
    );
}

#[gpui::test]
async fn gpui_text_input_word_and_selection_keys(cx: &mut TestAppContext) {
    let (view, _log, mut visual) = fixture(cx, false, |view| view);
    focus(&view, &mut visual);
    visual.simulate_input("one two three");
    visual.simulate_keystrokes("ctrl-left");
    assert_eq!(visual.read(|cx| view.read(cx).editor().cursor()), 8);
    visual.simulate_keystrokes("ctrl-left");
    assert_eq!(visual.read(|cx| view.read(cx).editor().cursor()), 4);
    visual.simulate_keystrokes("shift-right");
    assert_eq!(visual.read(|cx| view.read(cx).editor().selection()), 4..5);
    visual.simulate_keystrokes("home");
    assert_eq!(visual.read(|cx| view.read(cx).editor().cursor()), 0);
    visual.simulate_keystrokes("end");
    assert_eq!(visual.read(|cx| view.read(cx).editor().cursor()), 13);
    visual.simulate_keystrokes("ctrl-right");
    assert_eq!(visual.read(|cx| view.read(cx).editor().cursor()), 13);
    visual.simulate_keystrokes("backspace");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "one two thre");
    visual.simulate_keystrokes("delete");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "one two thre");
}

#[gpui::test]
async fn gpui_text_input_multiline_enter_inserts_newline(cx: &mut TestAppContext) {
    let (view, log, mut visual) = fixture(cx, true, |view| view);
    focus(&view, &mut visual);
    visual.simulate_input("one");
    visual.simulate_keystrokes("enter");
    visual.simulate_input("two");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "one\ntwo");
    assert!(log.borrow().submits.is_empty());
    visual.simulate_keystrokes("up");
    assert_eq!(visual.read(|cx| view.read(cx).editor().cursor()), 3);
    visual.simulate_keystrokes("down");
    assert_eq!(visual.read(|cx| view.read(cx).editor().cursor()), 7);
}

#[gpui::test]
async fn gpui_text_input_ime_wiring(cx: &mut TestAppContext) {
    let (view, _log, mut visual) = fixture(cx, false, |view| view);
    visual.update(|_, cx| {
        view.update(cx, |view, cx| view.set_text("hello world", cx));
    });
    focus(&view, &mut visual);
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.replace_and_mark_text_in_range(Some(0..11), "にほん", Some(0..2), window, cx);
        });
    });
    assert_eq!(visual.read(|cx| view.read(cx).text()), "にほん");
    assert!(
        visual
            .read(|cx| view.read(cx).editor().marked_range())
            .is_some()
    );
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.unmark_text(window, cx);
            view.set_selected_text_range(3..3, window, cx);
        });
    });
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.replace_text_in_range(None, "語", window, cx)
        });
    });
    assert_eq!(visual.read(|cx| view.read(cx).text()), "にほん語");
    assert!(
        visual
            .read(|cx| view.read(cx).editor().marked_range())
            .is_none()
    );
}

#[gpui::test]
async fn gpui_text_input_mouse_selection_and_shift_click(cx: &mut TestAppContext) {
    let (view, _log, mut visual) = fixture(cx, false, |view| view);
    visual.update(|_, cx| {
        view.update(cx, |view, cx| view.set_text("hello world", cx));
    });
    focus(&view, &mut visual);
    let bounds = visual.debug_bounds("text-input-root").expect("root bounds");
    let left = gpui::point(
        bounds.origin.x + gpui::px(6.0),
        bounds.origin.y + gpui::px(16.0),
    );
    let right = gpui::point(
        bounds.origin.x + bounds.size.width - gpui::px(4.0),
        bounds.origin.y + gpui::px(16.0),
    );
    visual.simulate_mouse_down(left, MouseButton::Left, GpuiModifiers::default());
    visual.simulate_mouse_move(right, Some(MouseButton::Left), GpuiModifiers::default());
    visual.simulate_mouse_up(right, MouseButton::Left, GpuiModifiers::default());
    let selection = visual.read(|cx| view.read(cx).editor().selection());
    assert!(selection.end > selection.start, "selection {selection:?}");
    visual.simulate_mouse_down(
        left,
        MouseButton::Left,
        GpuiModifiers {
            shift: true,
            ..Default::default()
        },
    );
    visual.simulate_mouse_up(left, MouseButton::Left, GpuiModifiers::default());
    assert!(visual.read(|cx| view.read(cx).editor().selection().start < selection.end));
}

#[gpui::test]
async fn gpui_text_input_ime_accessibility_and_bounds(cx: &mut TestAppContext) {
    let (view, _log, mut visual) = fixture(cx, false, |view| view);
    visual.update(|_, cx| {
        view.update(cx, |view, cx| view.set_text("a😀b", cx));
    });
    focus(&view, &mut visual);
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    let tree = visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    assert!(tree.contains("Field name"), "{tree}");
    assert!(tree.contains("a😀b"), "{tree}");
    let bounds = visual.debug_bounds("text-input-root").expect("root bounds");
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut adjusted = None;
            assert_eq!(
                view.text_for_range(1..3, &mut adjusted, window, cx),
                Some("😀".to_owned())
            );
            assert_eq!(adjusted, Some(1..3));
            let selected = view
                .selected_text_range(false, window, cx)
                .expect("selection");
            assert_eq!(selected.range, 4..4);
            view.set_selected_text_range(0..1, window, cx);
            assert_eq!(view.editor().selection(), 0..1);
            assert!(view.bounds_for_range(0..1, bounds, window, cx).is_some());
            assert!(
                !view
                    .selection_bounds_for_range(0..1, bounds, window, cx)
                    .is_empty()
            );
            let index = view.character_index_for_point(
                bounds.origin + gpui::point(gpui::px(2.0), gpui::px(12.0)),
                window,
                cx,
            );
            assert!(index.is_some());
        });
    });
}

#[gpui::test]
async fn gpui_text_input_disabled_and_validation(cx: &mut TestAppContext) {
    let (view, _log, mut visual) =
        fixture(cx, false, |view| view.with_max_length(5).disabled(true));
    view.update(&mut visual, |view, cx| {
        view.set_validation(Some("Required".into()), cx);
    });
    focus(&view, &mut visual);
    visual.simulate_input("abc");
    visual.simulate_keystrokes("backspace");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "");
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    let tree = visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    assert!(tree.contains("Required"), "{tree}");
    assert!(tree.contains("Alert"), "{tree}");
}

#[gpui::test]
async fn gpui_text_input_placeholder_and_empty_bounds(cx: &mut TestAppContext) {
    let (view, _log, mut visual) = fixture(cx, false, |view| view);
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    let tree = visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    assert!(tree.contains("Type here"), "{tree}");
    let bounds = visual.debug_bounds("text-input-root").expect("root bounds");
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut adjusted = None;
            assert_eq!(
                view.text_for_range(0..0, &mut adjusted, window, cx),
                Some(String::new())
            );
            assert_eq!(
                view.character_index_for_point(bounds.origin, window, cx),
                Some(0)
            );
            assert!(view.bounds_for_range(0..0, bounds, window, cx).is_none());
        });
    });
    let disabled = fixture(cx, false, |view| view.disabled(true));
    visual.update(|window, cx| {
        disabled.0.update(cx, |view, cx| {
            assert!(view.selected_text_range(false, window, cx).is_none());
            assert!(view.selected_text_range(true, window, cx).is_some());
        });
    });
}

#[gpui::test]
async fn gpui_text_input_escape_and_empty_deletion_are_safe(cx: &mut TestAppContext) {
    let (view, _log, mut visual) = fixture(cx, true, |view| view);
    focus(&view, &mut visual);
    visual.simulate_keystrokes("escape");
    visual.simulate_keystrokes("backspace");
    visual.simulate_keystrokes("delete");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "");
    visual.simulate_input("ab");
    visual.simulate_keystrokes("up down left right");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "ab");
}

#[test]
fn selection_range_api_and_mid_character_clamping() {
    let mut editor = editor_with("a😀b");
    editor.set_selection(1, 5);
    assert_eq!(editor.selection(), 1..5);
    assert_eq!(editor.copy(), Some("😀".to_owned()));
    editor.set_selection(2, 2);
    assert_eq!(editor.selection(), 1..1);
    editor.select_to(2, false);
    assert_eq!(editor.selection(), 1..1);
    editor.set_text("");
    assert_eq!(editor.selection(), 0..0);
}

#[test]
fn replace_range_normalizes_reversed_ranges_and_set_text_respects_max() {
    let mut editor = editor_with("abcd");
    let (start, end) = (3, 1);
    assert!(editor.replace_range(start..end, "X"));
    assert_eq!(editor.text(), "aXd");
    let mut limited = TextEditor::new(false).with_max_length(2);
    limited.set_text("abcdef");
    assert_eq!(limited.text(), "ab");
}

#[test]
fn replace_and_mark_deletion_and_reversed_selection() {
    let mut editor = editor_with("abc");
    editor.set_selection(0, 1);
    assert!(editor.replace_and_mark_utf16(None, "", None));
    assert_eq!(editor.text(), "bc");
    assert_eq!(editor.marked_range(), None);
    editor.set_selection(0, 2);
    let (start, end) = (2, 0);
    assert!(editor.replace_and_mark_utf16(None, "XY", Some(start..end)));
    assert_eq!(editor.text(), "XY");
    assert_eq!(editor.selection(), 0..2);
    assert_eq!(editor.marked_range(), Some(0..2));
}

#[test]
fn empty_input_mouse_and_move_events_are_safe() {
    let mut editor = editor_with("abc");
    editor.set_selection(0, 0);
    assert!(!editor.insert(""));
    assert_eq!(editor.text(), "abc");
}

#[derive(Clone, Copy)]
struct ViewSetup {
    multiline: bool,
    placeholder: &'static str,
    aria: &'static str,
}

fn direct_view(
    cx: &mut TestAppContext,
    setup: ViewSetup,
    build: impl FnOnce(TextInputView) -> TextInputView + 'static,
) -> (gpui::Entity<TextInputView>, gpui::VisualTestContext) {
    install_theme(cx);
    let (view, visual) = cx.add_window_view(|_, cx| {
        build(TextInputView::new(
            cx,
            setup.placeholder,
            setup.aria,
            setup.multiline,
        ))
    });
    (view, visual.clone())
}

#[gpui::test]
async fn gpui_text_input_without_callbacks_and_empty_placeholder(cx: &mut TestAppContext) {
    let (view, mut visual) = direct_view(
        cx,
        ViewSetup {
            multiline: false,
            placeholder: "",
            aria: "Bare field",
        },
        |view| view,
    );
    focus(&view, &mut visual);
    visual.simulate_input("a");
    visual.simulate_keystrokes("enter");
    visual.simulate_keystrokes("ctrl-c");
    visual.simulate_keystrokes("ctrl-x");
    visual.simulate_keystrokes("ctrl-v");
    visual.simulate_input("b");
    visual.simulate_keystrokes("ctrl-z ctrl-y");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "ab");
    let handle = visual.read(|cx| gpui::Focusable::focus_handle(view.read(cx), cx));
    assert!(visual.update(|window, _| handle.is_rendered(window)));
}

#[gpui::test]
async fn gpui_text_input_without_submit_handler_accepts_enter(cx: &mut TestAppContext) {
    let (view, mut visual) = direct_view(
        cx,
        ViewSetup {
            multiline: false,
            placeholder: "Type",
            aria: "No submit",
        },
        |view| view,
    );
    focus(&view, &mut visual);
    visual.simulate_input("x");
    visual.simulate_keystrokes("enter");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "x");
}

#[gpui::test]
async fn gpui_text_input_placeholder_click_and_mouse_move(cx: &mut TestAppContext) {
    let (view, mut visual) = direct_view(
        cx,
        ViewSetup {
            multiline: false,
            placeholder: "Type",
            aria: "Empty field",
        },
        |view| view,
    );
    let bounds = visual.debug_bounds("text-input-root").expect("bounds");
    visual.simulate_mouse_move(bounds.center(), None, GpuiModifiers::default());
    visual.simulate_click(bounds.center(), GpuiModifiers::default());
    assert_eq!(visual.read(|cx| view.read(cx).editor().selection()), 0..0);
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.editor.set_disabled(true);
            view.focus(window, cx);
        });
    });
    visual.simulate_click(bounds.center(), GpuiModifiers::default());
    assert_eq!(visual.read(|cx| view.read(cx).text()), "");
}

#[gpui::test]
async fn gpui_text_input_multiline_selection_paints_across_newlines(cx: &mut TestAppContext) {
    let (view, mut visual) = direct_view(
        cx,
        ViewSetup {
            multiline: true,
            placeholder: "Type",
            aria: "Multi",
        },
        |view| view,
    );
    visual.update(|_, cx| {
        view.update(cx, |view, cx| view.set_text("ab\ncd", cx));
    });
    focus(&view, &mut visual);
    visual.simulate_keystrokes("ctrl-a");
    let bounds = visual.debug_bounds("text-input-root").expect("bounds");
    visual.update(|_, cx| {
        view.update(cx, |view, _| view.editor.set_selection(2, 3));
    });
    visual.update(|window, _| window.refresh());
    let element = super::render_text_element::TextInputElement {
        input: view.clone(),
    };
    use gpui::Element;
    assert!(element.id().is_none());
    assert!(element.source_location().is_none());
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.unmark_text(window, cx);
            view.set_selected_text_range(0..5, window, cx);
        });
    });
    assert!(!visual.read(|cx| view.read(cx).editor().selection().is_empty()));
    assert!(f32::from(bounds.size.width) > 0.0);
}

#[gpui::test]
async fn gpui_text_input_ime_requests_mark_and_deletion(cx: &mut TestAppContext) {
    let (view, mut visual) = direct_view(
        cx,
        ViewSetup {
            multiline: false,
            placeholder: "Type",
            aria: "IME",
        },
        |view| view,
    );
    focus(&view, &mut visual);
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.replace_and_mark_text_in_range(None, "あ", Some(0..1), window, cx);
            assert_eq!(
                view.marked_text_range(window, cx),
                Some(
                    view.editor()
                        .range_to_utf16(&view.editor().marked_range().expect("marked"))
                )
            );
            view.replace_and_mark_text_in_range(None, "", None, window, cx);
        });
    });
}

#[gpui::test]
async fn gpui_text_input_ime_requests_mismatch_and_disabled_selection(cx: &mut TestAppContext) {
    let (view, mut visual) = direct_view(
        cx,
        ViewSetup {
            multiline: false,
            placeholder: "Type",
            aria: "IME",
        },
        |view| view,
    );
    focus(&view, &mut visual);
    let bounds = visual.debug_bounds("text-input-root").expect("bounds");
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.set_text("changed", cx);
            if let Some(cache) = view.last_layout.as_mut() {
                cache.text = gpui::SharedString::from("stale");
                cache.placeholder = false;
            }
            assert!(
                view.character_index_for_point(bounds.origin, window, cx)
                    .is_none()
            );
        });
    });
    let (disabled_view, mut disabled_visual) = direct_view(
        cx,
        ViewSetup {
            multiline: false,
            placeholder: "Type",
            aria: "Disabled",
        },
        |view| view.disabled(true),
    );
    focus(&disabled_view, &mut disabled_visual);
    disabled_visual.update(|window, cx| {
        disabled_view.update(cx, |view, cx| {
            view.set_selected_text_range(0..1, window, cx);
            assert_eq!(view.editor().selection(), 0..0);
        });
    });
}

fn draw_text(visual: &mut gpui::VisualTestContext) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
}

struct EscapeDialogView {
    dialog: gpui::Entity<crate::apply_theme::Dialog>,
    field: gpui::Entity<TextInputView>,
}

impl gpui::Render for EscapeDialogView {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        gpui::div()
            .id("escape-dialog-root")
            .size_full()
            .child(self.dialog.clone())
    }
}

fn escape_dialog_fixture(
    cx: &mut TestAppContext,
) -> (
    gpui::Entity<EscapeDialogView>,
    gpui::Entity<TextInputView>,
    Rc<RefCell<usize>>,
    gpui::VisualTestContext,
) {
    install_theme(cx);
    let closed = Rc::new(RefCell::new(0usize));
    let closed_for_dialog = Rc::clone(&closed);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let field = cx.new(|cx| TextInputView::new(cx, "Text", "Comment", false));
        let content_field = field.clone();
        let dialog = cx.new(|cx| {
            crate::apply_theme::Dialog::new(cx, "escape-dialog", "Edit")
                .on_close(move |_, _| *closed_for_dialog.borrow_mut() += 1)
                .content(move |_, _| content_field.clone().into_any_element())
        });
        EscapeDialogView { dialog, field }
    });
    let visual = visual.clone();
    let field = visual.read(|cx| view.read(cx).field.clone());
    (view, field, closed, visual)
}

fn focus_dialog_field(view: &gpui::Entity<EscapeDialogView>, visual: &mut gpui::VisualTestContext) {
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.field.update(cx, |field, cx| field.focus(window, cx));
        });
    });
}

#[gpui::test]
async fn gpui_text_input_escape_propagates_to_dialog(cx: &mut TestAppContext) {
    let (view, _field, closed, mut visual) = escape_dialog_fixture(cx);
    focus_dialog_field(&view, &mut visual);
    visual.simulate_keystrokes("escape");
    assert_eq!(*closed.borrow(), 1);
}

#[gpui::test]
async fn gpui_text_input_escape_cancels_ime_composition_before_dialog(cx: &mut TestAppContext) {
    let (view, field, closed, mut visual) = escape_dialog_fixture(cx);
    focus_dialog_field(&view, &mut visual);
    visual.update(|window, cx| {
        field.update(cx, |field, cx| {
            field.replace_and_mark_text_in_range(None, "あ", None, window, cx);
        });
    });
    assert!(visual.read(|cx| field.read(cx).editor().marked_range().is_some()));
    visual.simulate_keystrokes("escape");
    assert_eq!(*closed.borrow(), 0);
    assert!(visual.read(|cx| field.read(cx).editor().marked_range().is_none()));
}

#[gpui::test]
async fn gpui_text_input_setters_update_placeholder_validation_and_disabled(
    cx: &mut TestAppContext,
) {
    let (view, log, mut visual) = fixture(cx, false, |view| view);
    visual.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.set_placeholder("Neuer Platzhalter", cx);
            view.set_validation(Some("Required".into()), cx);
            view.set_disabled(true, cx);
        });
    });
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    let tree = visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    assert!(tree.contains("Neuer Platzhalter"), "{tree}");
    assert!(tree.contains("Required"), "{tree}");
    focus(&view, &mut visual);
    visual.simulate_input("x");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "");
    visual.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.set_disabled(false, cx);
            view.set_validation(None, cx);
        });
    });
    visual.simulate_input("x");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "x");
    assert_eq!(log.borrow().changes.last().map(String::as_str), Some("x"));
}

fn set_platform(cx: &mut TestAppContext, os: gpui::OperatingSystem) {
    cx.set_platform_info(gpui::PlatformInfo {
        os,
        target: gpui::PlatformTarget::Native,
    });
}

#[gpui::test]
async fn gpui_text_input_mac_shortcuts_use_cmd_for_lines_and_alt_for_words(
    cx: &mut TestAppContext,
) {
    cx.set_platform_info(gpui::PlatformInfo {
        os: gpui::OperatingSystem::Mac,
        target: gpui::PlatformTarget::Native,
    });
    let (view, _log, mut visual) = fixture(cx, true, |view| view);
    focus(&view, &mut visual);
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.set_text("hello world\nsecond", cx);
            view.set_selected_text_range(11..11, window, cx);
        });
    });
    visual.simulate_keystrokes("cmd-left");
    assert_eq!(visual.read(|cx| view.read(cx).editor().cursor()), 0);
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.set_selected_text_range(11..11, window, cx)
        });
    });
    visual.simulate_keystrokes("cmd-right");
    assert_eq!(visual.read(|cx| view.read(cx).editor().cursor()), 11);
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.set_selected_text_range(11..11, window, cx)
        });
    });
    visual.simulate_keystrokes("alt-left");
    assert_eq!(visual.read(|cx| view.read(cx).editor().cursor()), 6);
}

#[gpui::test]
async fn gpui_text_input_windows_linux_shortcuts_use_ctrl_for_words(cx: &mut TestAppContext) {
    let (view, _log, mut visual) = fixture(cx, true, |view| view);
    set_platform(cx, gpui::OperatingSystem::Linux);
    focus(&view, &mut visual);
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.set_text("hello world\nsecond", cx);
            view.set_selected_text_range(11..11, window, cx);
        });
    });
    visual.simulate_keystrokes("ctrl-left");
    assert_eq!(visual.read(|cx| view.read(cx).editor().cursor()), 6);
    visual.simulate_keystrokes("alt-left");
    assert_eq!(visual.read(|cx| view.read(cx).editor().cursor()), 5);
    visual.simulate_keystrokes("ctrl-right");
    assert_eq!(visual.read(|cx| view.read(cx).editor().cursor()), 11);
}

#[gpui::test]
async fn gpui_text_input_multiline_submits_on_shift_and_ctrl_enter(cx: &mut TestAppContext) {
    let (view, log, mut visual) = fixture(cx, true, |view| view);
    focus(&view, &mut visual);
    visual.simulate_input("line");
    visual.simulate_keystrokes("shift-enter");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "line");
    visual.simulate_keystrokes("ctrl-enter");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "line");
    assert_eq!(log.borrow().submits, vec!["line", "line"]);
    visual.simulate_keystrokes("enter");
    assert_eq!(visual.read(|cx| view.read(cx).text()), "line\n");
}

#[gpui::test]
async fn gpui_text_input_long_single_line_scrolls_to_keep_caret_visible(cx: &mut TestAppContext) {
    install_theme(cx);
    struct NarrowInput {
        field: gpui::Entity<TextInputView>,
    }
    impl gpui::Render for NarrowInput {
        fn render(
            &mut self,
            _window: &mut gpui::Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            gpui::div()
                .id("narrow-root")
                .w(gpui::px(180.0))
                .child(self.field.clone())
        }
    }
    let (view, visual) = cx.add_window_view(|_, cx| NarrowInput {
        field: cx.new(|cx| TextInputView::new(cx, "Type", "Long", false)),
    });
    let field = visual.read(|cx| view.read(cx).field.clone());
    visual.update(|window, cx| {
        field.update(cx, |field, cx| field.focus(window, cx));
    });
    visual.simulate_input(&"a".repeat(80));
    draw_text(visual);
    assert!(visual.read(|cx| field.read(cx).scroll_x) > 0.0);
    visual.simulate_keystrokes("home");
    draw_text(visual);
    assert_eq!(visual.read(|cx| field.read(cx).scroll_x), 0.0);
    visual.simulate_keystrokes("end");
    draw_text(visual);
    assert!(visual.read(|cx| field.read(cx).scroll_x) > 0.0);
}

#[gpui::test]
async fn an_empty_field_shows_that_it_has_the_keyboard(cx: &mut TestAppContext) {
    let (view, _log, mut visual) = fixture(cx, false, |view| view);
    let ring = Theme::default().palette.focus_ring;
    let painted = |visual: &mut gpui::VisualTestContext| {
        visual.update(|window, _| window.refresh());
        visual.run_until_parked();
        let scale = visual.update(|window, _| window.scale_factor());
        let quads = visual.update(|window, _| window.painted_quads());
        let ringed = quads.iter().any(|quad| quad.border_color == ring.into());
        let caret = quads
            .iter()
            .any(|quad| quad.bounds.size.width.as_f32() == 1.0 * scale);
        (ringed, caret)
    };
    visual.update(|window, cx| window.blur(cx));
    assert_eq!(painted(&mut visual), (false, false));
    focus(&view, &mut visual);
    assert_eq!(painted(&mut visual), (true, true));
}

impl TextEditor {
    pub(crate) fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl TextEditor {}
