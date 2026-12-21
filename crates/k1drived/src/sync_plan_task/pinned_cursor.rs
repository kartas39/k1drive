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
//! file, and one whose download runs, hold none of the rest. A download that ended without its
//! landing has its file read again by the next plan, and one that failed is tried again when its
//! try comes due: the plan's task wakes then; the next read begins at the first such file
//! ([`PinnedCursor::come_back_to`]). A refresh the person asked for reads the queue anew from its
//! first file ([`PinnedCursor::begin_anew`]): every try is due then.
//!
//! **The read is full** when it read as many files as it may: the queue holds more than this
//! plan took. Then a round that settled only landings, with no download of the last plan
//! waiting for a slot, makes the next plan (`decide_round`), and a plan that gave none of the
//! files read a step — every one of them held — makes the next one at once, until the cursor
//! went once round the queue since the last plan that gave a pinned file a step, or since the
//! queue grew (a pin, a listing that brought files below one). When every file of the queue is
//! held, that is one pass over the queue, and then nothing until something changes.
//!
//! **State owned:** the cursor, how many files were read and given no step since the last plan
//! that gave one or since the queue grew, and how many files the queue held at the last read.
//! Changed by the plan's loop alone, with each plan; a restart begins at the queue's first file.
//!
//! **Tested without the rest:**
// test: the_cursor_moves_to_where_the_plan_found_work_and_the_read_is_full_until_it_went_round
// test: a_queue_that_grew_is_gone_round_anew
// test: a_download_whose_try_came_due_is_read_next
// test: a_refresh_reads_the_queue_anew_from_its_first_file

use k1drive_tree::{LocalItemId, PinnedFilesRead};

/// What the plan's task keeps of the queue between its plans (the module's doc).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PinnedCursor {
    from: Option<LocalItemId>,
    passed_over: u64,
    queue_count: u64,
}

impl PinnedCursor {
    /// Where the next plan reads the queue from: `None` for its first file.
    pub(crate) fn from(&self) -> Option<LocalItemId> {
        self.from
    }

    /// A plan read `read` of the queue, at most `limit` files: the cursor moves where the read
    /// says, and the answer is whether the read is full (the module's doc).
    pub(crate) fn note_read(&mut self, read: &PinnedFilesRead, limit: usize) -> bool {
        let is_queue_grown = read.queue_count > self.queue_count;
        self.from = read.next_from;
        self.queue_count = read.queue_count;
        self.passed_over = match (read.has_step, is_queue_grown) {
            (true, _) => 0,
            (false, true) => read.count as u64,
            (false, false) => self.passed_over.saturating_add(read.count as u64),
        };
        read.count >= limit && (read.has_step || self.passed_over < read.queue_count)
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

    /// The person asked for a refresh, which makes every try due: the next read begins at the
    /// queue's first file and goes round the queue anew.
    pub(crate) fn begin_anew(&mut self) {
        self.from = None;
        self.passed_over = 0;
    }
}

#[cfg(test)]
mod tests;
