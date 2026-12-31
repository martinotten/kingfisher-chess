//! Putting the online explorer together.

use gpui::{Context, Div, IntoElement, Render, Role, Stateful, Window, div, prelude::*, px};

use super::translate_errors::explorer_problem;
use super::{ExploreOnlineEvent, ExploreOnlineView};
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::report_problem::problem_box;
use crate::translate_text::{Language, tr};

impl Render for ExploreOnlineView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        self.fields.translate(language, cx);
        let answered = self.state.visible_answer().is_some();
        let waiting = self.state.is_running() && !answered;
        div()
            .id("explore-online-view")
            .debug_selector(|| "explore-online-view".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .children(self.render_problem(language, cx))
            .child(self.render_filter(language, cx))
            .when(waiting, |view| view.child(waiting_text(language, theme)))
            .children(self.render_opening(theme))
            .when(answered, |view| view.child(self.moves.clone()))
            .children(self.render_games(language, cx))
    }
}

fn waiting_text(language: Language, theme: Theme) -> Stateful<Div> {
    let text = tr!(language, "online.working");
    div()
        .id("online-working")
        .debug_selector(|| "online-working".to_owned())
        .role(Role::Status)
        .aria_label(text)
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.muted_text)
        .child(text)
}

impl ExploreOnlineView {
    fn render_opening(&self, theme: Theme) -> Option<Stateful<Div>> {
        let opening = self.state.answer()?.opening.as_ref()?;
        let text = format!("{} {}", opening.eco, opening.name);
        let opening = div()
            .id("online-opening")
            .role(Role::Label)
            .aria_label(text.clone())
            .text_size(px(theme.text.sm))
            .text_color(theme.palette.text)
            .child(text);
        Some(opening)
    }

    fn render_problem(&self, language: Language, cx: &mut Context<Self>) -> Option<Div> {
        let error = self.state.error()?;
        let problem = explorer_problem(language, error);
        let theme = Theme::current(cx);
        let (id, label, event) = if error.needs_sign_in() {
            let label = tr!(language, "online.sign_in");
            ("online-sign-in", label, ExploreOnlineEvent::SignIn)
        } else {
            let label = tr!(language, "online.retry");
            ("online-retry", label, ExploreOnlineEvent::Retry)
        };
        let help = Button::new(id, label, ButtonKind::Secondary)
            .on_click(cx.listener(move |view, _, _, cx| view.emit(event.clone(), cx)))
            .render(cx);
        let notice = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(problem_box(cx, "online-problem", &problem))
            .child(help);
        Some(notice)
    }
}
