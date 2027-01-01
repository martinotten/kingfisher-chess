//! The dialog that asks for the database a game is saved into.

mod translate_errors;

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable, IntoElement,
    KeyDownEvent, Render, Role, SharedString, Window, div, prelude::*, px,
};

pub(crate) use self::translate_errors::error_problem;
use crate::apply_theme::{Button, ButtonKind, Dialog, ListRow, Theme};
use crate::translate_text::{Language, Words, tr, tr_plural};

/// Height at which many databases start to scroll.
const LIST_HEIGHT: f32 = 320.0;

/// A database that can take the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseChoice {
    /// Path of the database file.
    pub path: PathBuf,
    /// What the database is called.
    pub title: String,
    /// Number of its games, once it is known.
    pub games: Option<u64>,
}

/// What goes into the chosen database.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inserted {
    /// The game of a tab.
    Game,
    /// Everything a search found.
    FoundGames,
}

impl Inserted {
    fn title(self, language: Language) -> &'static str {
        match self {
            Self::Game => tr!(language, "insert.title"),
            Self::FoundGames => tr!(language, "insert.found.title"),
        }
    }

    fn description(self, language: Language) -> &'static str {
        match self {
            Self::Game => tr!(language, "insert.description"),
            Self::FoundGames => tr!(language, "insert.found.description"),
        }
    }

    fn no_database(self, language: Language) -> &'static str {
        match self {
            Self::Game => tr!(language, "insert.none"),
            Self::FoundGames => tr!(language, "insert.found.none"),
        }
    }
}

/// What the user did in the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InsertEvent {
    /// Put it into this database.
    Save(PathBuf),
    /// Go to the databases to create one.
    ShowDatabases,
    /// Close the dialog.
    Cancel,
}

type EventHandler = Rc<dyn Fn(InsertEvent, &mut App)>;

/// Asks for one of the databases.
pub struct InsertGameView {
    inserted: Inserted,
    dialog: Entity<Dialog>,
    first: FocusHandle,
    /// Nothing until the databases are read.
    choices: Option<Vec<DatabaseChoice>>,
    handler: EventHandler,
}

impl InsertGameView {
    /// Creates the dialog, which tells `handler` what the user does.
    pub fn new(
        inserted: Inserted,
        handler: impl Fn(InsertEvent, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let handler: EventHandler = Rc::new(handler);
        let (view, close) = (cx.weak_entity(), Rc::clone(&handler));
        let title = Words::new(move |language| inserted.title(language));
        let dialog = cx.new(|cx| {
            Dialog::new(cx, "insert-game", title)
                .content(move |_, app| {
                    let body = view.update(app, |view, cx| view.render_body(cx));
                    body.unwrap_or_else(|_| div().into_any_element())
                })
                .on_close(move |_, app| close(InsertEvent::Cancel, app))
        });
        Self {
            inserted,
            dialog,
            first: cx.focus_handle(),
            choices: None,
            handler,
        }
    }

    /// Offers these databases.
    pub fn show(&mut self, choices: Vec<DatabaseChoice>, cx: &mut Context<Self>) {
        self.choices = Some(choices);
        self.dialog.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    fn render_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let (theme, language) = (Theme::current(cx), Language::current(cx));
        let (hint, list) = match self.choices.as_deref() {
            None => (tr!(language, "insert.reading"), None),
            Some([]) => (self.inserted.no_database(language), None),
            Some(choices) => (
                self.inserted.description(language),
                Some(self.render_choices(choices, cx)),
            ),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.md))
            .w(px(420.0))
            .max_w_full()
            .child(
                div()
                    .id("insert-game-hint")
                    .role(Role::Status)
                    .aria_label(SharedString::from(hint))
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(hint),
            )
            .children(list)
            .child(self.render_actions(cx))
            .into_any_element()
    }

    fn render_choices(&self, choices: &[DatabaseChoice], cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::current(cx);
        let rows = choices.iter().enumerate().map(|(index, choice)| {
            let path = choice.path.clone();
            let label = choice_label(Language::current(cx), choice);
            let row = ListRow::new(format!("insert-choice-{index}"), label, false)
                .on_click(cx.listener(move |view, _, _, cx| {
                    (view.handler)(InsertEvent::Save(path.clone()), cx);
                }))
                .render(cx);
            row.when(index == 0, |row| row.track_focus(&self.first))
        });
        let rows: Vec<_> = rows.collect();
        div()
            .id("insert-choices")
            .role(Role::List)
            .aria_label(self.inserted.title(Language::current(cx)))
            .on_key_down(step_through_rows)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .max_h(px(LIST_HEIGHT))
            .overflow_y_scroll()
            .children(rows)
            .into_any_element()
    }

    fn render_actions(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (theme, language) = (Theme::current(cx), Language::current(cx));
        let is_empty = self.choices.as_ref().is_some_and(Vec::is_empty);
        let show = is_empty.then(|| {
            let label = tr!(language, "insert.show_databases");
            Button::new("insert-show-databases", label, ButtonKind::Primary)
                .on_click(cx.listener(|view, _, _, cx| {
                    (view.handler)(InsertEvent::ShowDatabases, cx);
                }))
                .render(cx)
                .track_focus(&self.first)
        });
        let cancel = tr!(language, "common.cancel");
        let cancel = Button::new("insert-cancel", cancel, ButtonKind::Secondary)
            .on_click(cx.listener(|view, _, _, cx| (view.handler)(InsertEvent::Cancel, cx)))
            .render(cx);
        div()
            .flex()
            .justify_end()
            .gap(px(theme.spacing.sm))
            .child(cancel)
            .children(show)
    }
}

fn choice_label(language: Language, choice: &DatabaseChoice) -> String {
    let Some(games) = choice.games else {
        return choice.title.clone();
    };
    let count = tr_plural!(language, "insert.games.one", "insert.games.other", games);
    format!("{} · {count}", choice.title)
}

fn step_through_rows(event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    match event.keystroke.key.as_str() {
        "down" => window.focus_next(cx),
        "up" => window.focus_prev(cx),
        _ => return,
    }
    cx.stop_propagation();
}

impl Focusable for InsertGameView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.choices {
            Some(_) => self.first.clone(),
            None => self.dialog.read(cx).focus_handle(cx),
        }
    }
}

impl Render for InsertGameView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.dialog.clone())
    }
}
