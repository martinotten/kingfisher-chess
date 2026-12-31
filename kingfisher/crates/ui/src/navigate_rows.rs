//! Keyboard steps through the rows of a list, and scrolling to the chosen row.

use gpui::{ListState, Pixels};

/// Which rows a list was last told about.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ShownRows {
    /// The search that found the rows.
    pub(crate) search: u64,
    pub(crate) count: usize,
}

/// Tells `list` about its new rows.
///
/// More rows of the same search join at the end and leave the place alone;
/// rows that went away leave from the end, because all rows are equally high.
/// The rows of another search start at the top, and so do the first rows of a
/// search whose empty list was already drawn.
pub(crate) fn show_rows(list: &ListState, shown: &mut ShownRows, next: ShownRows) {
    if next.search != shown.search || shown.count == 0 {
        list.reset(next.count);
    } else if next.count != shown.count {
        let kept = next.count.min(shown.count);
        list.splice(kept..shown.count, next.count - kept);
    }
    *shown = next;
}

/// Rows that Page Up and Page Down move at once.
const PAGE: usize = 10;

/// The row that `key` moves to from `current`, or `None` for other keys.
///
/// Without a current row, any step starts at the first row.
pub(crate) fn target_row(key: &str, current: Option<usize>, len: usize) -> Option<usize> {
    let last = len.checked_sub(1)?;
    let step = |forward: &dyn Fn(usize) -> usize| current.map_or(0, forward).min(last);
    match key {
        "down" => Some(step(&|row| row.saturating_add(1))),
        "up" => Some(step(&|row| row.saturating_sub(1))),
        "pagedown" => Some(step(&|row| row.saturating_add(PAGE))),
        "pageup" => Some(step(&|row| row.saturating_sub(PAGE))),
        "home" => Some(0),
        "end" => Some(last),
        _ => None,
    }
}

/// Scrolls `list` until the row at `index` is visible.
///
/// The list forgets the height of rows it has not drawn yet and counts them as
/// empty, so a jump would end after about one page. `row_height` stands in for
/// the unknown heights.
pub(crate) fn reveal_row(list: &ListState, index: usize, row_height: Pixels) {
    list.clone()
        .with_uniform_item_height(row_height)
        .scroll_to_reveal_item(index);
}

#[cfg(test)]
mod tests {
    use gpui::{
        Context, IntoElement, ListAlignment, ParentElement as _, Render, Styled as _,
        TestAppContext, Window, div, list, px,
    };

    use super::*;

    #[test]
    fn keys_move_through_the_rows_and_stop_at_both_ends() {
        for (key, from, to) in [
            ("down", 3, Some(4)),
            ("down", 29, Some(29)),
            ("up", 3, Some(2)),
            ("up", 0, Some(0)),
            ("pagedown", 3, Some(13)),
            ("pagedown", 25, Some(29)),
            ("pageup", 13, Some(3)),
            ("pageup", 4, Some(0)),
            ("home", 3, Some(0)),
            ("end", 3, Some(29)),
            ("enter", 3, None),
        ] {
            assert_eq!(target_row(key, Some(from), 30), to, "{key} from {from}");
        }
    }

    #[test]
    fn the_first_step_chooses_the_first_row_and_an_empty_list_has_none() {
        for key in ["down", "up", "pagedown", "pageup"] {
            assert_eq!(target_row(key, None, 30), Some(0), "{key}");
            assert_eq!(target_row(key, None, 0), None, "{key}");
        }
        assert_eq!(target_row("down", Some(40), 30), Some(29));
    }

    const ROWS: usize = 300;
    const HEIGHT: Pixels = px(20.0);

    struct LongList(ListState);

    impl Render for LongList {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().h(px(100.0)).w(px(100.0)).child(
                list(self.0.clone(), |_, _, _| {
                    div().h(HEIGHT).w_full().into_any_element()
                })
                .size_full(),
            )
        }
    }

    #[gpui::test]
    async fn more_rows_keep_the_place_and_another_search_starts_at_the_top(
        cx: &mut TestAppContext,
    ) {
        let state = ListState::new(0, ListAlignment::Top, HEIGHT);
        let shown_list = state.clone();
        let (view, cx) = cx.add_window_view(|_, _| LongList(shown_list));
        let mut shown = ShownRows::default();
        let mut show = |search, count| {
            show_rows(&state, &mut shown, ShownRows { search, count });
            view.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
            (state.item_count(), state.logical_scroll_top().item_ix)
        };
        assert_eq!(show(1, 100), (100, 0));
        reveal_row(&state, 99, HEIGHT);
        let place = show(1, 100).1;
        assert!(place > 90, "{place}");
        assert_eq!(show(1, 200), (200, place));
        assert_eq!(show(2, 200), (200, 0));
        reveal_row(&state, 99, HEIGHT);
        let place = show(2, 200).1;
        assert_eq!(show(2, 199), (199, place), "a row went away");
        assert_eq!(show(2, 0), (0, 0));
        // A drawn list without rows takes its place for the end of the list.
        assert_eq!(show(3, 0), (0, 0));
        assert_eq!(show(3, 100), (100, 0), "the first rows arrived late");
    }

    #[gpui::test]
    async fn rows_far_outside_the_drawn_part_are_reached(cx: &mut TestAppContext) {
        let state = ListState::new(ROWS, ListAlignment::Top, HEIGHT);
        let shown = state.clone();
        let (view, cx) = cx.add_window_view(|_, _| LongList(shown));
        for index in [ROWS - 1, 0, 150] {
            reveal_row(&state, index, HEIGHT);
            view.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
            let row = state.bounds_for_item(index).expect("the row is drawn");
            let area = state.viewport_bounds();
            assert!(row.top() >= area.top() && row.bottom() <= area.bottom());
        }
    }
}
