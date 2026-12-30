//! The custom GPUI element that paints text, selection and the cursor.

use gpui::{
    App, Bounds, ContentMask, Element, ElementId, ElementInputHandler, Entity, GlobalElementId,
    Hsla, InspectorElementId, LayoutId, PaintQuad, Pixels, SharedString, Style, StyledText,
    TextLayout, TextRun, TextStyleRefinement, WhiteSpace, Window, fill, px, relative, size,
};

use super::render_text_input::TextInputView;
use crate::apply_theme::Theme;

#[derive(Clone)]
pub(super) struct CachedLayout {
    pub(super) text: SharedString,
    pub(super) placeholder: bool,
    pub(super) layout: TextLayout,
}

pub(super) struct TextInputElement {
    pub(super) input: Entity<TextInputView>,
}

pub(super) struct RequestLayout {
    styled: StyledText,
    display_text: SharedString,
    is_placeholder: bool,
    is_multiline: bool,
}

pub(super) struct Prepaint {
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
    display_text: SharedString,
    is_placeholder: bool,
    scroll_x: f32,
}

fn selection_quad(
    layout: &TextLayout,
    from: usize,
    to: usize,
    style: (Pixels, gpui::Rgba),
) -> Option<PaintQuad> {
    if from >= to {
        return None;
    }
    let start = layout.position_for_index(from)?;
    let end = layout.position_for_index(to)?;
    let width = (end.x - start.x).max(px(2.0));
    Some(fill(
        gpui::Bounds::new(start, gpui::size(width, style.0)),
        style.1,
    ))
}

fn selection_rects(
    layout: &TextLayout,
    text: &str,
    range: std::ops::Range<usize>,
    style: (Pixels, gpui::Rgba),
) -> Vec<PaintQuad> {
    let mut rects = Vec::new();
    if range.start >= range.end {
        return rects;
    }
    let mut line_start = 0usize;
    loop {
        let rest = text.get(line_start..).unwrap_or("");
        let line_end = rest
            .find('\n')
            .map(|index| line_start + index)
            .unwrap_or(text.len());
        if range.start <= line_end && range.end > line_start {
            let from = range.start.max(line_start).min(line_end);
            let to = range.end.min(line_end).max(from);
            if let Some(quad) = selection_quad(layout, from, to, style) {
                rects.push(quad);
            }
        }
        if line_end >= text.len() {
            break;
        }
        line_start = line_end + 1;
    }
    rects
}

fn horizontal_scroll(
    layout: &TextLayout,
    text: &str,
    cursor: usize,
    placement: (Bounds<Pixels>, f32),
) -> f32 {
    let (bounds, previous) = placement;
    let text_len = text.len();
    let width = f32::from(bounds.size.width);
    if width <= 0.0 {
        return 0.0;
    }
    let caret = layout
        .position_for_index(cursor.min(text_len))
        .map(|position| f32::from(position.x - bounds.origin.x))
        .unwrap_or(0.0);
    let end = layout
        .position_for_index(text_len)
        .map(|position| f32::from(position.x - bounds.origin.x))
        .unwrap_or(caret);
    let max_scroll = (end - width + 2.0).max(0.0);
    let mut scroll = previous.clamp(0.0, max_scroll);
    if caret < scroll {
        scroll = caret;
    } else if caret > scroll + width - 2.0 {
        scroll = caret - width + 2.0;
    }
    scroll.clamp(0.0, max_scroll)
}

fn request_styled_layout(
    styled: &mut StyledText,
    is_multiline: bool,
    window: &mut Window,
    cx: &mut App,
) -> LayoutId {
    if is_multiline {
        return <StyledText as Element>::request_layout(styled, None, None, window, cx).0;
    }
    window.with_text_style(
        Some(TextStyleRefinement {
            white_space: Some(WhiteSpace::Nowrap),
            ..Default::default()
        }),
        |window| <StyledText as Element>::request_layout(styled, None, None, window, cx).0,
    )
}

fn prepaint_styled(
    styled: &mut StyledText,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let mut state = ();
    <StyledText as Element>::prepaint(styled, None, None, bounds, &mut state, window, cx);
}

struct Marks {
    cursor: usize,
    selection: std::ops::Range<usize>,
    placeholder: bool,
}

