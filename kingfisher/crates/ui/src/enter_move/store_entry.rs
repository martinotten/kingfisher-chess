//! How a person enters moves on a board, remembered with one key per setting.

use gpui::{App, Global};
use kingfisher_app::remember_choice::{Choice as Stored, ChoiceStore, StoreError};
use serde::{Deserialize, Serialize};

use crate::describe_settings::{Choice, Control, Row};
use crate::translate_text::{Language, tr};

/// Key of the way pieces are moved with the pointer.
pub const METHOD_KEY: &str = "enter_move.method";
/// Key of the switch that promotes to a queen without a question.
pub const QUEEN_KEY: &str = "enter_move.promote_to_queen";
/// Key of the switch that turns a drawn arrow to a line a piece can move along.
pub const SNAP_KEY: &str = "enter_move.snap_arrows";
/// Key of the switch that goes through the moves with the wheel.
pub const WHEEL_KEY: &str = "enter_move.wheel";

/// How the pointer moves a piece.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryMethod {
    /// By dragging or with two clicks.
    #[default]
    Both,
    /// Only with two clicks.
    Click,
    /// Only by dragging.
    Drag,
}

/// How a person enters moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MoveEntry {
    /// How the pointer moves a piece.
    pub method: EntryMethod,
    /// A pawn on the last rank becomes a queen without a question.
    pub promote_to_queen: bool,
    /// A drawn arrow turns to the nearest square a queen or knight could reach.
    pub snap_arrows: bool,
    /// The wheel over the board goes through the moves.
    pub wheel: bool,
}

impl Default for MoveEntry {
    fn default() -> Self {
        Self {
            method: EntryMethod::Both,
            promote_to_queen: false,
            snap_arrows: true,
            wheel: true,
        }
    }
}

impl Global for MoveEntry {}

/// One change of how moves are entered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryChange {
    /// How the pointer moves a piece.
    Method(EntryMethod),
    /// Promotion without a question.
    PromoteToQueen(bool),
    /// Arrows along the lines of pieces.
    SnapArrows(bool),
    /// Going through the moves with the wheel.
    Wheel(bool),
    /// Back to the defaults.
    Reset,
}

impl MoveEntry {
    /// Reads the settings. The flag reports whether an invalid value was replaced.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        let default = Self::default();
        let switch = |key, value: bool| {
            let (chosen, replaced) = Stored::new(key, |_: &Option<bool>| true).read(store);
            (chosen.unwrap_or(value), replaced)
        };
        let (method, method_replaced) = Stored::new(METHOD_KEY, |_: &EntryMethod| true).read(store);
        let (promote_to_queen, queen_replaced) = switch(QUEEN_KEY, default.promote_to_queen);
        let (snap_arrows, snap_replaced) = switch(SNAP_KEY, default.snap_arrows);
        let (wheel, wheel_replaced) = switch(WHEEL_KEY, default.wheel);
        let entry = Self {
            method,
            promote_to_queen,
            snap_arrows,
            wheel,
        };
        let replaced = method_replaced || queen_replaced || snap_replaced || wheel_replaced;
        (entry, replaced)
    }

    /// Stores the settings.
    ///
    /// # Errors
    ///
    /// Returns the first store error.
    pub fn save(self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        let switch = |key| Stored::new(key, |_: &Option<bool>| true);
        Stored::new(METHOD_KEY, |_: &EntryMethod| true).write(store, &self.method)?;
        switch(QUEEN_KEY).write(store, &Some(self.promote_to_queen))?;
        switch(SNAP_KEY).write(store, &Some(self.snap_arrows))?;
        switch(WHEEL_KEY).write(store, &Some(self.wheel))
    }

    /// Makes all boards use these settings.
    pub fn apply(self, cx: &mut App) {
        cx.set_global(self);
    }

    /// The settings all boards use.
    pub fn current(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }

    /// The settings after one change.
    #[must_use]
    pub fn changed(mut self, change: EntryChange) -> Self {
        match change {
            EntryChange::Method(method) => self.method = method,
            EntryChange::PromoteToQueen(on) => self.promote_to_queen = on,
            EntryChange::SnapArrows(on) => self.snap_arrows = on,
            EntryChange::Wheel(on) => self.wheel = on,
            EntryChange::Reset => self = Self::default(),
        }
        self
    }

    /// The rows of the settings page that change how moves are entered.
    pub fn rows(self, language: Language) -> Vec<Row<EntryChange>> {
        let toggle = |on: bool, change: fn(bool) -> EntryChange| Control::Toggle {
            on,
            change: change(!on),
        };
        vec![
            Row::new(
                "entry-method",
                tr!(language, "settings.entry_method"),
                tr!(language, "settings.entry_method.description"),
                self.method_choices(language),
            ),
            Row::new(
                "promote-to-queen",
                tr!(language, "settings.promote_to_queen"),
                tr!(language, "settings.promote_to_queen.description"),
                toggle(self.promote_to_queen, EntryChange::PromoteToQueen),
            ),
            Row::new(
                "snap-arrows",
                tr!(language, "settings.snap_arrows"),
                tr!(language, "settings.snap_arrows.description"),
                toggle(self.snap_arrows, EntryChange::SnapArrows),
            ),
            Row::new(
                "wheel",
                tr!(language, "settings.wheel"),
                tr!(language, "settings.wheel.description"),
                toggle(self.wheel, EntryChange::Wheel),
            ),
        ]
    }

    fn method_choices(self, language: Language) -> Control<EntryChange> {
        let choices = [
            (
                "both",
                tr!(language, "settings.entry_method.both"),
                EntryMethod::Both,
            ),
            (
                "click",
                tr!(language, "settings.entry_method.click"),
                EntryMethod::Click,
            ),
            (
                "drag",
                tr!(language, "settings.entry_method.drag"),
                EntryMethod::Drag,
            ),
        ];
        Control::Choices(Vec::from(choices.map(|(id, label, method)| Choice {
            id,
            label,
            selected: self.method == method,
            change: EntryChange::Method(method),
        })))
    }
}
