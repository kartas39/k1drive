//! Whether the download of a pinned file leaves the free space the account keeps on the
//! filesystem the backing directory is on (`free_space_reserve_gb` of its section of
//! `config.toml`): what the plan's task asks before it starts the downloads of a plan.
//!
//! **State owned:** the downloads that wait for space (`SpaceWaits`), which the plan's task
//! keeps across its plans: a plan reads the queue of pinned files a batch at a time, and what
//! is said of the downloads that wait, and the check of the space again, hold for all of them,
//! not for the last batch alone. The free space is measured anew for every choice, the reserve
//! is the account's setting as it is then, and what the downloads that run still take is
//! counted from the steps that run (`RunningStep::total` of the class
//! `StepClass::Download`).
//!
//! **What is held.** The downloads are taken in the plan's order: one whose content fits
//! in what is free beyond the reserve and beyond what the downloads before it take is
//! started, one that does not is left, and a smaller one after it is still started. A
//! download that runs counts with its whole size although part of it is on disk already
//! and counted in what is free no more: nothing here knows how far it got. So a file may
//! wait until the downloads that run ended although it fitted beside them. A read of a
//! file and `Files.Hydrate` are not asked: the program that reads is answered `ENOSPC`
//! by the disk itself.
//!
//! **When it is asked again.** With every plan and every round that starts steps, for the
//! downloads they have; and every `SPACE_CHECKED_EVERY` seconds while a download waits, since
//! nothing says that space was freed on the filesystem. That check measures the free space
//! alone: a plan is made only when a download that waits fits, and reads the queue from the
//! first that does. A file that left the queue (it was unpinned, removed, or a program read it
//! whole) waits no more from the plan of the event that said so.
//!
//! **Tested without the rest:**
// test: every_download_that_fits_beyond_the_reserve_is_started
// test: a_download_that_does_not_fit_is_held_and_a_smaller_one_after_it_is_not
// test: the_downloads_that_run_count_with_their_whole_size
// test: with_less_free_than_the_reserve_every_download_with_content_is_held
// test: an_empty_file_is_never_held
// test: free_space_that_cannot_be_measured_holds_nothing
// test: the_downloads_that_wait_are_kept_across_choices_until_they_may_start
// test: the_check_of_the_space_takes_what_fits_together_and_the_rest_waits_for_the_next
// test: a_file_that_left_the_queue_waits_no_more
// test: every_download_is_held_when_one_is_and_none_fits
// test: a_download_that_would_not_leave_the_free_space_kept_is_held_and_said (`sync_plan_task/tests.rs`)

use std::collections::{BTreeMap, BTreeSet};

use k1drive_tree::{LocalItemId, SyncStep};

use super::step_choice::find_download_size;
use crate::status::snapshot::DiskSpaceShortage;
use crate::sync_parts::running_steps::{RunningStep, StepClass};

/// The steps of a plan, with the downloads of pinned files that wait for space taken out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DownloadsHeldForSpace {
    /// What is left of the plan's steps, in its order: what may start.
    pub(crate) steps: Vec<SyncStep>,
    /// The downloads taken out, in the plan's order.
    pub(crate) held: Vec<SyncStep>,
    /// Every download of the plan that could start is held ([`is_every_download_held`]).
    pub(crate) is_every_download_held: bool,
}

/// Takes out of `planned` the downloads of pinned files that would not leave `reserve`
/// bytes of `free_space` ([`decide_downloads_held_for_space`]) beside the downloads of
/// `running`. A download whose item has a step running is not asked: it is not started
/// anyway, and counts as running. Pure.
pub(crate) fn hold_downloads_for_space(planned: Vec<SyncStep>, running: &[RunningStep], free_space: Option<u64>, reserve: u64) -> DownloadsHeldForSpace {
    let rows_with_running_step: BTreeSet<LocalItemId> = running.iter().map(|step| step.item).collect();
    let size_of = |step: &SyncStep| find_download_size(step).filter(|_| !rows_with_running_step.contains(&step.local_item_id()));
    let sizes: Vec<u64> = planned.iter().filter_map(size_of).collect();
    let is_held = decide_downloads_held_for_space(&sizes, count_running_bytes(running), free_space, reserve);
    let is_every_download_held = is_every_download_held(&is_held);
    let mut is_held = is_held.into_iter();
    let (steps, held) = planned.into_iter().partition(|step| !(size_of(step).is_some() && is_held.next().unwrap_or(false)));
    DownloadsHeldForSpace { steps, held, is_every_download_held }
}

/// The downloads of pinned files that wait for space on the disk, by the files they are of,
/// each with the size of its content, and when the space is checked again for them.
#[derive(Debug, Default)]
pub(crate) struct SpaceWaits {
    held: BTreeMap<LocalItemId, u64>,
    /// `SPACE_CHECKED_EVERY` seconds after the last check, or after the first download held;
    /// `None` while none waits.
    check_at: Option<i64>,
}

