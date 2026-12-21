//! Where the plan's next read of the queue of the pinned files to download begins, and whether
//! the queue holds more than the last plan took: what the plan's task keeps of the queue
//! between its plans.
//!
//! A file of the queue may be unable to start now for reasons the plan learns only by planning
//! it: a download running, a try not due yet, open for writing, left by the check at start,
//! waiting for its shared folder's listing. So nothing lists what to pass over: each plan reads
//! at most `items_read_at_once` files round the queue from a cursor
//! (`k1drive_tree::CallerFacts::pinned_files_from`), and the cursor moves to the first file the
//! plan gave a step, or past what it read (`k1drive_tree::PinnedFilesRead::next_from`): a held
//! file, and one whose download runs, hold none of the rest; nor does a download that waits for
//! space on the disk, when none of the plan's downloads fits: the read is taken as one that gave
//! no step (`decide_read_as_started`), and the reads go on to files that may fit. A download
//! that ended without its landing has its file read again by the next plan, and one that failed
//! is tried again when its try comes due: the plan's task wakes then; the next read begins at
//! the first such file ([`PinnedCursor::come_back_to`]). A refresh the person asked for reads
//! the queue anew from its first file ([`PinnedCursor::begin_anew`]): every try is due then.
//!
//! **The read is full** when it read as many files as it may: the queue holds more than this
//! plan took. Then a round that settled only landings, with no download of the last plan
//! waiting for a slot, makes the next plan (`decide_round`), and a plan that gave none of the
//! files read a step — every one of them held — makes the next one at once, until the reads
//! went once round the queue since the last plan that gave a pinned file a step, or since the
//! last plan made for an event ([`PinnedCursor::begin_pass`]). An event may free held files
//! anywhere in the queue (a shared folder's first listing ended, a file closed, a pin that
//! brought more), so the plan made for it begins a new pass from the cursor. When every file of
//! the queue is held, that is one pass over the queue per event, and then nothing until the
//! next. But when every file of it waits for space on the disk, the reads do not go on: no
//! event frees these, the check of the space does (`disk_space::SpaceWaits`), and on a full
//! disk each file changed here would have the whole queue read for nothing.
//!
//! **State owned:** the cursor, and how many files were read and given no step since the last
//! plan that gave one or was made for an event. Changed by the plan's loop alone, with each
//! plan; a restart begins at the queue's first file.
//!
//! **Tested without the rest:**
// test: the_cursor_moves_to_where_the_plan_found_work_and_the_read_is_full_until_it_went_round
// test: an_event_begins_a_new_pass_from_where_the_cursor_is
// test: a_download_whose_try_came_due_is_read_next
// test: a_refresh_reads_the_queue_anew_from_its_first_file
// test: a_read_whose_every_download_waits_for_space_is_one_that_gave_no_step
// test: a_queue_that_waits_for_space_whole_is_not_gone_round

use k1drive_tree::{LocalItemId, PinnedFilesRead};

/// What the plan's task keeps of the queue between its plans (the module's doc).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PinnedCursor {
    from: Option<LocalItemId>,
    passed_over: u64,
}

impl PinnedCursor {
    /// Where the next plan reads the queue from: `None` for its first file.
    pub(crate) fn from(&self) -> Option<LocalItemId> {
        self.from
    }

    /// A plan read `read` of the queue, at most `limit` files: the cursor moves where the read
    /// says, and the answer is whether the read is full (the module's doc). `waiting_for_space`
    /// is how many files of the queue are known to wait for space on the disk, those of this
    /// read among them.
    pub(crate) fn note_read(&mut self, read: &PinnedFilesRead, limit: usize, waiting_for_space: u64) -> bool {
        self.from = read.next_from;
        self.passed_over = if read.has_step { 0 } else { self.passed_over.saturating_add(read.count as u64) };
        read.count >= limit && (read.has_step || self.passed_over.max(waiting_for_space) < read.queue_count)
    }

    /// The files of `due` are to be read again: their downloads ended without landing, or came
    /// due for a try, since the last plan. The next read begins at the first of them, by local
    /// item id, and goes round the queue anew from there; the files between the cursor and it
    /// come in their turn. Nothing changes when there is none.
    pub(crate) fn come_back_to(&mut self, due: impl IntoIterator<Item = LocalItemId>) {
        if let Some(first) = due.into_iter().min() {
            self.from = Some(first);
            self.passed_over = 0;
        }
    }

    /// The plan to make is for an event, which may have freed held files anywhere in the
    /// queue: the reads go round it anew from the cursor.
    pub(crate) fn begin_pass(&mut self) {
        self.passed_over = 0;
    }

    /// The person asked for a refresh, which makes every try due: the next read begins at the
    /// queue's first file and goes round the queue anew.
    pub(crate) fn begin_anew(&mut self) {
        self.from = None;
        self.passed_over = 0;
    }
}

/// What the cursor takes `read` for, once its plan's steps were started: as it was read; or,
/// when every download the plan gave that could start waits for space on the disk
/// (`disk_space::is_every_download_held`), as a read that gave none of its files a step, which
/// goes on after the last of them. The downloads stay among the steps left, and start when space
/// is freed; the files they are of are read again when the reads come round to them. Pure.
pub(crate) fn decide_read_as_started(read: &PinnedFilesRead, is_every_download_held_for_space: bool) -> PinnedFilesRead {
    if is_every_download_held_for_space {
        PinnedFilesRead { has_step: false, next_from: read.after_last, ..*read }
    } else {
        *read
    }
}

#[cfg(test)]
mod tests;
