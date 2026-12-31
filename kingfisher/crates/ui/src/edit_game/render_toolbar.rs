//! The row of buttons below the moves: stepping, editing and going on from here.

use gpui::{Context, Div, SharedString, Stateful, div, prelude::*, px};

use super::{CommandId, EditGameEvent, EditGameView, command_key};
use crate::apply_theme::{Button, Icon, Theme};
use crate::translate_text::{Language, tr};

const STEPS: [(CommandId, Icon); 4] = [
    (CommandId::Start, Icon::First),
    (CommandId::Previous, Icon::Previous),
    (CommandId::Next, Icon::Next),
    (CommandId::End, Icon::Last),
];

const EDITS: [(CommandId, Icon); 5] = [
    (CommandId::Undo, Icon::Undo),
    (CommandId::Redo, Icon::Redo),
    (CommandId::Comment, Icon::Comment),
    (CommandId::Delete, Icon::Delete),
    (CommandId::Flip, Icon::Flip),
];

impl EditGameView {
    fn command_button(
        &self,
        (id, icon): (CommandId, Icon),
        language: Language,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let entry = self.command_entry(id, language);
        let keys = command_key(id).label(cx);
        let tip = if keys.is_empty() {
            SharedString::from(entry.name)
        } else {
            SharedString::from(format!("{} · {keys}", entry.name))
        };
        let slug = super::build_commands::command_slug(id);
        Button::icon(format!("edit-toolbar-{slug}"), icon, entry.name)
            .tip(tip)
            .disabled(!entry.enabled)
            .on_click(cx.listener(move |view, _, window, cx| {
                view.execute_command(id, window, cx);
            }))
            .render(cx)
    }

    pub(super) fn render_toolbar(&self, language: Language, cx: &mut Context<Self>) -> Div {
        let theme = Theme::current(cx);
        let steps = STEPS.map(|step| self.command_button(step, language, cx));
        let edits = EDITS.map(|edit| self.command_button(edit, language, cx));
        let play = tr!(language, "toolbar.play_from_here");
        let play = Button::icon("action-play-from-here", Icon::Play, play)
            .on_click(cx.listener(|view, _, _, cx| {
                view.emit_event(EditGameEvent::PlayFromHere, cx);
            }))
            .render(cx);
        let set_up = tr!(language, "toolbar.set_up_position");
        let set_up = Button::icon("action-set-up-position", Icon::Edit, set_up)
            .on_click(cx.listener(|view, _, _, cx| {
                view.emit_event(EditGameEvent::SetUpPosition, cx);
            }))
            .render(cx);
        let group = || div().flex().flex_none();
        div()
            .flex()
            .flex_wrap()
            .justify_between()
            .flex_none()
            .w_full()
            .pt(px(theme.spacing.xs))
            .border_t_1()
            .border_color(theme.palette.border)
            .child(group().children(steps))
            .child(group().children(edits))
            .child(group().child(play).child(set_up))
    }
}
