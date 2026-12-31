//! The form that starts an import: the list of Lichess, or one of the user's own.

use gpui::{Context, Div, IntoElement, Role, Stateful, div, prelude::*, px};
use kingfisher_app::import_puzzles::ImportTabPhase;

use super::describe_choice::PathChoice;
use super::{ImportPuzzlesEvent, ImportPuzzlesView};
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::translate_text::{Language, tr};

impl ImportPuzzlesView {
    /// The title and the way back; a finished import offers its own way on.
    pub(super) fn render_heading(&self, language: Language, cx: &mut Context<Self>) -> Div {
        let theme = Theme::current(cx);
        let finished = matches!(self.phase(), ImportTabPhase::Succeeded(_));
        let back = (!finished).then(|| {
            Button::new(
                "import-back",
                tr!(language, "import.back"),
                ButtonKind::Quiet,
            )
            .on_click(cx.listener(|view, _, _, cx| {
                view.emit(ImportPuzzlesEvent::SolvePuzzles, cx);
            }))
            .render(cx)
        });
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.sm))
            .child(
                div()
                    .text_size(px(theme.text.lg))
                    .text_color(theme.palette.text)
                    .child(tr!(language, "import.title")),
            )
            .children(back)
    }

    pub(super) fn render_form(
        &self,
        language: Language,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = Theme::current(cx);
        let importing = matches!(self.phase(), ImportTabPhase::Importing);
        let can_start = self.source.is_some() && self.target.is_some() && !importing;
        let start = Button::new(
            "import-start",
            tr!(language, "import.start"),
            ButtonKind::Secondary,
        )
        .disabled(!can_start)
        .on_click(cx.listener(|view, _, _, cx| view.start(cx)))
        .render(cx);
        div()
            .id("import-form")
            .flex()
            .flex_col()
            .items_start()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(render_download(language, cx))
            .child(
                div()
                    .pt(px(theme.spacing.md))
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.text)
                    .child(tr!(language, "import.own_list")),
            )
            .child(self.picker_row(language, PathChoice::Source, cx))
            .child(self.picker_row(language, PathChoice::Target, cx))
            .child(start)
    }

    fn picker_row(
        &self,
        language: Language,
        choice: PathChoice,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let path = match choice {
            PathChoice::Source => &self.source,
            PathChoice::Target => &self.target,
        };
        let label = choice.label(language, path.as_deref());
        let button = Button::new(choice.id(), choice.title(language), ButtonKind::Secondary)
            .on_click(cx.listener(move |view, _, _, cx| view.emit(choice.event(), cx)))
            .render(cx);
        div()
            .id(choice.row_id())
            .debug_selector(move || choice.row_id().to_owned())
            .role(Role::Group)
            .aria_label(label.clone())
            .flex()
            .items_center()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(label),
            )
            .child(button)
    }
}

fn render_download(language: Language, cx: &mut Context<ImportPuzzlesView>) -> impl IntoElement {
    let theme = Theme::current(cx);
    let download = Button::new(
        "import-download",
        tr!(language, "import.download"),
        ButtonKind::Primary,
    )
    .on_click(cx.listener(|view, _, _, cx| view.emit(ImportPuzzlesEvent::DownloadList, cx)))
    .render(cx);
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w_0()
        .child(
            div()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(tr!(language, "import.download.description")),
        )
        .child(download)
}
