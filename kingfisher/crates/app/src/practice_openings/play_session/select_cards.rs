//! Selecting due and new cards into the session queue.

use std::collections::VecDeque;

use kingfisher_domain::schedule_review::Timestamp;

use super::super::read_repertoire::{PositionKey, Repertoire};
use super::super::schedule_progress::{DailyLimit, RepertoireProgress, is_due, is_new};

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
    now: Timestamp,
    daily_limit: DailyLimit,
) -> VecDeque<PositionKey> {
    scan_queue(repertoire, progress, now, daily_limit).0
}

pub(super) fn scan_queue(
    repertoire: &Repertoire,
    progress: &RepertoireProgress,
    now: Timestamp,
    daily_limit: DailyLimit,
) -> (VecDeque<PositionKey>, bool) {
    let used = progress.new_cards_today(now) as usize;
    let allowed = daily_limit.0.saturating_sub(used);
    let mut due = Vec::new();
    let mut new = Vec::with_capacity(allowed.min(repertoire.cards().len()));
    let mut complete = true;
    for (order, card) in repertoire.cards().iter().enumerate() {
        let Some(entry) = progress.cards.get(&card.key) else {
            complete = false;
            continue;
        };
        if is_new(&entry.review) {
            if new.len() < allowed {
                new.push(card.key.clone());
            }
        } else if is_due(&entry.review, now) {
            due.push((entry.review.due, order, card.key.clone()));
        }
    }
    due.sort_by(|left, right| left.0.cmp(&right.0).then(left.1.cmp(&right.1)));
    let mut queue = VecDeque::new();
    queue.extend(due.into_iter().map(|(_, _, key)| key));
    queue.extend(new);
    (queue, complete)
}
