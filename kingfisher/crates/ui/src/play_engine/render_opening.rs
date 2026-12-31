//! Opening search field and its live suggestions on the setup screen.

use gpui::{Context, Div, Role, SharedString, Stateful, div, prelude::*, px};
use kingfisher_domain::name_opening::OpeningSuggestion;

use super::PlayEngineView;
use super::render_setup::input_wrap;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr};

impl PlayEngineView {
    pub(super) fn render_opening_search(
        &self,
        theme: Theme,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let field = input_wrap(
            theme,
            "play-opening",
            tr!(language, "play.setup.start.opening_label"),
            self.opening.input.clone(),
        );
        div()
            .id("play-opening-section")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w(px(0.0))
            .child(field)
            .children(self.render_opening_options(theme, language, cx))
    }

    fn render_opening_options(
        &self,
        theme: Theme,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !self.opening.open || self.opening.results.is_empty() {
            return None;
        }
        let mut menu = div()
            .id("play-opening-options")
            .debug_selector(|| "play-opening-options".to_owned())
            .role(Role::Menu)
            .aria_label(tr!(language, "play.setup.start.opening_label"))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .p(px(theme.spacing.xs))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel);
        for (index, suggestion) in self.opening.results.iter().enumerate() {
            let selected = self.opening.selected == Some(index);
            menu = menu.child(opening_option(index, suggestion, selected, cx));
        }
        Some(menu)
    }
}

fn opening_option_label(suggestion: &OpeningSuggestion) -> String {
    match suggestion.eco {
        Some(eco) => format!("{eco} {}", suggestion.name),
        None => suggestion.name.to_owned(),
    }
}

fn opening_option(
    index: usize,
    suggestion: &OpeningSuggestion,
    selected: bool,
    cx: &mut Context<PlayEngineView>,
) -> Stateful<Div> {
    let theme = Theme::current(cx);
    let name = SharedString::from(opening_option_label(suggestion));
    let debug_id = format!("play-opening-option-{index}");
    div()
        .id(SharedString::from(debug_id.clone()))
        .debug_selector(move || debug_id)
        .role(Role::MenuItem)
        .aria_label(name.clone())
        .aria_selected(selected)
        .tab_index(0)
        .flex()
        .items_center()
        .min_h(px(32.0))
        .px(px(theme.spacing.sm))
        .rounded(px(theme.radius.xs))
        .cursor_pointer()
        .text_size(px(theme.text.sm))
        .text_color(if selected {
            theme.palette.selection_text
        } else {
            theme.palette.text
        })
        .when(selected, |option| option.bg(theme.palette.selection))
        .hover(move |style| style.bg(theme.palette.panel_hover))
        .child(name)
        .on_click(cx.listener(move |view, _, _, cx| view.choose_opening(index, cx)))
}
