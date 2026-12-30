//! Selecting due and new cards into the session queue.

use std::collections::{HashMap, VecDeque};

use super::super::read_repertoire::Repertoire;
use super::super::schedule_progress::{
    DailyLimit, PracticeTime, RepertoireProgress, is_due, is_new,
};
use super::Queued;

pub(super) struct SessionRandom(pub(super) u64);

impl SessionRandom {
    pub(super) fn below(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            return 0;
        }
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^= value >> 31;
        (value % bound as u64) as usize
    }
}

pub(super) fn build_queue(
    repertoire: &Repertoire,
    progress: &RepertoireProgress,
    time: PracticeTime,
    daily_limit: DailyLimit,
) -> VecDeque<Queued> {
    scan_queue(repertoire, progress, time, daily_limit).0
}

pub(super) fn scan_queue(
    repertoire: &Repertoire,
    progress: &RepertoireProgress,
    time: PracticeTime,
    daily_limit: DailyLimit,
) -> (VecDeque<Queued>, bool) {
    let used = progress.new_cards_today(time) as usize;
    let allowed = daily_limit.0.saturating_sub(used);
    let mut due = Vec::new();
    let mut new = Vec::with_capacity(allowed.min(repertoire.cards().len()));
    let mut complete = true;
    let by_key: HashMap<&str, _> = progress
        .cards
        .iter()
        .map(|(key, entry)| (key.as_str(), entry))
        .collect();
    for (order, card) in repertoire.cards().iter().enumerate() {
        let Some(entry) = by_key.get(card.key.as_str()) else {
            complete = false;
            continue;
        };
        if is_new(&entry.review) {
            if new.len() < allowed {
                new.push(Queued {
                    key: card.key.clone(),
                    scheduled: true,
                });
            }
        } else if is_due(&entry.review, time.now) {
            due.push((
                entry.review.due,
                order,
                Queued {
                    key: card.key.clone(),
                    scheduled: true,
                },
            ));
        }
    }
    due.sort();
    let mut queue = VecDeque::new();
    queue.extend(due.into_iter().map(|(_, _, queued)| queued));
    queue.extend(new);
    (queue, complete)
}
