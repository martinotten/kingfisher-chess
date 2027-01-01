//! The virtualised, filterable chooser for files with several games.

mod render_chooser;

use std::collections::HashSet;
use std::rc::Rc;

use gpui::{
    App, AppContext as _, ClickEvent, Context, Entity, FocusHandle, Focusable, KeyDownEvent,
    ListAlignment, ListState, Window, px,
};

use crate::apply_theme::{Theme, move_focus_inside};
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

/// Height of one chooser row in pixels.
pub(super) const ROW_HEIGHT: f32 = 32.0;

/// One row in the game chooser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChooserRow {
    /// Main label, usually the game's players.
    pub label: String,
    /// Tournament or event name, empty when unknown.
    pub event: String,
    /// The known part of the date, empty when unknown.
    pub date: String,
    /// Result token, empty while the game has none.
    pub result: String,
    /// File name shown as the group heading.
    pub file_name: String,
    /// Full path shown as the heading tooltip.
    pub file_path: String,
}

impl ChooserRow {
    fn searchable(&self) -> String {
        format!(
            "{} {} {} {} {} {}",
            self.label, self.event, self.date, self.result, self.file_name, self.file_path
        )
        .to_lowercase()
    }
}

/// Something the user did in the chooser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChooserEvent {
    /// Open the rows at these original row indices.
    Choose(Vec<usize>),
    /// Close the chooser without choosing.
    Cancel,
}

type EventHandler = Rc<dyn Fn(ChooserEvent, &mut App)>;

/// A virtualised list of games to choose from.
pub struct GameChooserView {
    rows: Vec<ChooserRow>,
    visible: Vec<usize>,
    query: String,
    filter: Entity<TextInputView>,
    list_state: ListState,
    cursor: usize,
    selected: HashSet<usize>,
    anchor: Option<usize>,
    hovered: Option<String>,
    focus_handle: FocusHandle,
    handler: Option<EventHandler>,
}

impl GameChooserView {
    /// Creates a chooser over `rows`.
    pub fn new(rows: Vec<ChooserRow>, cx: &mut Context<Self>) -> Self {
        let visible: Vec<usize> = (0..rows.len()).collect();
        let list_state = ListState::new(visible.len(), ListAlignment::Top, px(ROW_HEIGHT));
        let language = Language::current(cx);
        let placeholder = tr!(language, "choose.filter.placeholder");
        let filter_label = tr!(language, "choose.filter.label");
        let weak = cx.weak_entity();
        let submit_weak = weak.clone();
        let filter = cx.new(move |cx| {
            let input = TextInputView::new(cx, placeholder, filter_label, false);
            input
                .on_change(move |text, cx| {
                    drop(weak.update(cx, |view, cx| view.set_filter(&text, cx)));
                })
                .on_submit(move |_, _, cx| {
                    drop(submit_weak.update(cx, |view, cx| view.open_selected(cx)));
                })
        });
        Self {
            rows,
            visible,
            query: String::new(),
            filter,
            list_state,
            cursor: 0,
            selected: HashSet::new(),
            anchor: None,
            hovered: None,
            focus_handle: cx.focus_handle().tab_stop(true),
            handler: None,
        }
    }

    /// Sets the callback receiving user actions.
    pub fn set_event_handler(&mut self, handler: impl Fn(ChooserEvent, &mut App) + 'static) {
        self.handler = Some(Rc::new(handler));
    }

    /// Number of matching game rows.
    pub fn row_count(&self) -> usize {
        self.visible.len()
    }

