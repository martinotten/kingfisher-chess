//! Side-panel tabs of a game view and their keyboard selection.

use gpui::{AnyView, Context, KeyDownEvent, Role, Stateful, div, prelude::*, px};

use super::EditGameView;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr, tr_args};

/// One panel that can be shown in the game tab's side panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GamePanel {
    /// Moves with the live analysis below them.
    Moves,
}

impl GamePanel {
    /// All panel tabs in display order.
    pub const ALL: [Self; 1] = [Self::Moves];

    /// Translated panel tab name.
    pub fn title(self, language: Language) -> &'static str {
        match self {
            Self::Moves => tr!(language, "edit.panel.moves"),
        }
    }

    /// Shortcut key selecting this panel.
    pub fn key(self) -> &'static str {
        match self {
            Self::Moves => "a",
        }
    }

    /// Stable element id suffix.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Moves => "moves",
        }
    }

    /// Finds the panel selected by a plain key.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|panel| panel.key().eq_ignore_ascii_case(key))
    }
}

fn panel_key_color(theme: Theme, active: bool) -> gpui::Rgba {
    if active {
        theme.palette.selection_text
    } else {
        theme.palette.muted_text
    }
}

impl EditGameView {
    fn activate_panel_tab(&mut self, panel: GamePanel, cx: &mut Context<Self>) {
        self.show_panel(panel, cx);
    }

    pub(super) fn panel_tab_key(
        &mut self,
        panel: GamePanel,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) {
        let activation = matches!(event.keystroke.key.as_str(), "enter" | "space")
            && !event.keystroke.modifiers.modified();
        if activation {
            self.activate_panel_tab(panel, cx);
        }
    }

    fn panel_tab(
        &self,
        panel: GamePanel,
        paint: (Language, Theme),
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let (language, theme) = paint;
        let active = self.panel == panel;
        let title = panel.title(language);
        let key = panel.key();
        let aria = tr_args!(
            language,
            "edit.panel.tab_aria",
            "name" => title,
            "key" => key
        );
        let debug_id = format!("game-panel-tab-{}", panel.slug());
        div()
            .id(debug_id.clone())
            .debug_selector(move || debug_id)
            .role(Role::Tab)
            .aria_label(aria)
            .aria_selected(active)
            .tab_index(0)
            .flex()
            .items_center()
            .gap(px(theme.spacing.xs))
            .px(px(theme.spacing.sm))
            .min_h(px(28.0))
            .rounded(px(theme.radius.xs))
            .bg(if active {
                theme.palette.selection
            } else {
                theme.palette.panel
            })
            .text_color(if active {
                theme.palette.selection_text
            } else {
                theme.palette.text
            })
            .text_size(px(theme.text.sm))
            .cursor_pointer()
            .focus(move |style| crate::apply_theme::apply_focus(style, &theme))
            .hover(move |style| style.bg(theme.palette.panel_hover))
            .on_click(cx.listener(move |view, _, _, cx| view.activate_panel_tab(panel, cx)))
            .on_key_down(cx.listener(move |view, event, _, cx| {
                view.panel_tab_key(panel, event, cx);
            }))
            .child(title)
            .child(
                div()
                    .text_size(px(theme.text.xs))
                    .text_color(panel_key_color(theme, active))
                    .child(key),
            )
    }

    pub(super) fn render_panel_tabs(&self, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let mut tabs = div()
            .id("game-panel-tabs")
            .debug_selector(|| "game-panel-tabs".to_owned())
            .role(Role::TabList)
            .aria_label(tr!(language, "edit.panel.label"))
            .flex()
            .items_center()
            .gap(px(theme.spacing.xs))
            .w_full()
            .flex_none()
            .border_b_1()
            .border_color(theme.palette.border)
            .pb(px(theme.spacing.xs));
        for panel in GamePanel::ALL {
            tabs = tabs.child(self.panel_tab(panel, (language, theme), cx));
        }
        tabs
    }
}

impl EditGameView {
    /// The active side panel of this game view.
    pub fn panel(&self) -> GamePanel {
        self.panel
    }

    /// Selects one side panel and redraws the view.
    pub fn show_panel(&mut self, panel: GamePanel, cx: &mut Context<Self>) {
        self.panel = panel;
        cx.notify();
    }

    /// Places the live analysis panel below the move list.
    pub fn set_analysis_panel(&mut self, view: AnyView, cx: &mut Context<Self>) {
        self.analysis_panel = Some(view);
        cx.notify();
    }

    /// Places the evaluation bar next to the board.
    pub fn set_eval_bar(&mut self, view: AnyView, cx: &mut Context<Self>) {
        self.eval_bar = Some(view);
        cx.notify();
    }

    /// Removes the analysis panel, evaluation bar and arrows when leaving the Board.
    pub fn clear_analysis(&mut self, cx: &mut Context<Self>) {
        self.analysis_panel = None;
        self.eval_bar = None;
        self.analysis_arrows.clear();
        self.sync_board(cx);
        cx.notify();
    }

    /// Replaces the arrows drawn from the live analysis onto the board.
    pub fn set_analysis_arrows(
        &mut self,
        arrows: Vec<crate::draw_board::Arrow>,
        cx: &mut Context<Self>,
    ) {
        self.analysis_arrows = arrows;
        self.sync_board(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_panel_key_uses_the_readable_selection_colour() {
        let theme = Theme::default();
        assert_eq!(panel_key_color(theme, true), theme.palette.selection_text);
        assert_eq!(panel_key_color(theme, false), theme.palette.muted_text);
        assert_ne!(theme.palette.selection_text, theme.palette.muted_text);
    }
}
