//! Action buttons, setting switches and keyboard-shared labels.

use gpui::{Context, Stateful, div, prelude::*, px};
use kingfisher_app::solve_puzzles::{PuzzleAction, PuzzleSettings, PuzzleSnapshot};

use super::{CommandId, SolvePuzzlesView, command_key, command_name};
use crate::apply_theme::{Button, ButtonKind, Checkbox, Theme};
use crate::translate_text::{Language, tr};

#[derive(Clone, Copy)]
enum SettingsToggle {
    HideRating,
    Progressive,
    AutoNext,
}

impl SolvePuzzlesView {
    pub(super) fn render_actions(
        &self,
        snapshot: &PuzzleSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let toggles = div()
            .id("solve-settings")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(self.setting_toggle(
                language,
                "solve-setting-hide",
                tr!(language, "solve.setting.hide_rating"),
                snapshot.settings.hide_rating,
                SettingsToggle::HideRating,
                cx,
            ))
            .child(self.setting_toggle(
                language,
                "solve-setting-progressive",
                tr!(language, "solve.setting.progressive"),
                snapshot.settings.progressive,
                SettingsToggle::Progressive,
                cx,
            ))
            .child(self.setting_toggle(
                language,
                "solve-setting-auto-next",
                tr!(language, "solve.setting.auto_next"),
                snapshot.settings.auto_next,
                SettingsToggle::AutoNext,
                cx,
            ));
        let primary = div()
            .id("solve-actions-primary")
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(self.command_button(CommandId::Next, ButtonKind::Primary, language, cx))
            .child(self.command_button(CommandId::Hint, ButtonKind::Secondary, language, cx))
            .child(self.command_button(
                CommandId::ShowSolution,
                ButtonKind::Secondary,
                language,
                cx,
            ));
        let secondary = div()
            .id("solve-actions-secondary")
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(self.command_button(CommandId::Replay, ButtonKind::Secondary, language, cx))
            .child(self.command_button(CommandId::Analyse, ButtonKind::Secondary, language, cx))
            .child(self.command_button(CommandId::ToggleFilter, ButtonKind::Quiet, language, cx));
        let session = div()
            .id("solve-actions-session")
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(self.command_button(CommandId::StartOver, ButtonKind::Secondary, language, cx))
            .child(self.command_button(CommandId::ChangeFilter, ButtonKind::Quiet, language, cx));
        div()
            .id("solve-actions")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(toggles)
            .child(primary)
            .child(secondary)
            .child(session)
    }

    fn setting_toggle(
        &self,
        _language: Language,
        id: &'static str,
        label: &'static str,
        checked: bool,
        toggle: SettingsToggle,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let weak = cx.weak_entity();
        Checkbox::new(id, label, checked)
            .on_toggle(move |next, _, app| {
                drop(weak.update(app, |view, cx| view.switch_setting(toggle, next, cx)));
            })
            .render(cx)
    }

    fn command_button(
        &self,
        id: CommandId,
        kind: ButtonKind,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let name = command_name(id, language);
        let key = command_key(id);
        let label = if key.is_empty() {
            name.to_owned()
        } else {
            format!("{name} ({key})")
        };
        let enabled = super::build_commands::command_enabled(id, self.snapshot.as_deref());
        Button::new(debug_id(id), label, kind)
            .disabled(!enabled)
            .on_click(cx.listener(move |view, _, window, cx| {
                view.execute_command(id, window, cx);
            }))
            .render(cx)
    }

    fn switch_setting(&mut self, toggle: SettingsToggle, next: bool, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return;
        };
        let mut settings: PuzzleSettings = snapshot.settings.clone();
        match toggle {
            SettingsToggle::HideRating => settings.hide_rating = next,
            SettingsToggle::Progressive => settings.progressive = next,
            SettingsToggle::AutoNext => settings.auto_next = next,
        }
        self.dispatch(PuzzleAction::SetSettings(settings), cx);
    }
}

fn debug_id(id: CommandId) -> &'static str {
    match id {
        CommandId::Next => "solve-next",
        CommandId::Hint => "solve-hint",
        CommandId::ShowSolution => "solve-solution",
        CommandId::Replay => "solve-replay",
        CommandId::Analyse => "solve-analyse",
        CommandId::StartOver => "solve-start-over-panel",
        CommandId::ChangeFilter => "solve-change-filter-panel",
        CommandId::ToggleFilter => "solve-filter-toggle",
        CommandId::ReplayBack => "solve-replay-back",
        CommandId::ReplayForward => "solve-replay-forward",
        CommandId::ReplayStart => "solve-replay-start",
        CommandId::ReplayEnd => "solve-replay-end",
        CommandId::ImportList => "solve-import",
        CommandId::OpenDatabase => "solve-open-database",
        CommandId::DismissError => "solve-error-dismiss",
        CommandId::RetrySave => "solve-save-retry",
    }
}