    /// Focuses the chooser list for keyboard use.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    fn emit(&self, event: ChooserEvent, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(event, cx);
        }
    }

    fn set_filter(&mut self, query: &str, cx: &mut Context<Self>) {
        self.query = query.to_lowercase();
        let filter = self.query.clone();
        self.visible = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| filter.is_empty() || row.searchable().contains(&filter))
            .map(|(index, _)| index)
            .collect();
        self.cursor = 0;
        self.selected.clear();
        self.anchor = None;
        self.list_state.reset(self.visible.len());
        cx.notify();
    }

    fn open_selected(&self, cx: &mut App) {
        let mut chosen: Vec<usize> = self
            .visible
            .iter()
            .copied()
            .filter(|index| self.selected.contains(index))
            .collect();
        if chosen.is_empty()
            && let Some(index) = self.visible.get(self.cursor).copied()
        {
            chosen.push(index);
        }
        if !chosen.is_empty() {
            self.emit(ChooserEvent::Choose(chosen), cx);
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => {
                window.prevent_default();
                cx.stop_propagation();
                self.emit(ChooserEvent::Cancel, cx);
            }
            "enter" => {
                window.prevent_default();
                cx.stop_propagation();
                self.open_selected(cx);
            }
            "up" => {
                window.prevent_default();
                cx.stop_propagation();
                self.move_cursor(-1, cx);
            }
            "down" => {
                window.prevent_default();
                cx.stop_propagation();
                self.move_cursor(1, cx);
            }
            "home" => {
                window.prevent_default();
                cx.stop_propagation();
                self.set_cursor(0, cx);
            }
            "end" => {
                window.prevent_default();
                cx.stop_propagation();
                if let Some(last) = self.visible.len().checked_sub(1) {
                    self.set_cursor(last, cx);
                }
            }
            _ => move_focus_inside(&self.focus_handle, event, window, cx),
        }
    }

    fn move_cursor(&mut self, offset: isize, cx: &mut Context<Self>) {
        if self.visible.is_empty() {
            return;
        }
        let next = (self.cursor as isize + offset)
            .clamp(0, self.visible.len().saturating_sub(1) as isize) as usize;
        self.set_cursor(next, cx);
    }

    fn set_cursor(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.visible.len() {
            self.cursor = index;
            crate::navigate_rows::reveal_row(
                &self.list_state,
                index,
                px(Theme::current(cx).grow(ROW_HEIGHT)),
            );
            cx.notify();
        }
    }

    fn click_row(&mut self, index: usize, event: &ClickEvent, cx: &mut Context<Self>) {
        let Some(position) = self.visible.iter().position(|row| *row == index) else {
            return;
        };
        self.cursor = position;
        let modifiers = event.modifiers();
        if modifiers.shift {
            self.select_shift_range(position, index);
        } else if modifiers.secondary(cx) {
            if !self.selected.insert(index) {
                self.selected.remove(&index);
            }
            self.anchor = Some(index);
        } else {
            self.selected = HashSet::from([index]);
            self.anchor = Some(index);
        }
        cx.notify();
    }

    fn select_shift_range(&mut self, position: usize, index: usize) {
        let Some(anchor_pos) = self
            .anchor
            .and_then(|anchor| self.visible.iter().position(|row| *row == anchor))
        else {
            self.selected = HashSet::from([index]);
            self.anchor = Some(index);
            return;
        };
        let (start, end) = if anchor_pos <= position {
            (anchor_pos, position)
        } else {
            (position, anchor_pos)
        };
        self.selected = self
            .visible
            .iter()
            .skip(start)
            .take(end.saturating_sub(start).saturating_add(1))
            .copied()
            .collect();
    }
}

