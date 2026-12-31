//! The typed parts of the filter: years and a player name.

use gpui::{AppContext as _, Context, Entity, SharedString};
use kingfisher_app::explore_online::{ExplorerError, FilterField, OnlineFilter};

use super::translate_errors::field_problem;
use super::{ExploreOnlineEvent, ExploreOnlineView};
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

pub(super) struct FilterFields {
    pub(super) from_year: Entity<TextInputView>,
    pub(super) to_year: Entity<TextInputView>,
    pub(super) player: Entity<TextInputView>,
}

impl FilterFields {
    pub(super) fn new(filter: &OnlineFilter, cx: &mut Context<ExploreOnlineView>) -> Self {
        let language = Language::current(cx);
        let year = |year: Option<u16>| year.map(|year| year.to_string()).unwrap_or_default();
        let from = tr!(language, "online.filter.from_year");
        let to = tr!(language, "online.filter.to_year");
        let player = tr!(language, "online.filter.player");
        Self {
            from_year: create_field(from, &year(filter.from_year), cx),
            to_year: create_field(to, &year(filter.to_year), cx),
            player: create_field(player, &filter.player, cx),
        }
    }

    /// Takes over the current language.
    pub(super) fn translate(&self, language: Language, cx: &mut Context<ExploreOnlineView>) {
        for (field, label) in [
            (&self.from_year, tr!(language, "online.filter.from_year")),
            (&self.to_year, tr!(language, "online.filter.to_year")),
            (&self.player, tr!(language, "online.filter.player")),
        ] {
            field.update(cx, |field, cx| field.set_label(label, cx));
        }
    }
}

fn create_field(
    label: &'static str,
    text: &str,
    cx: &mut Context<ExploreOnlineView>,
) -> Entity<TextInputView> {
    let weak = cx.weak_entity();
    cx.new(|cx| {
        let mut field = TextInputView::new(cx, label, label, false).with_max_length(30);
        field.set_text(text, cx);
        field.on_change(move |_, app| {
            // The field is still being changed and cannot be read yet.
            let weak = weak.clone();
            app.defer(move |app| drop(weak.update(app, ExploreOnlineView::read_fields)));
        })
    })
}

/// A typed year; what is no number at all is as wrong as year 0.
fn read_year(text: &str) -> Option<u16> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.parse().unwrap_or(0))
}

impl ExploreOnlineView {
    /// Counts other games as soon as the typed text makes sense.
    fn read_fields(&mut self, cx: &mut Context<Self>) {
        let mut filter = self.filter.clone();
        filter.from_year = read_year(&self.fields.from_year.read(cx).text());
        filter.to_year = read_year(&self.fields.to_year.read(cx).text());
        self.fields
            .player
            .read(cx)
            .text()
            .trim()
            .clone_into(&mut filter.player);
        let wrong = match filter.check() {
            Err(ExplorerError::InvalidFilter(field)) => Some(field),
            _ => None,
        };
        self.mark_wrong_field(wrong, cx);
        if wrong.is_none() {
            self.change_filter(|current| *current = filter, cx);
        }
    }

    fn mark_wrong_field(&self, wrong: Option<FilterField>, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        for (field, input) in [
            (FilterField::Player, &self.fields.player),
            (FilterField::Years, &self.fields.to_year),
        ] {
            let message = (wrong == Some(field)).then(|| field_problem(language, field));
            let message = message.map(SharedString::from);
            input.update(cx, |input, cx| input.set_validation(message, cx));
        }
    }

    pub(super) fn change_filter(
        &mut self,
        change: impl FnOnce(&mut OnlineFilter),
        cx: &mut Context<Self>,
    ) {
        let mut filter = self.filter.clone();
        change(&mut filter);
        if filter != self.filter {
            self.filter = filter.clone();
            self.emit(ExploreOnlineEvent::ChangeFilter(filter), cx);
        }
        cx.notify();
    }
}
