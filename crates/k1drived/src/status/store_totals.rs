//! The totals the store keeps of its rows (`k1drive_tree::ItemTotals`), into the folder's state:
//! `ItemsListed`, `ItemsPlaced`, `LocalBytes`, `PinnedBytes`, the number of pins (`PinnedCount`) and the queue of the pinned files to
//! download (`TransferStatus::pinned_queue`), and the journal's line as the download of the pinned
//! files begins and as it ends.
//!
//! The store's triggers keep the totals in the transaction of each write, and its thread tells
//! the watcher after a job that changed them (`TreeStore::watch_item_totals`): nothing here
//! counts, nothing walks the folder, and nothing is told for a job that changed none of them. The
//! watcher is given with the store's other watcher, as the mount is built
//! (`mount::item_mount::build_order`), and lives as long as the store is open, not as the sync
//! runs: the values stand while a sync is not started, cannot start, or is stopped with its mount
//! kept, and a program's landing then is told.
//!
//! **State owned:** how many files the queue held when the store last told, for the journal's
//! lines: set by the watcher alone.
//!
//! **Tested without the rest:**
// test: the_download_of_pinned_files_begins_and_ends_once_each
// test: the_totals_the_store_tells_are_written_into_the_state

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use k1drive_tree::{Store, TotalsTold, TreeError};

use crate::status::snapshot::{PinnedQueue, SyncStateHandle};

/// What the totals the store told say of the download of the pinned files that the ones before
/// did not: what the journal is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PinnedDownloadNews {
    /// The queue held none and holds some: so many files, of so many bytes, are to be
    /// downloaded.
    Began { count: u64, bytes: u64 },
    /// The queue held some and holds none, while there are pins: what they hold is here.
    Ended,
    /// The queue held some and holds none, since no pin is left.
    NothingPinned,
    Nothing,
}

/// What `queue`, with `pins` pins in the folder, says anew after a queue of `count_before`
/// files: the download begins as the queue fills from none, and ends as it empties. Pure.
pub(crate) fn decide_download_news(count_before: u64, queue: PinnedQueue, pins: u64) -> PinnedDownloadNews {
    match (count_before, queue.count) {
        (0, 0) => PinnedDownloadNews::Nothing,
        (0, count) => PinnedDownloadNews::Began { count, bytes: queue.bytes },
        (_, 0) if pins == 0 => PinnedDownloadNews::NothingPinned,
        (_, 0) => PinnedDownloadNews::Ended,
        (_, _) => PinnedDownloadNews::Nothing,
    }
}

/// Says `news` of the pinned files of `folder` in the journal: one line as their download
/// begins and one as it ends, none per file.
fn log_download_news(news: PinnedDownloadNews, folder: &Path) {
    match news {
        PinnedDownloadNews::Began { count, bytes } => {
            let files = if count == 1 { "file" } else { "files" };
            tracing::info!("the download of the pinned files of {} began: {count} {files}, {}", folder.display(), crate::status::activity::human_size(bytes));
        }
        PinnedDownloadNews::Ended => tracing::info!("every pinned file of {} is on this computer", folder.display()),
        PinnedDownloadNews::NothingPinned => tracing::info!("no file of {} is pinned any more", folder.display()),
        PinnedDownloadNews::Nothing => {}
    }
}

/// Writes the store's totals into a folder's state, for as long as the store tells them.
#[derive(Clone)]
pub(crate) struct StoreTotals {
    state: SyncStateHandle,
}

impl StoreTotals {
    pub(crate) fn new(state: SyncStateHandle) -> Self {
        Self { state }
    }

    /// Gives `store` the watcher of its totals, after telling it the block of the filesystem
    /// the folder's files are on, when the filesystem said it (`ItemStore::set_block_size`:
    /// `LocalBytes` counts each file in whole blocks of it, as the Space page does; with none
    /// the block the store kept stays): the totals are written into the state at once and after
    /// each job that changed them, each value only when it changed, and the journal says the
    /// download of the pinned files of `folder` as it begins and ends. A store keeps one
    /// watcher: a mount built later gives its own, and a Forget lets it go ([`stop_watching`]).
    pub(crate) fn watch(&self, store: &Store, block_size: Option<u64>, folder: PathBuf) -> Result<(), TreeError> {
        let state = self.state.clone();
        let count_before = Arc::new(AtomicU64::new(0));
        let watcher = move |told: TotalsTold| {
            let queue = PinnedQueue { count: told.totals.files_to_download, bytes: told.totals.bytes_to_download };
            log_download_news(decide_download_news(count_before.swap(queue.count, Ordering::SeqCst), queue, told.pins), &folder);
            write_totals(&state, told);
        };
        store.call_blocking(move |tree| {
            if let Some(block_size) = block_size {
                tree.item_store().set_block_size(block_size)?;
            }
            tree.watch_item_totals(Box::new(watcher))
        })
    }
}

/// The totals of `store` are written into the state no more: the folder is forgotten, and what
/// was published of it is taken off next, which a job of the store before the mount's stop
/// would write again (`TreeStore::stop_watching_item_totals`).
pub(crate) async fn stop_watching(store: &Store) -> Result<(), TreeError> {
    store.call(|tree| {
        tree.stop_watching_item_totals();
        Ok(())
    })
    .await
}

/// What the store `told` into `state`, in one update that is sent only when one of them changed.
fn write_totals(state: &SyncStateHandle, told: TotalsTold) {
    let totals = told.totals;
    state.update_if_changed(|s| {
        s.cycle.items_listed = totals.in_cloud;
        s.cycle.items_placed = totals.shown;
        s.local.local_bytes = totals.local_bytes;
        s.local.pinned_bytes = totals.pinned_file_bytes;
        s.local.pinned_count = u32::try_from(told.pins).unwrap_or(u32::MAX);
        s.transfers.pinned_queue = PinnedQueue { count: totals.files_to_download, bytes: totals.bytes_to_download };
    });
}

#[cfg(test)]
mod tests;
