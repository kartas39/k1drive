//! When each shortcut's listing is due (`docs/design/shared-folders.md` §3.4): at once for a
//! shortcut the rows did not have at the last look, or whose target changed, at a refresh and at
//! the folder's start, for one whose row the account's listing wrote (Graph writes the
//! pointer for some changes inside), and for one into the drive of a shortcut that is gone, or
//! points elsewhere, since the last look: the folder that one showed may be in this one's, and
//! comes back there by its next listing (`docs/design/shared-folders.md` §3.3); then by
//! [`decide_shortcut_wait`](crate::listing::listing_poller::poll_wait::decide_shortcut_wait) after each
//! cycle.
//!
//! **One listing into a drive ends before another begins.** A listing that stopped between two
//! pages has written a part: an item under a directory that no page has placed yet is in no
//! shared folder as far as the rows say, and no later page names it again. So while a shortcut is
//! listed in part, the other shortcuts into the same drive wait, however long they are due, and
//! go right after it. It is always tried again by the clock, on the retry schedule, also when its
//! drive lists no folder's changes: nothing else would wake those that wait for it.
//!
//! **Rows that cannot be read** are read again on the retry schedule, as a cycle that failed is run
//! again, and no shortcut is due by the clock before that.
//!
//! **State owned:** per shortcut's row, its target, when its next cycle is due, its failures in a
//! row and whether it is listed in part, as the store said last; and when the rows are read again
//! after they could not be, with those failures in a row: the poller's task's alone, in memory. A
//! shortcut the rows do not have any more is forgotten at the next look.
//!
//! **Tested without the rest:**
// test: a_new_shortcut_is_due_at_once_and_then_after_its_wait
// test: a_refresh_and_a_pointer_written_make_a_shortcut_due_and_a_changed_target_starts_anew
// test: a_shortcut_the_rows_do_not_have_is_forgotten_and_failures_count_up_to_an_end
// test: a_shortcut_that_goes_makes_the_others_into_its_drive_due
// test: a_shortcut_listed_in_part_holds_back_the_others_into_its_drive_until_it_ended
// test: a_shortcut_listed_in_part_is_always_tried_again_by_the_clock
// test: rows_that_cannot_be_read_are_read_again_on_the_retry_schedule

use std::collections::{BTreeMap, HashMap, HashSet};

use k1drive_tree::{CloudItemReference, DriveId, LocalItemId, Shortcut};
use tokio::time::Instant;

use super::poll_wait::{decide_shortcut_wait, ShortcutCycleEnd};
use super::Schedule;

/// One shortcut's timer.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Timer {
    target: CloudItemReference,
    /// `None`: not by the clock.
    due: Option<Instant>,
    failures: usize,
    /// Its listing stopped between two pages.
    is_listed_in_part: bool,
}

impl Timer {
    /// Of a shortcut to `target` the timers did not have.
    fn due_at(target: CloudItemReference, now: Instant) -> Self {
        Timer { target, due: Some(now), failures: 0, is_listed_in_part: false }
    }
}

/// The timers of a folder's shortcuts.
#[derive(Debug, Default)]
pub(super) struct ShortcutTimers {
    timers: BTreeMap<LocalItemId, Timer>,
    /// When the rows are read again, after they could not be; `None` when they were read last.
    read_again_at: Option<Instant>,
    /// How many times in a row the rows could not be read.
    read_failures: usize,
}

impl ShortcutTimers {
    /// Every shortcut is due at `now`: a refresh, and the task's start.
    pub(super) fn refresh(&mut self, now: Instant) {
        self.timers.values_mut().for_each(|timer| timer.due = Some(now));
    }

    /// The rows could not be read at `now`: they are read again after the wait of a cycle that
    /// failed ([`decide_shortcut_wait`]).
    pub(super) fn note_rows_unread(&mut self, schedule: &Schedule, now: Instant) {
        let wait = decide_shortcut_wait(schedule, ShortcutCycleEnd::Failed { failures_before: self.read_failures });
        self.read_again_at = wait.map(|wait| now + wait);
        self.read_failures += 1;
    }

    /// The rows were read, to the end of a round.
    pub(super) fn note_rows_read(&mut self) {
        (self.read_again_at, self.read_failures) = (None, 0);
    }

