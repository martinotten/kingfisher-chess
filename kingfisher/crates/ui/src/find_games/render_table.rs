//! Shared alignment and sortable header cells for the database tables.

use gpui::{ClickEvent, Context, Div, Role, Stateful, div, prelude::*, px};
use kingfisher_app::find_games::SortDirection;

use super::{FindGamesEvent, FindGamesView};
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr};

/// Horizontal alignment shared by table headers and their cells.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Align {
    /// Text starts at the left edge.
    Text,
    /// Numbers end at the right edge.
    Numeric,
}

/// Content of one sortable table heading.
pub(super) struct SortHeadSpec {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) active: bool,
    pub(super) direction: SortDirection,
    pub(super) align: Align,
    pub(super) event: FindGamesEvent,
}

/// A table cell whose width matches the column definition.
pub(super) fn cell_box(width: f32, align: Align) -> Div {
    let cell = if width > 0.0 {
        div().w(px(width)).flex_none()
    } else {
        div().flex_1().min_w_0()
    };
    match align {
        Align::Text => cell.min_w_0().truncate(),
        Align::Numeric => cell.flex().justify_end(),
    }
}

/// A header cell with the same box spacing as its body cells.
pub(super) fn header_cell_box(width: f32, align: Align) -> Div {
    cell_box(width, align)
}

/// The marker and next direction of a sortable column.
pub(super) fn sort_direction(
    active: bool,
    direction: SortDirection,
) -> (&'static str, SortDirection) {
    if !active {
        return ("", SortDirection::Descending);
    }
    match direction {
        SortDirection::Ascending => ("↑", SortDirection::Descending),
        SortDirection::Descending => ("↓", SortDirection::Ascending),
    }
}

impl FindGamesView {
    pub(super) fn sort_head(&self, spec: SortHeadSpec, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let (marker, _) = sort_direction(spec.active, spec.direction);
        let label = if marker.is_empty() {
            spec.label.clone()
        } else {
            format!("{} {marker}", spec.label)
        };
        let aria = if spec.active {
            format!(
                "{} {}",
                spec.label,
                sort_direction_label(language, spec.direction)
            )
        } else {
            spec.label.clone()
        };
        let debug_id = spec.id.clone();
        let event = spec.event;
        div()
            .id(spec.id)
            .debug_selector(move || debug_id)
            .role(Role::Button)
            .aria_label(aria)
            .flex()
            .flex_row()
            .items_center()
            .when(spec.align == Align::Numeric, |row| row.justify_end())
            .gap(px(2.0))
            .w_full()
            .min_w_0()
            .text_size(px(theme.text.xs))
            .text_color(if spec.active {
                theme.palette.text
            } else {
                theme.palette.muted_text
            })
            .cursor_pointer()
            .hover(move |style| style.text_color(theme.palette.text))
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.emit(event.clone(), cx);
            }))
            .child(label)
    }
}

fn sort_direction_label(language: Language, direction: SortDirection) -> &'static str {
    match direction {
        SortDirection::Ascending => tr!(language, "find.sort.ascending"),
        SortDirection::Descending => tr!(language, "find.sort.descending"),
    }
}
