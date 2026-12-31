//! The start tab: new game, open file, recent files and the auto-save switch.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    App, Context, IntoElement, Render, Role, SharedString, Stateful, Window, div, prelude::*, px,
};

use crate::apply_theme::{Button, ButtonKind, Checkbox, ListRow, Theme};
use crate::translate_text::{Language, tr, tr_args};

/// One recent file shown on the start page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartRecent {
    /// Path of the recent file.
    pub path: PathBuf,
    /// Whether the file currently exists.
    pub available: bool,
}

/// The visible state of the start page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartState {
    /// Recent files, most recent first.
    pub recent: Vec<StartRecent>,
    /// Whether edits are saved automatically.
    pub auto_save: bool,
}

/// Something the user asked for on the start page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartEvent {
    /// Open the play engine setup.
    PlayEngine,
    /// Open the puzzle solving tab.
    SolvePuzzles,
    /// Open an empty new game.
    NewGame,
    /// Ask the file dialog for PGN files.
    OpenFile,
    /// Open a recent file.
    OpenRecent(PathBuf),
    /// Change the auto-save setting.
    ToggleAutoSave(bool),
}

type EventHandler = Rc<dyn Fn(StartEvent, &mut App)>;

/// The start tab view.
pub struct StartPageView {
    state: StartState,
    handler: Option<EventHandler>,
}

impl StartPageView {
    /// Creates an empty start page.
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self {
            state: StartState::default(),
            handler: None,
        }
    }

    /// Sets the callback receiving user actions.
    pub fn set_event_handler(&mut self, handler: impl Fn(StartEvent, &mut App) + 'static) {
        self.handler = Some(Rc::new(handler));
    }

    /// Replaces the visible state.
    pub fn set_state(&mut self, state: StartState, cx: &mut Context<Self>) {
        self.state = state;
        cx.notify();
    }

    fn emit(&self, event: StartEvent, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(event, cx);
        }
    }

    fn recent_label(language: Language, recent: &StartRecent) -> String {
        let text = recent.path.to_string_lossy().into_owned();
        if recent.available {
            text
        } else {
            let marker = tr!(language, "start.recent.missing");
            tr_args!(language, "start.recent.label", "name" => text, "state" => marker)
        }
    }

    fn render_recent(&self, language: Language, theme: Theme, cx: &mut Context<Self>) -> gpui::Div {
        let heading = tr!(language, "start.recent.title");
        let mut list = div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .id("start-recent-heading")
                    .role(Role::Heading)
                    .aria_level(3)
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(heading),
            );
        if self.state.recent.is_empty() {
            let empty = tr!(language, "start.recent.empty");
            return list.child(
                div()
                    .id("start-recent-empty")
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(empty),
            );
        }
        for (index, recent) in self.state.recent.iter().enumerate() {
            let path = recent.path.clone();
            let row = ListRow::new(
                SharedString::from(format!("start-recent-{index}")),
                Self::recent_label(language, recent),
                false,
            )
            .on_click(cx.listener(move |view, _, _, cx| {
                view.emit(StartEvent::OpenRecent(path.clone()), cx);
            }))
            .render(cx);
            list = list.child(row);
        }
        list
    }
}

impl StartPageView {
    fn render_actions(&self, language: Language, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let play = Button::new(
            "start-play-engine",
            tr!(language, "start.play_engine"),
            ButtonKind::Primary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.emit(StartEvent::PlayEngine, cx)))
        .render(cx);
        let puzzles = Button::new(
            "start-puzzles",
            tr!(language, "start.puzzles"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.emit(StartEvent::SolvePuzzles, cx)))
        .render(cx);
        let new_game = Button::new(
            "start-new-game",
            tr!(language, "start.new_game"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.emit(StartEvent::NewGame, cx)))
        .render(cx);
        let open_file = Button::new(
            "start-open-file",
            tr!(language, "start.open_file"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.emit(StartEvent::OpenFile, cx)))
        .render(cx);
        div()
            .id("start-actions")
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(play)
            .child(puzzles)
            .child(new_game)
            .child(open_file)
    }

    fn render_settings(
        &self,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let weak = cx.weak_entity();
        let auto_save = Checkbox::new(
            "start-auto-save",
            tr!(language, "start.auto_save"),
            self.state.auto_save,
        )
        .on_toggle(move |next, _, app| {
            drop(weak.update(app, |view, cx| {
                view.emit(StartEvent::ToggleAutoSave(next), cx);
            }));
        })
        .render(cx);
        let recent = self.render_recent(language, theme, cx);
        div()
            .id("start-settings")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .w(px(520.0))
            .max_w_full()
            .child(auto_save)
            .child(recent)
    }
}

impl Render for StartPageView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let actions = self.render_actions(language, cx);
        let settings = self.render_settings(language, theme, cx);
        div()
            .id("start-page")
            .debug_selector(|| "start-page".to_owned())
            .role(Role::Group)
            .aria_label(tr!(language, "start.title"))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(theme.spacing.lg))
            .size_full()
            .p(px(theme.spacing.xl))
            .bg(theme.palette.background)
            .child(
                div()
                    .text_size(px(theme.text.xl))
                    .text_color(theme.palette.text)
                    .child(tr!(language, "start.title")),
            )
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "start.description")),
            )
            .child(actions)
            .child(settings)
    }
}
