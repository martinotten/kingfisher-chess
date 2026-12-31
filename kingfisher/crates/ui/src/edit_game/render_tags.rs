//! The Info panel: facts about the game and its place in the file.

use gpui::{Context, Div, Role, SharedString, Stateful, div, prelude::*, px};
use kingfisher_domain::edit_tree::Edit;
use kingfisher_domain::game_tree::Outcome;

use super::enter_tags::{COMMON_TAGS, TagField, tag_label};
use super::{CommandId, EditGameView};
use crate::apply_theme::{Button, ButtonKind, Icon, Theme};
use crate::translate_text::{Language, tr, tr_args};

const OUTCOMES: [(Outcome, &str); 4] = [
    (Outcome::WhiteWins, "white"),
    (Outcome::BlackWins, "black"),
    (Outcome::Draw, "draw"),
    (Outcome::Unknown, "open"),
];

fn outcome_label(language: Language, outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::WhiteWins => "1-0",
        Outcome::BlackWins => "0-1",
        Outcome::Draw => "½-½",
        Outcome::Unknown => tr!(language, "edit.tag.result.open"),
    }
}

fn labelled(theme: Theme, label: impl Into<SharedString>) -> Div {
    let label = label.into();
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(120.0))
        .gap(px(theme.spacing.xs))
        .child(
            div()
                .truncate()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(label),
        )
}

fn row(theme: Theme) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_end()
        .w_full()
        .gap(px(theme.spacing.sm))
}

impl EditGameView {
    pub(super) fn render_info_panel(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let content = div()
            .id("edit-info-fields")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(theme.spacing.md))
            .p(px(theme.spacing.md))
            .children(self.render_file_place(theme, cx))
            .children(self.render_common_tags(theme, cx))
            .child(self.render_result(theme, cx))
            .children(self.render_further_tags(theme, cx))
            .children(self.render_new_tag(theme, cx));
        self.side_panel(cx).child(content)
    }

    /// Which game of the file this is, with the way to its neighbours.
    fn render_file_place(&self, theme: Theme, cx: &mut Context<Self>) -> Option<Div> {
        let index = self.snapshot.as_ref()?.file_game?;
        let language = Language::current(cx);
        let number = index.saturating_add(1).to_string();
        let step = |id: CommandId, element: &'static str| {
            let entry = self.command_entry(id, language);
            Button::new(element, entry.name, ButtonKind::Secondary)
                .hint(entry.key.label(cx))
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.execute_command(id, window, cx);
                }))
                .render(cx)
        };
        let steps = [
            step(CommandId::PreviousGame, "edit-previous-game"),
            step(CommandId::NextGame, "edit-next-game"),
        ];
        Some(
            row(theme)
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .text_size(px(theme.text.sm))
                        .child(tr_args!(language, "edit.info.file_game", "number" => number)),
                )
                // Both buttons stay side by side when the line is too short.
                .child(div().flex().gap(px(theme.spacing.sm)).children(steps)),
        )
    }

    /// The common tags in pairs, such as a player and the rating.
    fn render_common_tags(&self, theme: Theme, cx: &Context<Self>) -> Vec<Div> {
        let fields = self.tags.as_ref().map(|tags| tags.fields.as_slice());
        let common = fields.unwrap_or_default().iter().take(COMMON_TAGS.len());
        let common: Vec<_> = common.collect();
        let pairs = common.chunks(2).map(|pair| {
            let fields = pair.iter().map(|field| Self::render_tag(field, theme, cx));
            row(theme).children(fields)
        });
        pairs.collect()
    }

    fn render_tag(field: &TagField, theme: Theme, cx: &Context<Self>) -> Stateful<Div> {
        let language = Language::current(cx);
        let label = tag_label(language, &field.name).map_or_else(
            || SharedString::from(field.name.clone()),
            SharedString::from,
        );
        let debug_id = format!("edit-tag-{}", field.name);
        labelled(theme, label)
            .id(SharedString::from(debug_id.clone()))
            .debug_selector(move || debug_id)
            .child(field.input.clone())
    }

    fn choose_result(&mut self, outcome: Outcome, cx: &mut Context<Self>) {
        self.update_result(cx, |game| game.apply(Edit::SetOutcome(outcome)).map(|_| ()));
    }

    fn render_result(&self, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let language = Language::current(cx);
        let current = self.snapshot.as_ref().map(|item| item.tree.outcome());
        let choices = OUTCOMES.map(|(outcome, slug)| {
            let chosen = current == Some(outcome);
            let kind = if chosen {
                ButtonKind::Primary
            } else {
                ButtonKind::Secondary
            };
            let label = outcome_label(language, outcome);
            Button::new(format!("edit-result-{slug}"), label, kind)
                .on_click(cx.listener(move |view, _, _, cx| view.choose_result(outcome, cx)))
                .render(cx)
                .aria_selected(chosen)
        });
        let label = tr!(language, "edit.tag.result");
        labelled(theme, label)
            .id("edit-result")
            .role(Role::Group)
            .aria_label(label)
            .flex_none()
            .child(row(theme).children(choices))
    }

    /// Tags other programs wrote or the user added.
    fn render_further_tags(&self, theme: Theme, cx: &mut Context<Self>) -> Vec<Div> {
        let language = Language::current(cx);
        let fields = self.tags.as_ref().map(|tags| tags.fields.as_slice());
        let further = fields.unwrap_or_default().iter().skip(COMMON_TAGS.len());
        let rows = further.map(|field| {
            let name = field.name.clone();
            let label = tr_args!(language, "edit.tag.remove", "name" => name.as_str());
            let remove = Button::icon(format!("edit-tag-remove-{name}"), Icon::Close, label)
                .on_click(cx.listener(move |view, _, _, cx| {
                    let name = name.clone();
                    view.update_result(cx, |game| game.remove_tag(&name).map(|_| ()));
                }))
                .render(cx);
            row(theme)
                .flex_nowrap()
                .child(Self::render_tag(field, theme, cx))
                .child(remove)
        });
        rows.collect()
    }

    fn render_new_tag(&self, theme: Theme, cx: &mut Context<Self>) -> Option<Div> {
        let language = Language::current(cx);
        let tags = self.tags.as_ref()?;
        let add = Button::new(
            "edit-tag-add",
            tr!(language, "edit.tag.add"),
            ButtonKind::Secondary,
        )
        .disabled(!self.can_add_tag(cx))
        .on_click(cx.listener(|view, _, _, cx| view.add_tag(cx)))
        .render(cx);
        let field = |id: &'static str, label: &'static str, input| {
            labelled(theme, label)
                .id(id)
                .debug_selector(move || id.to_owned())
                .child(input)
        };
        Some(
            row(theme)
                .child(field(
                    "edit-tag-new-name",
                    tr!(language, "edit.tag.new_name"),
                    tags.new_name.clone(),
                ))
                .child(field(
                    "edit-tag-new-value",
                    tr!(language, "edit.tag.new_value"),
                    tags.new_value.clone(),
                ))
                .child(add),
        )
    }
}