    /// Follows `shortcuts`, those the rows have at `now`: a shortcut new or with another target
    /// is due at once; so is one whose target is among `written`, and one into the drive of a
    /// target that a shortcut pointed to at the last look and does not any more; one the rows do
    /// not have is forgotten.
    pub(super) fn follow(&mut self, shortcuts: &[Shortcut], written: &HashSet<CloudItemReference>, now: Instant) {
        let kept: BTreeMap<LocalItemId, &CloudItemReference> = shortcuts.iter().map(|shortcut| (shortcut.shortcut, &shortcut.target)).collect();
        let left_drives: HashSet<DriveId> = self.timers.iter().filter(|(shortcut, timer)| kept.get(shortcut) != Some(&&timer.target)).map(|(_, timer)| timer.target.drive_id.clone()).collect();
        self.timers.retain(|shortcut, _| kept.contains_key(shortcut));
        for shortcut in shortcuts {
            let timer = self.timers.entry(shortcut.shortcut).or_insert_with(|| Timer::due_at(shortcut.target.clone(), now));
            if timer.target != shortcut.target {
                *timer = Timer::due_at(shortcut.target.clone(), now);
            }
            if written.contains(&shortcut.target) || left_drives.contains(&shortcut.target.drive_id) {
                timer.due = Some(now);
            }
        }
    }

    /// The shortcuts listed in part are `listed_in_part` from now on, as the store says
    /// (`ItemReader::list_shortcuts_listed_in_part`): read again after each shortcut's cycle. One
    /// of them that is not due by the clock is due after the wait of a cycle that failed
    /// ([`decide_shortcut_wait`]) from `now`.
    pub(super) fn follow_listed_in_part(&mut self, listed_in_part: &[LocalItemId], schedule: &Schedule, now: Instant) {
        for (shortcut, timer) in &mut self.timers {
            timer.is_listed_in_part = listed_in_part.contains(shortcut);
            if timer.is_listed_in_part && timer.due.is_none() {
                timer.due = decide_shortcut_wait(schedule, ShortcutCycleEnd::Failed { failures_before: timer.failures }).map(|wait| now + wait);
                timer.failures += 1;
            }
        }
    }

    /// The timers of the shortcuts that wait for no other, by their rows' ids: a shortcut waits for
    /// one into the same drive that is listed in part, and of several listed in part the first by
    /// its row goes first.
    fn list_not_held_back(&self) -> Vec<(LocalItemId, &Timer)> {
        let mut goes_first: HashMap<&DriveId, LocalItemId> = HashMap::new();
        for (&shortcut, timer) in self.timers.iter().filter(|(_, timer)| timer.is_listed_in_part) {
            goes_first.entry(&timer.target.drive_id).or_insert(shortcut);
        }
        let is_held_back = |shortcut: LocalItemId, timer: &Timer| goes_first.get(&timer.target.drive_id).is_some_and(|first| *first != shortcut);
        self.timers.iter().filter(|(&shortcut, timer)| !is_held_back(shortcut, timer)).map(|(&shortcut, timer)| (shortcut, timer)).collect()
    }

    /// The shortcuts to list at `now`, by their rows' ids: those due and not held back.
    pub(super) fn list_due(&self, now: Instant) -> Vec<Shortcut> {
        let due = self.list_not_held_back().into_iter().filter(|(_, timer)| timer.due.is_some_and(|due| due <= now));
        due.map(|(shortcut, timer)| Shortcut { shortcut, target: timer.target.clone() }).collect()
    }

    /// How many cycles of `shortcut` failed in a row before the one that just ended.
    pub(super) fn count_failures(&self, shortcut: LocalItemId) -> usize {
        self.timers.get(&shortcut).map_or(0, |timer| timer.failures)
    }

    /// A cycle of `shortcut` ended as `end` at `now`: its next is due by [`decide_shortcut_wait`].
    pub(super) fn note_end(&mut self, shortcut: LocalItemId, end: ShortcutCycleEnd, schedule: &Schedule, now: Instant) {
        let Some(timer) = self.timers.get_mut(&shortcut) else { return };
        timer.failures = match end {
            ShortcutCycleEnd::Ended => 0,
            ShortcutCycleEnd::Failed { failures_before } => failures_before + 1,
            ShortcutCycleEnd::ChangesNotListed => timer.failures,
        };
        timer.due = decide_shortcut_wait(schedule, end).map(|wait| now + wait);
    }

    /// When the next round is due: when the rows are read again, if they could not be; else the
    /// first next cycle of the shortcuts not held back, which go right after the one they wait
    /// for. `None` when none is by the clock.
    pub(super) fn find_next_due(&self) -> Option<Instant> {
        let first_due = || self.list_not_held_back().into_iter().filter_map(|(_, timer)| timer.due).min();
        self.read_again_at.or_else(first_due)
    }
}

#[cfg(test)]
mod tests;