impl Focusable for GameChooserView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::{Arc, Mutex};

    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    use super::*;
    use crate::apply_theme::{Theme, ThemeSettings, apply_theme};

    fn draw(visual: &mut VisualTestContext) {
        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.refresh();
        });
        visual.run_until_parked();
    }

    fn rows() -> Vec<ChooserRow> {
        (0..4)
            .map(|index| ChooserRow {
                label: format!("Player {index}"),
                event: format!("Event {index}"),
                date: format!("202{index}.01.01"),
                result: if index == 2 { "0-1" } else { "1-0" }.to_owned(),
                file_name: if index < 2 { "a.pgn" } else { "b.pgn" }.to_owned(),
                file_path: if index < 2 {
                    "/games/a.pgn"
                } else {
                    "/games/b.pgn"
                }
                .to_owned(),
            })
            .collect()
    }

    fn open_chooser(
        cx: &mut TestAppContext,
    ) -> (
        Entity<GameChooserView>,
        &mut VisualTestContext,
        Arc<Mutex<Vec<ChooserEvent>>>,
    ) {
        cx.update(|cx| {
            apply_theme(cx, ThemeSettings::default(), false);
            Language::English.apply(cx);
        });
        let events = Arc::new(Mutex::new(Vec::<ChooserEvent>::new()));
        let handler_events = Arc::clone(&events);
        let (view, visual) = cx.add_window_view(|_, cx| {
            let mut view = GameChooserView::new(rows(), cx);
            view.set_event_handler(move |event, _| {
                handler_events.lock().expect("events").push(event);
            });
            view
        });
        visual.simulate_accessibility_activation();
        draw(visual);
        visual.update(|window, cx| {
            view.update(cx, |view, cx| view.focus(window, cx));
            window.refresh();
        });
        visual.run_until_parked();
        (view, visual, events)
    }

    #[gpui::test]
    async fn chooser_keys_filter_submit_and_missing_rows(cx: &mut TestAppContext) {
        let (view, visual, events) = open_chooser(cx);
        assert_eq!(view.read_with(visual, |view, _| view.row_count()), 4);
        visual.simulate_keystrokes("down end up home");
        visual.simulate_keystrokes("enter");
        assert_eq!(
            events.lock().expect("events").last(),
            Some(&ChooserEvent::Choose(vec![0]))
        );
        view.update(visual, |view, _cx| {
            view.selected = HashSet::from([2]);
            view.anchor = Some(2);
        });
        visual.simulate_keystrokes("enter");
        assert_eq!(
            events.lock().expect("events").last(),
            Some(&ChooserEvent::Choose(vec![2]))
        );
        visual.simulate_keystrokes("escape");
        assert_eq!(
            events.lock().expect("events").last(),
            Some(&ChooserEvent::Cancel)
        );
        // Empty filter leaves no cursor target and no selection to open.
        view.update(visual, |view, cx| {
            view.set_filter("missing", cx);
            assert_eq!(view.row_count(), 0);
            view.move_cursor(1, cx);
            view.set_cursor(9, cx);
            view.open_selected(cx);
        });
        visual.simulate_keystrokes("home end down up enter");
        assert_eq!(
            events.lock().expect("events").last(),
            Some(&ChooserEvent::Cancel)
        );
    }

    #[gpui::test]
    async fn the_list_has_room_for_more_than_the_first_games(cx: &mut TestAppContext) {
        let (_view, visual, _events) = open_chooser(cx);
        draw(visual);
        let list = visual.debug_bounds("chooser-list").expect("list");
        assert_eq!(list.size.height, px(280.0));
        assert!(visual.debug_bounds("chooser-row-3").is_some());
    }

    #[gpui::test]
    async fn chooser_filter_field_submits_the_typed_match(cx: &mut TestAppContext) {
        let (view, visual, events) = open_chooser(cx);
        view.update(visual, |view, cx| view.set_filter("", cx));
        visual.update(|window, _| window.refresh());
        visual.run_until_parked();
        let input = visual
            .debug_bounds("text-input-root")
            .expect("filter input");
        visual.simulate_click(input.center(), Modifiers::none());
        visual.simulate_input("Player 1");
        visual.simulate_keystrokes("enter");
        assert_eq!(
            events.lock().expect("events").last(),
            Some(&ChooserEvent::Choose(vec![1]))
        );
    }

    #[gpui::test]
    async fn chooser_clicks_toggle_range_and_skip_missing_rows(cx: &mut TestAppContext) {
        let (view, visual, _events) = open_chooser(cx);
        let click = |visual: &mut VisualTestContext, index: usize, modifiers: Modifiers| {
            let id = match index {
                0 => "chooser-row-0",
                2 => "chooser-row-2",
                _ => panic!("unexpected row"),
            };
            let bounds = visual.debug_bounds(id).expect("row bounds");
            visual.simulate_click(bounds.center(), modifiers);
        };
        click(visual, 0, Modifiers::none());
        assert!(view.read_with(visual, |view, _| view.selected.contains(&0)));
        let control = Modifiers {
            control: true,
            ..Modifiers::none()
        };
        click(visual, 0, control);
        assert!(view.read_with(visual, |view, _| !view.selected.contains(&0)));
        click(visual, 0, control);
        assert!(view.read_with(visual, |view, _| view.selected.contains(&0)));
        view.update(visual, |view, _| {
            view.selected.clear();
            view.anchor = None;
        });
        let shift = Modifiers {
            shift: true,
            ..Modifiers::none()
        };
        click(visual, 0, shift);
        assert!(view.read_with(visual, |view, _| view.selected.contains(&0)));
        click(visual, 2, shift);
        assert_eq!(
            view.read_with(visual, |view, _| view.selected.clone()),
            HashSet::from([0, 1, 2])
        );
        view.update(visual, |view, cx| {
            view.click_row(99, &ClickEvent::default(), cx);
            let _ = view.render_row(99, Theme::default(), cx);
            view.visible.push(99);
            let _ = view.render_row(view.visible.len() - 1, Theme::default(), cx);
            view.visible.pop();
        });
    }
}
