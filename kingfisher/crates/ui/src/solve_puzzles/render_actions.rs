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

#[derive(Clone, Copy)]
struct ToggleSpec {
    id: &'static str,
    label: &'static str,
    checked: bool,
    toggle: SettingsToggle,
}

impl SolvePuzzlesView {
    pub(super) fn render_actions(
        &self,
        snapshot: &PuzzleSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let toggles = self.render_toggles(language, snapshot, cx);
        let buttons = self.render_button_rows(cx);
        div()
            .id("solve-actions")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(toggles)
            .child(buttons)
    }

    fn render_toggles(
        &self,
        language: Language,
        snapshot: &PuzzleSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let specs = [
            ToggleSpec {
                id: "solve-setting-hide",
                label: tr!(language, "solve.setting.hide_rating"),
                checked: snapshot.settings.hide_rating,
                toggle: SettingsToggle::HideRating,
            },
            ToggleSpec {
                id: "solve-setting-progressive",
                label: tr!(language, "solve.setting.progressive"),
                checked: snapshot.settings.progressive,
                toggle: SettingsToggle::Progressive,
            },
            ToggleSpec {
                id: "solve-setting-auto-next",
                label: tr!(language, "solve.setting.auto_next"),
                checked: snapshot.settings.auto_next,
                toggle: SettingsToggle::AutoNext,
            },
        ];
        let mut group = div()
            .id("solve-settings")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full();
        for spec in specs {
            group = group.child(self.setting_toggle(spec, cx));
        }
        group
    }

    fn setting_toggle(&self, spec: ToggleSpec, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let weak = cx.weak_entity();
        let toggle = spec.toggle;
        Checkbox::new(spec.id, spec.label, spec.checked)
            .on_toggle(move |next, _, app| {
                drop(weak.update(app, |view, cx| view.switch_setting(toggle, next, cx)));
            })
            .render(cx)
    }

    fn render_button_rows(&self, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let primary = [
            (CommandId::Next, ButtonKind::Primary),
            (CommandId::Hint, ButtonKind::Secondary),
            (CommandId::ShowSolution, ButtonKind::Secondary),
        ];
        let secondary = [
            (CommandId::Replay, ButtonKind::Secondary),
            (CommandId::Analyse, ButtonKind::Secondary),
            (CommandId::ToggleFilter, ButtonKind::Quiet),
        ];
        let session = [
            (CommandId::StartOver, ButtonKind::Secondary),
            (CommandId::ChangeFilter, ButtonKind::Quiet),
        ];
        div()
            .id("solve-action-rows")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(self.button_row("solve-actions-primary", &primary, cx))
            .child(self.button_row("solve-actions-secondary", &secondary, cx))
            .child(self.button_row("solve-actions-session", &session, cx))
    }

    fn button_row(
        &self,
        id: &'static str,
        commands: &[(CommandId, ButtonKind)],
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let mut row = div()
            .id(id)
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(theme.spacing.xs))
            .w_full();
        for &(command, kind) in commands {
            row = row.child(self.command_button(command, kind, cx));
        }
        row
    }

    fn command_button(
        &self,
        id: CommandId,
        kind: ButtonKind,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let language = Language::current(cx);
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
