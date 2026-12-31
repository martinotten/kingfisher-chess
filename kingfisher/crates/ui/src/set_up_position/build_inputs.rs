//! Text fields of the setup editor and their synchronization with the flow.

use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};
use gpui::{App, AppContext as _, Context, Entity, WeakEntity};
use kingfisher_app::set_up_position::{SetupAction, SetupSnapshot};

use super::SetupPositionView;

/// One editable text field of the setup editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FieldKind {
    Fen,
    Halfmove,
    Fullmove,
}

pub(super) struct FieldInputs {
    pub(super) fen: Entity<TextInputView>,
    pub(super) halfmove: Entity<TextInputView>,
    pub(super) fullmove: Entity<TextInputView>,
}

#[derive(Clone, Copy)]
struct FieldSpec {
    kind: FieldKind,
    placeholder: &'static str,
    label: &'static str,
}

fn defer_field(weak: &WeakEntity<SetupPositionView>, kind: FieldKind, text: String, app: &mut App) {
    let weak = weak.clone();
    app.defer(move |app| {
        drop(weak.update(app, |view, cx| {
            view.field_changed(kind, text.clone(), cx);
        }));
    });
}

pub(super) fn build_inputs(
    cx: &mut Context<SetupPositionView>,
    weak: &WeakEntity<SetupPositionView>,
    language: Language,
) -> FieldInputs {
    let fen = build_field(
        cx,
        weak,
        FieldSpec {
            kind: FieldKind::Fen,
            placeholder: tr!(language, "setup.fen.placeholder"),
            label: tr!(language, "setup.fen.label"),
        },
    );
    let halfmove = build_field(
        cx,
        weak,
        FieldSpec {
            kind: FieldKind::Halfmove,
            placeholder: "0",
            label: tr!(language, "setup.halfmove.label"),
        },
    );
    let fullmove = build_field(
        cx,
        weak,
        FieldSpec {
            kind: FieldKind::Fullmove,
            placeholder: "1",
            label: tr!(language, "setup.fullmove.label"),
        },
    );
    FieldInputs {
        fen,
        halfmove,
        fullmove,
    }
}

fn build_field(
    cx: &mut Context<SetupPositionView>,
    weak: &WeakEntity<SetupPositionView>,
    spec: FieldSpec,
) -> Entity<TextInputView> {
    let weak = weak.clone();
    cx.new(|cx| {
        TextInputView::new(cx, spec.placeholder, spec.label, false).on_change(move |text, app| {
            defer_field(&weak, spec.kind, text, app);
        })
    })
}

pub(super) fn sync_inputs(
    inputs: &FieldInputs,
    snapshot: &SetupSnapshot,
    cx: &mut Context<SetupPositionView>,
) {
    sync_text(&inputs.fen, &snapshot.fen_text, cx);
    sync_text(&inputs.halfmove, &snapshot.halfmove_text, cx);
    sync_text(&inputs.fullmove, &snapshot.fullmove_text, cx);
}

fn sync_text(input: &Entity<TextInputView>, value: &str, cx: &mut Context<SetupPositionView>) {
    if input.read(cx).text() == value {
        return;
    }
    input.update(cx, |input, cx| input.set_text(value, cx));
}

impl SetupPositionView {
    pub(super) fn field_changed(&mut self, kind: FieldKind, text: String, cx: &mut Context<Self>) {
        let action = match kind {
            FieldKind::Fen => SetupAction::SetFen(text),
            FieldKind::Halfmove => SetupAction::SetHalfmove(text),
            FieldKind::Fullmove => SetupAction::SetFullmove(text),
        };
        self.dispatch(&action, cx);
    }
}
