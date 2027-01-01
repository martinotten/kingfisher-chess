//! Typing the numbers of an engine, such as its memory and threads.
//!
//! A field keeps what is typed until it is left or confirmed with Enter.

use gpui::{
    App, AppContext as _, Context, Entity, Focusable, KeyDownEvent, Subscription, WeakEntity,
    Window,
};
use kingfisher_app::run_engine::{EngineId, EngineOption, OptionValue};

use super::render_options::option_label;
use super::{InstallEngineEvent, InstallEngineView};
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, Words, tr_args};

/// Room for the longest number, a negative one of 64 bits.
const LONGEST: usize = 20;

/// The number a field stands for.
#[derive(Clone, PartialEq)]
struct Number {
    engine: EngineId,
    name: String,
    limits: (i64, i64),
    language: Language,
}

/// The field of one number with the value the engine had when it was last shown.
pub(super) struct NumberField {
    pub(super) input: Entity<TextInputView>,
    number: Number,
    shown: i64,
    _focus: [Subscription; 2],
}

impl NumberField {
    /// What was typed, as close as the limits allow. Other text leaves the value alone.
    fn typed(&self, cx: &App) -> i64 {
        let text = self.input.read(cx).text();
        let (min, max) = self.number.limits;
        text.trim()
            .parse::<i64>()
            .map_or(self.shown, |value| value.clamp(min, max))
    }

    fn show(&self, cx: &mut App) {
        let text = self.shown.to_string();
        if self.input.read(cx).text() != text {
            self.input.update(cx, |input, cx| input.set_text(&text, cx));
        }
    }
}

impl InstallEngineView {
    pub(super) fn number_field(&self, name: &str) -> Option<&NumberField> {
        self.numbers.iter().find(|field| field.number.name == name)
    }

    /// Brings the fields in line with the shown engine before they are drawn.
    pub(super) fn sync_numbers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut old = std::mem::take(&mut self.numbers);
        let Some(engine) = self.selected_engine().map(|row| row.engine.clone()) else {
            return;
        };
        let language = Language::current(cx);
        for option in engine.options() {
            let EngineOption::Spin { name, min, max, .. } = option else {
                continue;
            };
            let Some(OptionValue::Spin { value, .. }) = engine.current_value(option) else {
                continue;
            };
            let number = Number {
                engine: engine.id().clone(),
                name: name.clone(),
                limits: (*min, *max),
                language,
            };
            let kept = old.iter().position(|field| field.number == number);
            let field = match kept.map(|index| old.swap_remove(index)) {
                Some(field) if field.shown == value => field,
                Some(mut field) => {
                    field.shown = value;
                    field.show(cx);
                    field
                }
                None => create_field(number, value, window, cx),
            };
            self.numbers.push(field);
        }
    }

    /// Gives typed numbers to the engine.
    pub(super) fn finish_numbers(&mut self, cx: &mut Context<Self>) {
        let mut events = Vec::new();
        for field in &mut self.numbers {
            let value = field.typed(cx);
            if value != field.shown {
                field.shown = value;
                events.push(InstallEngineEvent::SetOption {
                    id: field.number.engine.clone(),
                    value: OptionValue::Spin {
                        name: field.number.name.clone(),
                        value,
                    },
                });
            }
            field.show(cx);
        }
        for event in events {
            self.emit(event, cx);
        }
    }

    /// Raises or lowers a number, counted from what was typed last.
    pub(super) fn step_number(&mut self, name: &str, step: i64, cx: &mut Context<Self>) {
        let Some(field) = self.number_field(name) else {
            return;
        };
        let text = field.typed(cx).saturating_add(step).to_string();
        field
            .input
            .update(cx, |input, cx| input.set_text(&text, cx));
        self.finish_numbers(cx);
    }

    /// The arrow keys step, Escape gives up what was typed.
    pub(super) fn handle_number_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focused =
            |field: &&NumberField| field.input.read(cx).focus_handle(cx).is_focused(window);
        let Some(field) = self.numbers.iter().find(focused) else {
            return;
        };
        let name = field.number.name.clone();
        match event.keystroke.key.as_str() {
            "up" => self.step_number(&name, 1, cx),
            "down" => self.step_number(&name, -1, cx),
            "escape" => {
                field.show(cx);
                window.focus(&self.focus_handle, cx);
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}

fn create_field(
    number: Number,
    shown: i64,
    window: &mut Window,
    cx: &mut Context<InstallEngineView>,
) -> NumberField {
    let (min, max) = number.limits;
    let name = number.name.clone();
    let label = Words::new(move |language| {
        tr_args!(language,
               "engines.option.number",
               "name" => option_label(language, &name),
               "min" => min.to_string(),
               "max" => max.to_string()
        )
    });
    let view: WeakEntity<InstallEngineView> = cx.weak_entity();
    let input = cx.new(|cx| {
        TextInputView::new(cx, "", label, false)
            .with_max_length(LONGEST)
            .replaced_on_click()
            .on_submit(move |_, _, app| {
                let view = view.clone();
                app.defer(move |app| drop(view.update(app, InstallEngineView::finish_numbers)));
            })
    });
    let focus = input.read(cx).focus_handle(cx);
    let entered = input.clone();
    let field = NumberField {
        number,
        shown,
        _focus: [
            // Reached with the Tab key.
            cx.on_focus(&focus, window, move |_, _, cx| {
                entered.update(cx, TextInputView::select_all);
            }),
            cx.on_blur(&focus, window, |view, _, cx| view.finish_numbers(cx)),
        ],
        input,
    };
    field.show(cx);
    field
}
