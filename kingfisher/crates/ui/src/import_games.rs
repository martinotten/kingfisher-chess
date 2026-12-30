//! Progress and result view for importing PGN games.

#[cfg(test)]
mod tests;

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    App, ClickEvent, Context, IntoElement, Render, Role, Stateful, Window, div, prelude::*, px,
};
use kingfisher_app::import_games::{
    Damage, DamageKind, ImportGamesError, ImportGamesState, ImportPhase, ImportProgress,
    ImportSummary,
};

use crate::apply_theme::{Button, ButtonKind, Theme, progress_bar};
use crate::translate_text::{Language, format_integer, format_number, tr, tr_args, tr_plural};

/// Events reported by the import progress view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportGamesEvent {
    /// The user cancelled the running import.
    Cancel,
}

type Handler = Rc<dyn Fn(ImportGamesEvent, &mut App)>;

#[derive(Clone, Copy)]
struct ViewLook {
    language: Language,
    theme: Theme,
}

/// Displays the state of one import flow.
pub struct ImportGamesView {
    state: ImportGamesState,
    started: Option<(u64, Instant)>,
    total_bytes: Option<u64>,
    handler: Option<Handler>,
}

impl ImportGamesView {
    /// Creates an idle import view.
    pub fn new() -> Self {
        Self {
            state: ImportGamesState::default(),
            started: None,
            total_bytes: None,
            handler: None,
        }
    }

    /// Sets the callback receiving view events.
    pub fn set_event_handler(&mut self, handler: impl Fn(ImportGamesEvent, &mut App) + 'static) {
        self.handler = Some(Rc::new(handler));
    }

    /// Shows the current state of its import flow.
    pub fn set_state(&mut self, state: ImportGamesState, cx: &mut Context<Self>) {
        let generation = state.generation();
        if state.is_running() {
            if self.started.is_none_or(|(old, _)| old != generation) {
                self.started = Some((generation, Instant::now()));
                self.total_bytes = source_total(&state);
            }
        } else if self.started.is_some_and(|(old, _)| old == generation) {
            self.started = None;
            if self.total_bytes == Some(0) {
                self.total_bytes = None;
            }
        }
        self.state = state;
        cx.notify();
    }

    /// The import state currently shown.
    pub fn state(&self) -> &ImportGamesState {
        &self.state
    }

    /// Whether an import is running.
    pub fn is_running(&self) -> bool {
        self.state.is_running()
    }

    fn emit(&self, event: ImportGamesEvent, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(event, cx);
        }
    }

    fn render_progress(
        &self,
        look: ViewLook,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        let import = &self.state;
        if import.is_running() {
            return Some(self.running_block(look, import.progress(), cx));
        }
        if let Some(summary) = import.summary() {
            return Some(summary_block(
                look.language,
                look.theme,
                summary,
                import.damaged(),
            ));
        }
        import
            .error()
            .map(|error| error_block(look.language, look.theme, error))
    }

    fn running_block(
        &self,
        look: ViewLook,
        progress: ImportProgress,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let (details, fraction) = self.progress_details(look.language, progress);
        let theme = look.theme;
        let cancel = Button::new(
            "manage-cancel-import",
            tr!(look.language, "manage.cancel"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit(ImportGamesEvent::Cancel, cx);
        }))
        .render(cx);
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
            .child(cancel)
    }

    fn progress_details(&self, language: Language, progress: ImportProgress) -> (String, f32) {
        let elapsed = self
            .started
            .map_or(0.0, |(_, start)| start.elapsed().as_secs_f64());
        let rate = if elapsed > 0.0 {
            progress.games as f64 / elapsed
        } else {
            0.0
        };
        let remaining = remaining_time(self.total_bytes, progress, elapsed, rate);
        let mut details = progress_text(language, progress, rate);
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
        let fraction = self.total_bytes.map_or(0.0, |total| {
            if total > 0 {
                progress.bytes_read as f32 / total as f32
            } else {
                0.0
            }
        });
        (details, fraction)
    }
}