impl SpaceWaits {
    /// After a choice at `now` ([`hold_downloads_for_space`]): the downloads of `may_start`
    /// wait no more, those of `held` wait, each with its size. The first held arms the check.
    pub(crate) fn note(&mut self, may_start: impl IntoIterator<Item = LocalItemId>, held: impl IntoIterator<Item = (LocalItemId, u64)>, now: i64) {
        for item in may_start {
            self.held.remove(&item);
        }
        self.held.extend(held);
        self.check_at = if self.held.is_empty() { None } else { Some(self.check_at.unwrap_or(now.saturating_add(SPACE_CHECKED_EVERY))) };
    }

    /// The files whose downloads wait.
    pub(crate) fn list_items(&self) -> Vec<LocalItemId> {
        self.held.keys().copied().collect()
    }

    /// How many downloads wait.
    pub(crate) fn count(&self) -> u64 {
        self.held.len() as u64
    }

    /// The files of `gone` left the queue of pinned files: their downloads wait no more.
    pub(crate) fn forget(&mut self, gone: &BTreeSet<LocalItemId>) {
        self.held.retain(|item, _| !gone.contains(item));
        if self.held.is_empty() {
            self.check_at = None;
        }
    }

    /// What is said of them, beside `free_space` and `reserve` as measured now: how many wait
    /// and for how many bytes; `None` when none waits, or the free space could not be measured.
    pub(crate) fn describe(&self, free_space: Option<u64>, reserve: u64) -> Option<DiskSpaceShortage> {
        let free_space = free_space?;
        (!self.held.is_empty()).then(|| DiskSpaceShortage { count: u32::try_from(self.held.len()).unwrap_or(u32::MAX), bytes: self.held.values().sum(), free_space, reserve })
    }

    /// When the space is checked again; `None` while no download waits.
    pub(crate) fn find_check(&self) -> Option<i64> {
        self.check_at
    }

    /// The check at `now`, with the space as measured now: takes out the downloads that fit
    /// together, in the queue's order ([`decide_downloads_held_for_space`]), and answers their
    /// files, for the plan to read. The others wait on, for the next check.
    pub(crate) fn take_fitting(&mut self, running_bytes: u64, free_space: Option<u64>, reserve: u64, now: i64) -> Vec<LocalItemId> {
        let sizes: Vec<u64> = self.held.values().copied().collect();
        let is_held = decide_downloads_held_for_space(&sizes, running_bytes, free_space, reserve);
        let fitting: Vec<LocalItemId> = self.held.keys().copied().zip(is_held).filter(|(_, is_held)| !is_held).map(|(item, _)| item).collect();
        for item in &fitting {
            self.held.remove(item);
        }
        self.check_at = (!self.held.is_empty()).then(|| now.saturating_add(SPACE_CHECKED_EVERY));
        fitting
    }
}

/// How often the free space is measured while a download waits for it
/// ([`SpaceWaits::take_fitting`]), in seconds.
pub(crate) const SPACE_CHECKED_EVERY: i64 = 60;

/// What the downloads of `running` take: each its whole size. Pure.
pub(crate) fn count_running_bytes(running: &[RunningStep]) -> u64 {
    running.iter().filter(|step| step.class == StepClass::Download).map(|step| step.total).sum()
}

/// The bytes of `gigabytes` as the setting counts them.
pub(crate) fn count_reserve_bytes(gigabytes: u64) -> u64 {
    gigabytes.saturating_mul(1 << 30)
}

/// Which of the downloads of `sizes` (the sizes of their contents, in the plan's order)
/// are held for lack of space: `true` at the position of each that is. `free_space` is
/// what the filesystem has free for the daemon, `None` when it could not be measured;
/// `reserve` what of it is kept free; `running_bytes` what the downloads that run take.
/// Pure.
pub(crate) fn decide_downloads_held_for_space(sizes: &[u64], running_bytes: u64, free_space: Option<u64>, reserve: u64) -> Vec<bool> {
    let Some(free_space) = free_space else { return vec![false; sizes.len()] };
    let mut left = free_space.saturating_sub(reserve).saturating_sub(running_bytes);
    sizes
        .iter()
        .map(|size| {
            if *size <= left {
                left -= size;
                false
            } else {
                true
            }
        })
        .collect()
}

/// Whether every one of the downloads that could start, as `held` has them
/// ([`decide_downloads_held_for_space`]), is held: at least one, and none that fits. Then no
/// file the plan read of the queue of pinned files downloads, whatever steps it gave them, and
/// the next read goes on past them (`pinned_cursor::decide_read_as_started`). Pure.
pub(crate) fn is_every_download_held(held: &[bool]) -> bool {
    !held.is_empty() && held.iter().all(|is_held| *is_held)
}

#[cfg(test)]
mod tests;
