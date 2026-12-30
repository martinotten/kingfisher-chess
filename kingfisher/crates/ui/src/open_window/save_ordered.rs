//! Ordered writes of remembered settings and the values they carry.

use gpui::Context;
use kingfisher_app::allow_network::save_enabled;
use kingfisher_app::remember_choice::{Next, SaveInOrder, StoreError, Write};
use kingfisher_app::remember_window::{WindowPlacement, save as save_window_placement};
use kingfisher_app::save_game::AutoSaveSetting;

use super::report_problems::{job_failure_problem, store_write_problem};
use super::{JobFailure, Workspace};
use crate::translate_text::Language;

/// One ordered writer per stored value owned by the window shell.
pub(super) struct OrderedSaves {
    permission: SaveInOrder<bool>,
    auto_save: SaveInOrder<AutoSaveSetting>,
    placement: SaveInOrder<WindowPlacement>,
    sidebar: SaveInOrder<bool>,
}

impl OrderedSaves {
    pub(super) fn new() -> Self {
        Self {
            permission: SaveInOrder::new(),
            auto_save: SaveInOrder::new(),
            placement: SaveInOrder::new(),
            sidebar: SaveInOrder::new(),
        }
    }

    pub(super) fn is_settled(&self) -> bool {
        self.permission.is_settled()
            && self.auto_save.is_settled()
            && self.placement.is_settled()
            && self.sidebar.is_settled()
    }

    fn permission(&mut self) -> &mut SaveInOrder<bool> {
        &mut self.permission
    }

    fn auto_save(&mut self) -> &mut SaveInOrder<AutoSaveSetting> {
        &mut self.auto_save
    }

    fn placement(&mut self) -> &mut SaveInOrder<WindowPlacement> {
        &mut self.placement
    }

    fn sidebar(&mut self) -> &mut SaveInOrder<bool> {
        &mut self.sidebar
    }
}

impl Workspace {
    pub(super) fn save_permission_in_order(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if let Some(write) = self.saves.permission.save(enabled) {
            self.start_permission_write(write, cx);
        }
    }

    pub(super) fn save_auto_save_in_order(
        &mut self,
        setting: AutoSaveSetting,
        cx: &mut Context<Self>,
    ) {
        if let Some(write) = self.saves.auto_save.save(setting) {
            self.start_auto_save_write(write, cx);
        }
    }

    pub(super) fn save_placement_in_order(
        &mut self,
        placement: WindowPlacement,
        cx: &mut Context<Self>,
    ) {
        if let Some(write) = self.saves.placement.save(placement) {
            self.start_placement_write(write, cx);
        }
    }

    pub(super) fn save_sidebar_in_order(&mut self, visible: bool, cx: &mut Context<Self>) {
        if let Some(write) = self.saves.sidebar.save(visible) {
            self.start_sidebar_write(write, cx);
        }
    }

    pub(super) fn start_engine_write(
        &mut self,
        write: kingfisher_app::remember_choice::Write<
            kingfisher_app::install_engine::InstalledEngines,
        >,
        cx: &mut Context<Self>,
    ) {
        let (attempted, value) = split_attempted(write);
        let choices = self.choices();
        self.spawn_job(
            cx,
            move || value.save(choices.as_ref()),
            move |workspace, result, cx| {
                workspace.finish_engine_write(result, &attempted, cx);
            },
        );
    }

    fn finish_engine_write(
        &mut self,
        result: Result<Result<(), StoreError>, JobFailure>,
        attempted: &kingfisher_app::install_engine::InstalledEngines,
        cx: &mut Context<Self>,
    ) {
        let succeeded = self.report_save_result(result, cx);
        let next = self.install_flow.finish_save(succeeded, attempted);
        if let Some(write) = next {
            self.start_engine_write(write, cx);
        }
        self.drain_pending_closes(cx);
    }

    fn report_save_result(
        &mut self,
        result: Result<Result<(), StoreError>, JobFailure>,
        cx: &mut Context<Self>,
    ) -> bool {
        match result {
            Ok(Ok(())) => true,
            Ok(Err(error)) => {
                let language = Language::current(cx);
                self.emit_problem(store_write_problem(language, &error), cx);
                false
            }
            Err(failure) => {
                let language = Language::current(cx);
                self.emit_problem(job_failure_problem(language, failure), cx);
                false
            }
        }
    }

    fn start_permission_write(&mut self, write: Write<bool>, cx: &mut Context<Self>) {
        let (attempted, value) = split_attempted(write);
        let choices = self.choices();
        self.spawn_job(
            cx,
            move || save_enabled(choices.as_ref(), value),
            move |workspace, result, cx| {
                workspace.finish_permission_write(result, attempted, cx);
            },
        );
    }

