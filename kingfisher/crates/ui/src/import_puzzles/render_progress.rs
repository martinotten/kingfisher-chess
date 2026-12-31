//! What a running import shows: the download first, then the stored puzzles.

use gpui::{Context, Div, IntoElement, Role, Stateful, div, prelude::*, px};
use kingfisher_app::import_puzzles::{ImportAction, ImportProgress, ImportSnapshot, ListDownload};

use super::ImportPuzzlesView;
use crate::apply_theme::{Button, ButtonKind, Theme, progress_bar};
use crate::translate_text::{Language, format_number, tr, tr_args};

const MEGABYTE: f64 = 1024.0 * 1024.0;

pub(super) fn render_progress(
    snapshot: &ImportSnapshot,
    language: Language,
    cx: &mut Context<ImportPuzzlesView>,
) -> impl IntoElement {
    let theme = Theme::current(cx);
    let cancel = Button::new(
        "import-cancel",
        tr!(language, "import.cancel"),
        ButtonKind::Secondary,
    )
    .on_click(cx.listener(|view, _, _, cx| view.dispatch(ImportAction::Cancel, cx)))
    .render(cx);
    let (bar, invalid) = match snapshot.download {
        Some(download) => (download_bar(language, download, cx), None),
        None => (
            store_bar(language, snapshot.progress, cx),
            Some(render_skipped(language, snapshot.progress, cx)),
        ),
    };
    div()
        .id("import-running")
        .flex()
        .flex_col()
        .items_start()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w_0()
        .child(bar)
        .children(invalid)
        .child(cancel)
}

fn download_bar(
    language: Language,
    download: ListDownload,
    cx: &mut Context<ImportPuzzlesView>,
) -> Stateful<Div> {
    let received = megabytes(language, download.received);
    let label = match download.total {
        Some(total) => tr_args!(
            language,
            "import.download.progress",
            "received" => received,
            "total" => megabytes(language, total)
        ),
        None => tr_args!(language, "import.download.received", "received" => received),
    };
    let total = download.total.unwrap_or_default();
    progress_bar(
        cx,
        "import-progress",
        label,
        fraction(download.received, total),
    )
}

fn store_bar(
    language: Language,
    progress: ImportProgress,
    cx: &mut Context<ImportPuzzlesView>,
) -> Stateful<Div> {
    let label = tr_args!(
        language,
        "import.progress.label",
        "puzzles" => format_number(language, progress.puzzles as f64, 0),
        "megabytes" => megabytes(language, progress.bytes_read)
    );
    let done = fraction(progress.bytes_read, progress.source_bytes);
    progress_bar(cx, "import-progress", label, done)
}

fn render_skipped(
    language: Language,
    progress: ImportProgress,
    cx: &mut Context<ImportPuzzlesView>,
) -> Stateful<Div> {
    let theme = Theme::current(cx);
    let label = tr_args!(
        language,
        "import.progress.invalid",
        "count" => progress.invalid_lines.to_string()
    );
    div()
        .id("import-progress-text")
        .role(Role::Group)
        .aria_label(label.clone())
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.text)
        .child(label)
}

fn megabytes(language: Language, bytes: u64) -> String {
    format_number(language, bytes as f64 / MEGABYTE, 1)
}

/// The bar stays empty while the whole is unknown.
fn fraction(part: u64, whole: u64) -> f32 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64) as f32
    }
}
