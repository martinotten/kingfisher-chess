//! The start tab: new game, open file, recent files and the auto-save switch.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    App, Context, IntoElement, Render, Role, SharedString, Stateful, Window, div, prelude::*, px,
};

use crate::apply_theme::{Button, ButtonKind, Checkbox, Icon, ListRow, Theme};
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
    /// Open the opening practice tab.
    PracticeOpenings,
    /// Open an empty new game.
    NewGame,
    /// Set up a position and start a game from it.
    SetUpPosition,
    /// Take a game from a pasted text or link.
    PasteGame,
    /// Ask the file dialog for PGN files.
    OpenFile,
    /// Open a recent file.
    OpenRecent(PathBuf),
    /// Change the auto-save setting.
    ToggleAutoSave(bool),
}

/// A way to begin, with its button id and name.
struct StartAction {
    id: &'static str,
    title: fn(Language) -> &'static str,
    event: StartEvent,
}

/// What most people come for, shown large with its picture from the left bar.
static ACTIVITIES: [(Icon, StartAction); 3] = [
    (
        Icon::Play,
        StartAction {
            id: "start-play-engine",
            title: |language| tr!(language, "start.play_engine"),
            event: StartEvent::PlayEngine,
        },
    ),
    (
        Icon::Puzzles,
        StartAction {
            id: "start-puzzles",
            title: |language| tr!(language, "start.puzzles"),
            event: StartEvent::SolvePuzzles,
        },
    ),
    (
        Icon::Openings,
        StartAction {
            id: "start-practice",
            title: |language| tr!(language, "start.practice"),
            event: StartEvent::PracticeOpenings,
        },
    ),
];

/// The ways to a game on the board, in their order.
static GAMES: [StartAction; 4] = [
    StartAction {
        id: "start-new-game",
        title: |language| tr!(language, "start.new_game"),
        event: StartEvent::NewGame,
    },
    StartAction {
        id: "start-set-up-position",
        title: |language| tr!(language, "start.set_up_position"),
        event: StartEvent::SetUpPosition,
    },
    StartAction {
        id: "start-open-file",
        title: |language| tr!(language, "start.open_file"),
        event: StartEvent::OpenFile,
    },
    StartAction {
        id: "start-paste-game",
        title: |language| tr!(language, "start.paste_game"),
        event: StartEvent::PasteGame,
    },
];

/// The common width of everything on the page.
const PAGE_WIDTH: f32 = 640.0;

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

    /// The file name and where it lies, as many files share a long path.
    fn recent_label(language: Language, recent: &StartRecent) -> (String, String) {
        let path = recent.path.as_path();
        let name = path.file_name().unwrap_or(path.as_os_str());
        let name = name.to_string_lossy().into_owned();
        let folder = path.parent().unwrap_or(path).to_string_lossy().into_owned();
        if recent.available {
            return (name, folder);
        }
        let marker = tr!(language, "start.recent.missing");
        let name = tr_args!(language, "start.recent.label", "name" => name, "state" => marker);
        (name, folder)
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
            let (name, folder) = Self::recent_label(language, recent);
            let row = ListRow::new(
                SharedString::from(format!("start-recent-{index}")),
                name,
                false,
            )
            .detail(folder)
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
    fn action_button(
        action: &'static StartAction,
        language: Language,
        cx: &Context<Self>,
    ) -> Button {
        // Playing is what most people come for.
        let kind = match action.event {
            StartEvent::PlayEngine => ButtonKind::Primary,
            _ => ButtonKind::Secondary,
        };
        Button::new(action.id, (action.title)(language), kind)
            .on_click(cx.listener(|view, _, _, cx| view.emit(action.event.clone(), cx)))
    }

    fn render_actions(language: Language, cx: &Context<Self>) -> Stateful<gpui::Div> {
        let activities = ACTIVITIES.iter().map(|(icon, action)| {
            let button = Self::action_button(action, language, cx).picture(*icon);
            button.render(cx).h(px(48.0)).flex_grow(1.0)
        });
        let games = GAMES.iter().map(|action| {
            Self::action_button(action, language, cx)
                .render(cx)
                .flex_grow(1.0)
        });
        let row = || div().flex().flex_wrap().gap(px(8.0));
        div()
            .id("start-actions")
            .flex()
            .flex_col()
            .gap(px(8.0))
            .w(px(PAGE_WIDTH))
            .max_w_full()
            .child(row().children(activities))
            .child(row().children(games))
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
            .w(px(PAGE_WIDTH))
            .max_w_full()
            .child(recent)
            .child(auto_save)
    }
}

impl Render for StartPageView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let actions = Self::render_actions(language, cx);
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
            .child(actions)
            .child(settings)
    }
}
