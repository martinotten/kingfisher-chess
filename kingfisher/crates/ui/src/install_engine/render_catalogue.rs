//! Catalogue list, download progress and permission controls.

use gpui::{Context, Stateful, div, prelude::*, px};
use kingfisher_app::install_engine::EngineEntry;

use super::view_state::EnginePaint;
use super::{DownloadView, InstallEngineEvent, InstallEngineView};
use crate::apply_theme::{Button, ButtonKind, Checkbox, progress_bar};
use crate::translate_text::{Language, tr, tr_args};

fn entry_title(entry: &EngineEntry) -> String {
    if entry.version.is_empty() {
        entry.name.clone()
    } else {
        format!("{} {}", entry.name, entry.version)
    }
}

fn format_bytes(bytes: u64) -> String {
    let mib = bytes as f64 / (1024.0 * 1024.0);
    if mib >= 1.0 {
        format!("{mib:.1} MB")
    } else {
        let kib = bytes as f64 / 1024.0;
        format!("{kib:.1} KB")
    }
}

fn entry_meta(entry: &EngineEntry, language: Language) -> String {
    let mut parts = Vec::new();
    if let Some(elo) = entry.elo {
        parts.push(tr_args!(
            language,
            "engines.catalogue.elo",
            "elo" => elo.to_string()
        ));
    }
    if let Some(size) = entry.download_size {
        parts.push(tr_args!(
            language,
            "engines.catalogue.size",
            "size" => format_bytes(size)
        ));
    }
    parts.join(" · ")
}

struct EntryView<'a> {
    index: usize,
    entry: &'a EngineEntry,
    paint: EnginePaint,
}

fn entry_info(title: String, meta: String, paint: EnginePaint) -> gpui::Div {
    let theme = paint.theme;
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .min_w_0()
        .child(
            div()
                .truncate()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.text)
                .child(title),
        )
        .child(
            div()
                .truncate()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(meta),
        )
}

