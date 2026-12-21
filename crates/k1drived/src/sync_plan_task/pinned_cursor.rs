//! Where the plan's next read of the queue of the pinned files to download begins, and whether
//! the queue holds more than the last plan took: what the plan's task keeps of the queue
//! between its plans.
//!
//! A file of the queue may be unable to start now for reasons the plan learns only by planning
//! it: a download running, a try not due yet, open for writing, left by the check at start,
//! waiting for its shared folder's listing. So nothing lists what to pass over: each plan reads
//! at most `items_read_at_once` files round the queue from a cursor
//! (`k1drive_tree::CallerFacts::pinned_files_from`), and the cursor moves to where the plan
//! found work, or past what it read (`k1drive_tree::PinnedFilesRead::next_from`). A held head
//! is passed over and read again only when the cursor comes round; a failed download is tried
//! again then, at the latest.
//!
//! **The read is full** when it read as many files as it may: the queue holds more than this
//! plan took. Then a round whose steps are all started and that settled only landings makes the
//! next plan (`decide_round`), and a plan that gave none of the files read a step — every one
//! of them held — makes the next one at once, until the cursor went once round the queue since
//! the last plan that gave a pinned file a step. When every file of the queue is held, that is
//! one pass over the queue, and then nothing until something changes.
//!
//! **State owned:** the cursor, and how many files were read and given no step since the last
//! plan that gave one. Changed by the plan's loop alone, with each plan; a restart begins at the
//! queue's first file.
//!
//! **Tested without the rest:**
// test: the_cursor_moves_to_where_the_plan_found_work_and_the_read_is_full_until_it_went_round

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
    /// says, and the answer is whether the read is full (the module's doc).
    pub(crate) fn note_read(&mut self, read: &PinnedFilesRead, limit: usize) -> bool {
        self.from = read.next_from;
        self.passed_over = if read.has_step { 0 } else { self.passed_over.saturating_add(read.count as u64) };
        read.count >= limit && (read.has_step || self.passed_over < read.queue_count)
    }
}

#[cfg(test)]
mod tests;