fn prepaint_marks(
    layout: &TextLayout,
    text: &str,
    marks: Marks,
    theme: Theme,
) -> (Option<PaintQuad>, Vec<PaintQuad>) {
    let Marks {
        cursor,
        selection,
        placeholder,
    } = marks;
    let line_height = layout.line_height();
    let cursor = if placeholder || !selection.is_empty() {
        None
    } else {
        layout
            .position_for_index(cursor.min(text.len()))
            .map(|position| {
                fill(
                    Bounds::new(position, size(px(1.0), line_height)),
                    theme.palette.text,
                )
            })
    };
    let rects = if placeholder {
        Vec::new()
    } else {
        selection_rects(
            layout,
            text,
            selection,
            (line_height, theme.palette.selection.opacity(0.35)),
        )
    };
    (cursor, rects)
}

impl Element for TextInputElement {
    type RequestLayoutState = RequestLayout;
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let theme = Theme::current(cx);
        let input = self.input.read(cx);
        let style = window.text_style();
        let is_multiline = input.editor.is_multiline();
        let is_placeholder = input.editor.text().is_empty();
        let display_text = if is_placeholder {
            input.placeholder.clone()
        } else {
            SharedString::from(input.editor.text())
        };
        let colour: Hsla = if is_placeholder {
            theme.palette.muted_text.into()
        } else {
            theme.palette.text.into()
        };
        let font = style.font();
        let runs = if display_text.is_empty() {
            Vec::new()
        } else {
            vec![TextRun {
                len: display_text.len(),
                font,
                color: colour,
                background_color: None,
                underline: None,
                strikethrough: None,
            }]
        };
        let mut styled = StyledText::new(display_text.clone()).with_runs(runs);
        let styled_layout_id = request_styled_layout(&mut styled, is_multiline, window, cx);
        let mut container_style = Style::default();
        container_style.size.width = relative(1.).into();
        let layout_id = window.request_layout(container_style, [styled_layout_id], cx);
        (
            layout_id,
            RequestLayout {
                styled,
                display_text,
                is_placeholder,
                is_multiline,
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        prepaint_styled(&mut request_layout.styled, bounds, window, cx);
        let theme = Theme::current(cx);
        let (cursor_byte, selection, text, previous_scroll) = {
            let input = self.input.read(cx);
            (
                input.editor.cursor(),
                input.editor.selection(),
                SharedString::from(input.editor.text()),
                input.scroll_x,
            )
        };
        let is_placeholder = request_layout.is_placeholder;
        let is_multiline = request_layout.is_multiline;
        let scroll_x = if is_multiline || is_placeholder {
            0.0
        } else {
            let layout = request_layout.styled.layout().clone();
            horizontal_scroll(&layout, &text, cursor_byte, (bounds, previous_scroll))
        };
        if scroll_x > 0.0 {
            let shifted = Bounds::new(
                gpui::point(bounds.origin.x - px(scroll_x), bounds.origin.y),
                bounds.size,
            );
            prepaint_styled(&mut request_layout.styled, shifted, window, cx);
        }
        let layout = request_layout.styled.layout().clone();
        let (cursor, rects) = prepaint_marks(
            &layout,
            &text,
            Marks {
                cursor: cursor_byte,
                selection,
                placeholder: is_placeholder,
            },
            theme,
        );
        Prepaint {
            cursor,
            selection: rects,
            display_text: request_layout.display_text.clone(),
            is_placeholder,
            scroll_x,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for quad in prepaint.selection.drain(..) {
                window.paint_quad(quad);
            }
            let mut styled_state = ();
            let mut styled_prepaint = ();
            <StyledText as Element>::paint(
                &mut request_layout.styled,
                None,
                None,
                bounds,
                &mut styled_state,
                &mut styled_prepaint,
                window,
                cx,
            );
            if focus_handle.is_focused(window)
                && let Some(cursor) = prepaint.cursor.take()
            {
                window.paint_quad(cursor);
            }
        });
        let layout = request_layout.styled.layout().clone();
        let cache = CachedLayout {
            text: prepaint.display_text.clone(),
            placeholder: prepaint.is_placeholder,
            layout,
        };
        let scroll_x = prepaint.scroll_x;
        self.input.update(cx, |input, _| {
            input.last_layout = Some(cache);
            input.last_bounds = Some(bounds);
            input.scroll_x = scroll_x;
        });
    }
}