impl InstallEngineView {
    fn render_entry(&self, target: &EntryView<'_>, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let theme = target.paint.theme;
        let language = target.paint.language;
        let active = self
            .state
            .download
            .as_ref()
            .is_some_and(|download| download.active);
        let installed = self.state.catalogue.is_installed(target.index);
        let enabled = self.state.network_allowed && !active && !installed;
        let (label, kind) = if installed {
            (
                tr!(language, "engines.catalogue.installed"),
                ButtonKind::Secondary,
            )
        } else {
            (
                tr!(language, "engines.catalogue.download"),
                ButtonKind::Primary,
            )
        };
        let title = entry_title(target.entry);
        let meta = entry_meta(target.entry, language);
        let title_for_aria = title.clone();
        let index = target.index;
        let debug_id = format!("engine-catalogue-entry-{index}");
        let download = Button::new(format!("engine-download-{index}"), label, kind)
            .disabled(!enabled)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.emit(InstallEngineEvent::Download(index), cx);
            }))
            .render(cx);
        div()
            .id(("engine-catalogue-entry", index))
            .debug_selector(move || debug_id)
            .role(gpui::Role::ListItem)
            .aria_label(title_for_aria)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .p(px(theme.spacing.sm))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .child(entry_info(title, meta, target.paint))
            .child(download)
    }

    fn download_progress(
        &self,
        download: &DownloadView,
        paint: EnginePaint,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = paint.theme;
        let total = download
            .total
            .map(format_bytes)
            .unwrap_or_else(|| "?".to_owned());
        let label = tr_args!(
            paint.language,
            "engines.download.progress",
            "name" => download.name.clone(),
            "received" => format_bytes(download.received),
            "total" => total
        );
        let mut boxed = div()
            .id("engine-download")
            .debug_selector(|| "engine-download".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .id("engine-download-progress")
                    .debug_selector(|| "engine-download-progress".to_owned())
                    .w_full()
                    .child(progress_bar(
                        cx,
                        "engine-download-progress-bar",
                        label,
                        download.fraction(),
                    )),
            );
        if download.active {
            let cancel = Button::new(
                "engine-download-cancel",
                tr!(paint.language, "engines.download.cancel"),
                ButtonKind::Secondary,
            )
            .on_click(cx.listener(|view, _, _, cx| {
                view.emit(InstallEngineEvent::CancelDownload, cx);
            }))
            .render(cx);
            boxed = boxed.child(div().flex().justify_end().child(cancel));
        }
        boxed
    }

    fn download_status(
        &self,
        download: &DownloadView,
        paint: EnginePaint,
    ) -> Option<Stateful<gpui::Div>> {
        let theme = paint.theme;
        if let Some(problem) = &download.failure {
            return Some(
                div()
                    .id("engine-download-failure")
                    .debug_selector(|| "engine-download-failure".to_owned())
                    .role(gpui::Role::Alert)
                    .aria_label(format!("{} {}", problem.message, problem.action))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(theme.text.sm))
                            .text_color(theme.palette.danger)
                            .child(problem.message.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(theme.text.xs))
                            .text_color(theme.palette.text)
                            .child(problem.action),
                    ),
            );
        }
        let message = download.message.as_ref()?;
        Some(
            div()
                .id("engine-download-result")
                .debug_selector(|| "engine-download-result".to_owned())
                .role(gpui::Role::Status)
                .aria_label(message.clone())
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(message.clone()),
        )
    }

    fn render_download(
        &self,
        download: &DownloadView,
        paint: EnginePaint,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        self.download_progress(download, paint, cx)
            .children(self.download_status(download, paint))
    }

    fn render_catalogue_head(&self, paint: EnginePaint, cx: &mut Context<Self>) -> gpui::Div {
        let language = paint.language;
        let allowed = self.state.network_allowed;
        let weak = cx.weak_entity();
        let network = Checkbox::new(
            "engine-network-allowed",
            tr!(language, "engines.network.allow"),
            allowed,
        )
        .on_toggle(move |next, _, app| {
            drop(weak.update(app, |view, cx| {
                view.emit(InstallEngineEvent::SetNetworkAllowed(next), cx);
            }));
        })
        .render(cx);
        let load_label = if self.state.catalogue.loaded {
            tr!(language, "engines.catalogue.reload")
        } else {
            tr!(language, "engines.catalogue.load")
        };
        let load = Button::new("engine-catalogue-load", load_label, ButtonKind::Secondary)
            .disabled(!allowed || self.state.catalogue.loading)
            .on_click(cx.listener(|view, _, _, cx| {
                view.emit(InstallEngineEvent::LoadCatalogue, cx);
            }))
            .render(cx);
        div()
            .flex()
            .flex_col()
            .gap(px(paint.theme.spacing.sm))
            .w_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(paint.theme.spacing.sm))
                    .w_full()
                    .child(
                        div()
                            .text_size(px(paint.theme.text.sm))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(tr!(language, "engines.catalogue.title")),
                    )
                    .child(load),
            )
            .child(network)
    }

    fn render_catalogue_notice(&self, paint: EnginePaint) -> Option<Stateful<gpui::Div>> {
        let theme = paint.theme;
        let problem = self.state.catalogue.failure.as_ref()?;
        Some(
            div()
                .id("engine-catalogue-failure")
                .debug_selector(|| "engine-catalogue-failure".to_owned())
                .role(gpui::Role::Alert)
                .aria_label(format!("{} {}", problem.message, problem.action))
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .p(px(theme.spacing.sm))
                .rounded(px(theme.radius.sm))
                .border_1()
                .border_color(theme.palette.danger)
                .bg(theme.palette.danger_surface)
                .child(
                    div()
                        .text_size(px(theme.text.sm))
                        .text_color(theme.palette.danger)
                        .child(problem.message.clone()),
                )
                .child(
                    div()
                        .text_size(px(theme.text.xs))
                        .text_color(theme.palette.text)
                        .child(problem.action),
                ),
        )
    }

    fn render_catalogue_state(&self, paint: EnginePaint) -> Vec<Stateful<gpui::Div>> {
        let theme = paint.theme;
        let language = paint.language;
        let mut items = Vec::new();
        if !self.state.network_allowed {
            items.push(
                div()
                    .id("engine-network-disabled")
                    .debug_selector(|| "engine-network-disabled".to_owned())
                    .role(gpui::Role::Status)
                    .aria_label(tr!(language, "engines.network.disabled"))
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "engines.network.disabled")),
            );
        }
        if self.state.catalogue.loading {
            let label = tr!(language, "engines.catalogue.loading");
            items.push(
                div()
                    .id("engine-catalogue-loading")
                    .debug_selector(|| "engine-catalogue-loading".to_owned())
                    .role(gpui::Role::Status)
                    .aria_label(label)
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(label),
            );
        }
        if self.state.catalogue.loaded && self.state.catalogue.entries.is_empty() {
            items.push(
                div()
                    .id("engine-catalogue-empty")
                    .debug_selector(|| "engine-catalogue-empty".to_owned())
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "engines.catalogue.empty")),
            );
        }
        items
    }

    pub(super) fn render_catalogue(
        &self,
        paint: EnginePaint,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = paint.theme;
        let mut section = div()
            .id("engine-catalogue")
            .debug_selector(|| "engine-catalogue".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .pt(px(theme.spacing.sm))
            .border_t_1()
            .border_color(theme.palette.border)
            .child(self.render_catalogue_head(paint, cx))
            .children(self.render_catalogue_state(paint))
            .children(self.render_catalogue_notice(paint));
        for (index, entry) in self.state.catalogue.entries.iter().enumerate() {
            section = section.child(self.render_entry(
                &EntryView {
                    index,
                    entry,
                    paint,
                },
                cx,
            ));
        }
        if let Some(download) = &self.state.download {
            section = section.child(self.render_download(download, paint, cx));
        }
        section
    }
}