    fn start_auto_save_write(&mut self, write: Write<AutoSaveSetting>, cx: &mut Context<Self>) {
        let (attempted, value) = split_attempted(write);
        let choices = self.choices();
        self.spawn_job(
            cx,
            move || value.save(choices.as_ref()),
            move |workspace, result, cx| {
                workspace.finish_auto_save_write(result, attempted, cx);
            },
        );
    }

    fn start_placement_write(&mut self, write: Write<WindowPlacement>, cx: &mut Context<Self>) {
        let (attempted, value) = split_attempted(write);
        let choices = self.choices();
        self.spawn_job(
            cx,
            move || save_window_placement(choices.as_ref(), value),
            move |workspace, result, cx| {
                workspace.finish_placement_write(result, attempted, cx);
            },
        );
    }

    fn start_sidebar_write(&mut self, write: Write<bool>, cx: &mut Context<Self>) {
        let (attempted, value) = split_attempted(write);
        let choices = self.choices();
        self.spawn_job(
            cx,
            move || kingfisher_app::remember_window::save_sidebar_visible(choices.as_ref(), value),
            move |workspace, result, cx| {
                workspace.finish_sidebar_write(result, attempted, cx);
            },
        );
    }

    fn finish_permission_write(
        &mut self,
        result: Result<Result<(), StoreError>, JobFailure>,
        attempted: bool,
        cx: &mut Context<Self>,
    ) {
        let succeeded = self.report_save_result(result, cx);
        let next = finish_slot(self.saves.permission(), succeeded, &attempted);
        if let Some(write) = next {
            self.start_permission_write(write, cx);
        }
        self.drain_pending_closes(cx);
    }

    fn finish_auto_save_write(
        &mut self,
        result: Result<Result<(), StoreError>, JobFailure>,
        attempted: AutoSaveSetting,
        cx: &mut Context<Self>,
    ) {
        let succeeded = self.report_save_result(result, cx);
        let next = finish_slot(self.saves.auto_save(), succeeded, &attempted);
        if let Some(write) = next {
            self.start_auto_save_write(write, cx);
        }
        self.drain_pending_closes(cx);
    }

    fn finish_placement_write(
        &mut self,
        result: Result<Result<(), StoreError>, JobFailure>,
        attempted: WindowPlacement,
        cx: &mut Context<Self>,
    ) {
        let succeeded = self.report_save_result(result, cx);
        let next = finish_slot(self.saves.placement(), succeeded, &attempted);
        if let Some(write) = next {
            self.start_placement_write(write, cx);
        }
        self.drain_pending_closes(cx);
    }

    fn finish_sidebar_write(
        &mut self,
        result: Result<Result<(), StoreError>, JobFailure>,
        attempted: bool,
        cx: &mut Context<Self>,
    ) {
        let succeeded = self.report_save_result(result, cx);
        let next = finish_slot(self.saves.sidebar(), succeeded, &attempted);
        if let Some(write) = next {
            self.start_sidebar_write(write, cx);
        }
        self.drain_pending_closes(cx);
    }

    fn choices(&self) -> std::sync::Arc<dyn kingfisher_app::remember_choice::ChoiceStore> {
        std::sync::Arc::clone(&self.services.workspace.choices)
    }
}

fn split_attempted<T: Clone>(write: Write<T>) -> (T, T) {
    let value = write.into_value();
    (value.clone(), value)
}

fn finish_slot<T: Clone + PartialEq>(
    slot: &mut SaveInOrder<T>,
    succeeded: bool,
    attempted: &T,
) -> Option<Write<T>> {
    match slot.finished(succeeded) {
        Next::Write(write) => Some(write),
        Next::Failed(kept) if &kept != attempted => slot.retry(),
        Next::Done | Next::Failed(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_save_completion_retries_newer_failed_values_only() {
        let mut slot: SaveInOrder<u8> = SaveInOrder::new();
        let first = slot.save(1).expect("first");
        assert!(slot.save(2).is_none());
        let retried = finish_slot(&mut slot, false, first.value()).expect("retry newer");
        assert_eq!(retried.value(), &2);
        assert!(finish_slot(&mut slot, false, retried.value()).is_none());
        assert_eq!(slot.retry().expect("kept retry").value(), &2);
        assert!(finish_slot(&mut slot, true, &2).is_none());
        assert!(slot.is_settled());
        assert!(slot.save(3).is_some());
        assert!(finish_slot(&mut slot, true, &3).is_none());
    }
}