impl Default for ImportGamesView {
    fn default() -> Self {
        Self::new()
    }
}

impl Render for ImportGamesView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = ViewLook {
            language: Language::current(cx),
            theme: Theme::current(cx),
        };
        self.render_progress(look, cx)
            .unwrap_or_else(|| div().id("manage-import-idle"))
    }
}

fn remaining_time(
    total: Option<u64>,
    progress: ImportProgress,
    elapsed: f64,
    rate: f64,
) -> Option<Duration> {
    let total = total?;
    if progress.bytes_read >= total || rate <= 0.0 {
        return None;
    }
    let bytes_per_sec = progress.bytes_read as f64 / elapsed;
    (bytes_per_sec > 0.0)
        .then(|| Duration::from_secs_f64((total - progress.bytes_read) as f64 / bytes_per_sec))
}

fn progress_text(language: Language, progress: ImportProgress, rate: f64) -> String {
    let phase = match progress.phase {
        ImportPhase::Reading => tr!(language, "manage.import.phase_reading"),
        ImportPhase::Sorting => tr!(language, "manage.import.phase_sorting"),
    };
    tr_args!(
        language,
        "manage.import.progress",
        "phase" => phase,
        "games" => format_integer(language, progress.games.min(i64::MAX as u64) as i64),
        "rate" => format_number(language, rate, 0),
        "damaged" => format_integer(language, progress.damaged_games.min(i64::MAX as u64) as i64)
    )
}

fn summary_block(
    language: Language,
    theme: Theme,
    summary: ImportSummary,
    damaged: &[Damage],
) -> Stateful<gpui::Div> {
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
    for damage in damaged.iter().take(5) {
        block = block.child(damage_line(language, theme, damage));
    }
    if summary.damaged_games > 0 {
        block = block.child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(tr!(language, "manage.import.damaged_hint")),
        );
    }
    block
}

fn damage_line(language: Language, theme: Theme, damage: &Damage) -> gpui::Div {
    let kind = match damage.kind {
        DamageKind::InvalidFen => tr!(language, "manage.damage.invalid_fen"),
        DamageKind::UnsupportedVariant => tr!(language, "manage.damage.unsupported_variant"),
        DamageKind::IllegalMove => tr!(language, "manage.damage.illegal_move"),
        DamageKind::UnterminatedComment => tr!(language, "manage.damage.unterminated_comment"),
        DamageKind::TooLarge => tr!(language, "manage.damage.too_large"),
    };
    div()
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.muted_text)
        .child(tr_args!(
            language,
            "manage.damage.line",
            "game" => format_integer(language, damage.game.min(i64::MAX as u64) as i64),
            "kind" => kind,
            "source" => damage.source.to_string_lossy().to_string()
        ))
}

fn error_block(language: Language, theme: Theme, error: &ImportGamesError) -> Stateful<gpui::Div> {
    div()
        .id("manage-import-error")
        .debug_selector(|| "manage-import-error".to_owned())
        .role(Role::Alert)
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.danger)
        .child(tr_args!(
            language,
            "manage.import.error",
            "detail" => error.to_string()
        ))
}

fn source_total(state: &ImportGamesState) -> Option<u64> {
    let request = state.request()?;
    Some(
        request
            .sources
            .iter()
            .filter_map(|path| std::fs::metadata(path).ok().map(|meta| meta.len()))
            .sum(),
    )
}

fn format_duration(language: Language, duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds >= 60 {
        tr_args!(
            language,
            "manage.time.minutes",
            "minutes" => format_integer(language, (seconds / 60).min(i64::MAX as u64) as i64),
            "seconds" => format_integer(language, (seconds % 60).min(i64::MAX as u64) as i64)
        )
    } else {
        tr_args!(
            language,
            "manage.time.seconds",
            "seconds" => format_integer(language, seconds.min(i64::MAX as u64) as i64)
        )
    }
}
