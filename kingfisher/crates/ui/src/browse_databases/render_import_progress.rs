use std::time::Duration;

use gpui::{ClickEvent, Context, Role, Stateful, div, prelude::*, px};
use kingfisher_app::browse_databases::{
    DatabaseDamageKind, DatabaseImportPhase, ManageDatabasesState,
};

use crate::apply_theme::{Button, ButtonKind, Theme, progress_bar};
use crate::translate_text::{Language, format_integer, format_number, tr, tr_args, tr_plural};

use super::format_database_labels::format_duration;
use super::{ManageDatabasesEvent, ManageDatabasesView};

impl ManageDatabasesView {
    pub(super) fn render_import_progress(
        &self,
        language: Language,
        state: &ManageDatabasesState,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        let import = state.import();
        let theme = Theme::current(cx);
        if import.is_running() {
            let progress = import.progress();
            let elapsed = self
                .import_started
                .map_or(0.0, |(_, start)| start.elapsed().as_secs_f64());
            let rate = if elapsed > 0.0 {
                progress.games as f64 / elapsed
            } else {
                0.0
            };
            let remaining = self.import_total_bytes.and_then(|total| {
                if progress.bytes_read >= total || rate <= 0.0 {
                    None
                } else {
                    let bytes_per_sec = progress.bytes_read as f64 / elapsed;
                    (bytes_per_sec > 0.0).then(|| {
                        Duration::from_secs_f64(
                            (total - progress.bytes_read) as f64 / bytes_per_sec,
                        )
                    })
                }
            });
            let phase = match progress.phase {
                DatabaseImportPhase::Reading => tr!(language, "manage.import.phase_reading"),
                DatabaseImportPhase::Sorting => tr!(language, "manage.import.phase_sorting"),
            };
            let mut details = tr_args!(
                language,
                "manage.import.progress",
                "phase" => phase,
                "games" => format_integer(language, progress.games.min(i64::MAX as u64) as i64),
                "rate" => format_number(language, rate, 0),
                "damaged" => format_integer(language, progress.damaged_games.min(i64::MAX as u64) as i64)
            );
            if let Some(remaining) = remaining {
                details = format!(
                    "{details} {}",
                    tr_args!(
                        language,
                        "manage.import.remaining",
                        "time" => format_duration(language, remaining)
                    )
                );
            }
            let fraction = self.import_total_bytes.map_or(0.0, |total| {
                if total > 0 {
                    progress.bytes_read as f32 / total as f32
                } else {
                    0.0
                }
            });
            let cancel = Button::new(
                "manage-cancel-import",
                tr!(language, "manage.cancel"),
                ButtonKind::Secondary,
            )
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.emit(ManageDatabasesEvent::CancelRunning, cx);
            }))
            .render(cx);
            return Some(
                div()
                    .id("manage-import-progress")
                    .debug_selector(|| "manage-import-progress".to_owned())
                    .role(Role::Status)
                    .aria_label(details.clone())
                    .flex()
                    .flex_col()
                    .gap(px(theme.spacing.xs))
                    .w_full()
                    .min_w_0()
                    .child(progress_bar(cx, "manage-import-bar", details, fraction))
                    .child(cancel),
            );
        }
        if let Some(summary) = import.summary() {
            let damaged_label = tr_plural!(
                language,
                "manage.import.damaged.one",
                "manage.import.damaged.other",
                summary.damaged_games
            );
            let text = tr_args!(
                language,
                "manage.import.summary",
                "games" => format_integer(language, summary.games.min(i64::MAX as u64) as i64),
                "skipped" => format_integer(language, summary.skipped_games.min(i64::MAX as u64) as i64),
                "damaged" => damaged_label
            );
            let mut block = div()
                .id("manage-import-summary")
                .debug_selector(|| "manage-import-summary".to_owned())
                .role(Role::Status)
                .aria_label(text.clone())
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .w_full()
                .min_w_0()
                .p(px(theme.spacing.sm))
                .rounded(px(theme.radius.sm))
                .border_1()
                .border_color(theme.palette.border)
                .bg(theme.palette.panel)
                .child(
                    div()
                        .text_size(px(theme.text.sm))
                        .text_color(theme.palette.text)
                        .child(text),
                );
            for damage in import.damaged().iter().take(5) {
                let kind = match damage.kind {
                    DatabaseDamageKind::InvalidFen => tr!(language, "manage.damage.invalid_fen"),
                    DatabaseDamageKind::UnsupportedVariant => {
                        tr!(language, "manage.damage.unsupported_variant")
                    }
                    DatabaseDamageKind::IllegalMove => tr!(language, "manage.damage.illegal_move"),
                    DatabaseDamageKind::UnterminatedComment => {
                        tr!(language, "manage.damage.unterminated_comment")
                    }
                    DatabaseDamageKind::TooLarge => tr!(language, "manage.damage.too_large"),
                };
                let line = tr_args!(
                    language,
                    "manage.damage.line",
                    "game" => format_integer(language, damage.game.min(i64::MAX as u64) as i64),
                    "kind" => kind,
                    "source" => damage.source.to_string_lossy().to_string()
                );
                block = block.child(
                    div()
                        .text_size(px(theme.text.xs))
                        .text_color(theme.palette.muted_text)
                        .child(line),
                );
            }
            if summary.damaged_games > 0 {
                block = block.child(
                    div()
                        .text_size(px(theme.text.xs))
                        .text_color(theme.palette.muted_text)
                        .child(tr!(language, "manage.import.damaged_hint")),
                );
            }
            return Some(block);
        }
        None
    }
}
