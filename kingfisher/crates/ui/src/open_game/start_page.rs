//! The start tab: new game, open file, recent files and the auto-save switch.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    App, Context, Entity, IntoElement, Render, Role, SharedString, Stateful, WeakEntity, Window,
    div, prelude::*, px,
};

use shakmaty::{Chess, Move};

use crate::apply_theme::{Button, ButtonKind, Checkbox, Icon, ListRow, Theme};
use crate::enter_move::{BoardState, EnterMoveView, Intent};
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
    /// Begin a new game with this move.
    PlayMove(Move),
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

/// The common width of the ways to begin and the recent files.
const PAGE_WIDTH: f32 = 520.0;

/// The side of the board beside it. In a narrow window it moves below.
const BOARD_SIDE: f32 = 416.0;

type EventHandler = Rc<dyn Fn(StartEvent, &mut App)>;

/// The start tab view.
pub struct StartPageView {
    state: StartState,
    handler: Option<EventHandler>,
    board: Entity<EnterMoveView>,
}

fn begin_with(page: &WeakEntity<StartPageView>, intent: &Intent, app: &mut App) {
    let Intent::Move(played) = *intent else {
        return;
    };
    drop(page.update(app, |view, cx| view.emit(StartEvent::PlayMove(played), cx)));
}

impl StartPageView {
    /// Creates an empty start page.
    pub fn new(cx: &mut Context<Self>) -> Self {
        let weak = cx.weak_entity();
        let board = cx.new(|cx| {
            let mut board = EnterMoveView::new(cx, &Chess::default())
                .on_intent(move |intent, _, app| begin_with(&weak, intent, app));
            let mut state = BoardState::new(&Chess::default());
            state.side = BOARD_SIDE;
            board.set_state(state, cx);
            board
        });
        Self {
            state: StartState::default(),
            handler: None,
            board,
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

    /// Playing over the whole width, everything else in two columns: names of any
    /// length keep the same order.
    fn render_actions(language: Language, cx: &Context<Self>) -> Stateful<gpui::Div> {
        let mut activities = ACTIVITIES.iter().map(|(icon, action)| {
            let button = Self::action_button(action, language, cx).picture(*icon);
            button.render(cx).h(px(48.0)).w_full()
        });
        let games = GAMES.iter().map(|action| {
            Self::action_button(action, language, cx)
                .render(cx)
                .w_full()
        });
        let play = activities.next();
        let columns = || div().grid().grid_cols(2).gap(px(8.0));
        div()
            .id("start-actions")
            .flex()
            .flex_col()
            .gap(px(8.0))
            .w_full()
            .children(play)
            .child(columns().children(activities))
            .child(columns().children(games))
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

impl StartPageView {
    fn render_board(&self, language: Language, theme: Theme) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(theme.spacing.sm))
            .child(self.board.clone())
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "start.board_hint")),
            )
    }

    fn render_choices(
        &self,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let title = div()
            .text_size(px(theme.text.display))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child(tr!(language, "start.title"));
        div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.lg))
            .w(px(PAGE_WIDTH))
            .max_w_full()
            .child(title)
            .child(Self::render_actions(language, cx))
            .child(self.render_settings(language, theme, cx))
    }
}

impl Render for StartPageView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let content = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap(px(theme.spacing.xl * 2.0))
            .min_h_full()
            .p(px(theme.spacing.xl))
            .child(self.render_choices(language, theme, cx))
            .child(self.render_board(language, theme));
        div()
            .id("start-page")
            .debug_selector(|| "start-page".to_owned())
            .role(Role::Group)
            .aria_label(tr!(language, "start.title"))
            .size_full()
            .overflow_y_scroll()
            .bg(theme.palette.background)
            .text_color(theme.palette.text)
            .child(content)
    }
}
