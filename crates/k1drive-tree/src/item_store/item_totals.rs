//! The totals the store keeps of its rows for the bus: what is left of the queue of pinned files
//! to download, the sizes of the files the pins hold, the space the files take on this device,
//! and how many items the cloud has and the folder shows. Each is read with one row, whatever
//! the folder holds.
//!
//! **State owned:** the one row of `item_totals` and the three triggers that keep it
//! (`item_totals_insert`, `item_totals_update`, `item_totals_delete`), run after a row is made,
//! after a statement writes a column a total is of, and after a row goes, whoever writes: the
//! row's old share is taken off each total and its new one added, in the writer's statement. A
//! row written again by another trigger of the same statement (`unsent_since`'s, the column of
//! the pins, `pinned_queue`) runs the update's once more with its own old and new values, so the
//! shares add up as `counts_below`'s do. No operation writes a total; the block the backing
//! directory's filesystem gives a file is written by [`ItemStore::set_block_size`] alone. Beside
//! them, on the connection a watcher is given to ([`TreeStore::watch_item_totals`]), the totals
//! and the number of pins the watcher was told last, which the store's thread compares with the row after each job
//! ([`TreeStore::report_item_totals`]).
//!
//! **What each total is**, a row's share in it ([`ItemTotals`]):
//!
//! - `files_to_download`, `bytes_to_download`: the files of the queue (`pinned_queue`), and the
//!   sizes the cloud has of their contents;
//! - `pinned_file_bytes`: the sizes the folder shows of the files a pin holds for (`PinnedBytes`);
//!   a file made here counts, an excepted one does not;
//! - `local_bytes`: the sizes of the files the folder shows whose content is on disk, each in
//!   whole blocks (`LocalBytes`), as the Space page counts them
//!   (`space_breakdown::read_file_usage`): a file with holes counts its size;
//! - `in_cloud`, `shown`: the rows with a place in the cloud, and with one here, the root not
//!   among them (`ItemsListed`, `ItemsPlaced`).
//!
//! No recount: every write of `items` is a statement of the one writer, the triggers run in its
//! transaction, and a crash takes both back. A recount would hide a wrong trigger; the tests
//! hold every total against one counted anew after each writer.
//!
//! **Answers for:** the totals on the bus, told when they change and read by nobody with a walk.
//!
//! **Tested without the rest:**
// test: each_total_is_what_the_rows_count_after_each_writer
// test: the_space_on_disk_is_summed_anew_in_whole_blocks_when_the_block_changes
// test: the_number_of_pins_told_is_that_of_the_marks_after_each_writer_of_marks_and_bindings
// test: the_watcher_is_told_the_totals_at_once_and_after_a_job_that_changed_them_alone_until_let_go

use rusqlite::OptionalExtension;

use super::item_pins::count_pins;
use super::pinned_queue::pinned_to_download;
use super::{ItemReader, ItemStore};
use crate::model::{ItemKind, ON_DISK};
use crate::{TreeError, TreeStore};

/// The totals of the rows, as one row of `item_totals` has them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ItemTotals {
    /// How many files the queue of pinned files to download holds.
    pub files_to_download: u64,
    /// The sizes the cloud has of their contents, summed.
    pub bytes_to_download: u64,
    /// The sizes the folder shows of the files a pin holds for, summed: `PinnedBytes`.
    pub pinned_file_bytes: u64,
    /// The space the files the folder shows take on this device, each its size in whole blocks:
    /// `LocalBytes`.
    pub local_bytes: u64,
    /// How many items the cloud has, by their rows, the root left out: `ItemsListed`.
    pub in_cloud: u64,
    /// How many items the folder shows, the root left out: `ItemsPlaced`.
    pub shown: u64,
}

/// What the watcher of the totals is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TotalsTold {
    pub totals: ItemTotals,
    /// How many pins there are, the exceptions not among them: `PinnedCount`. Counted from the
    /// marks (`item_pins::count_pins`), of which there are few, and not a total of the rows.
    pub pins: u64,
}

/// Told, after a job of the store's thread that changed them, the totals and the number of
/// pins as they are now; and once as it is given ([`TreeStore::watch_item_totals`]).
pub type ItemTotalsWatcher = Box<dyn Fn(TotalsTold) + Send>;

/// A watcher, with what it was told last.
pub(crate) struct ItemTotalsWatch {
    watcher: ItemTotalsWatcher,
    told: TotalsTold,
    /// The number of pins may be another than was told.
    are_pins_to_count: bool,
}

impl ItemTotalsWatch {
    /// The pins are counted with the next report: a mark, or a binding that has one, changed
    /// (`emblem_changes`).
    pub(super) fn count_pins_again(&mut self) {
        self.are_pins_to_count = true;
    }
}

/// The totals, by their columns, in the order of [`ItemTotals`].
const TOTALS: [&str; 6] = ["files_to_download", "bytes_to_download", "pinned_file_bytes", "local_bytes", "in_cloud", "shown"];

/// The columns of `items` a share is of: what a statement that writes none of them changes no
/// total by.
const SHARE_COLUMNS: &str = "is_pinned, kind, content_presence, local_parent_id, cloud_parent_id, unsent_since, local_size, cloud_name, cloud_size, cloud_hash, cloud_content_tag, cloud_change_count, \
     synced_parent_id, synced_name, synced_size, synced_hash, synced_content_tag, synced_change_count";

/// SQL for the shares of the row `row` (`NEW.`, `OLD.`, or the empty text) in each total, in
/// the order of [`TOTALS`]; the space on disk as the size alone, before it is rounded up to
/// whole blocks ([`in_blocks`]), so that two shares of one size compare equal whatever the
/// block.
fn shares(row: &str) -> [String; 6] {
    let queued = pinned_to_download(row);
    let file = ItemKind::File.as_str();
    [
        format!("(CASE WHEN {queued} THEN 1 ELSE 0 END)"),
        format!("(CASE WHEN {queued} THEN COALESCE({row}cloud_size, 0) ELSE 0 END)"),
        format!("(CASE WHEN {row}is_pinned != 0 AND {row}kind = '{file}' AND {row}local_parent_id IS NOT NULL THEN COALESCE({row}local_size, 0) ELSE 0 END)"),
        format!("(CASE WHEN {row}kind = '{file}' AND {row}local_parent_id IS NOT NULL AND {row}content_presence = '{ON_DISK}' THEN COALESCE({row}local_size, 0) ELSE 0 END)"),
        format!("(CASE WHEN {row}cloud_parent_id IS NOT NULL THEN 1 ELSE 0 END)"),
        format!("(CASE WHEN {row}local_parent_id IS NOT NULL THEN 1 ELSE 0 END)"),
    ]
}

/// SQL for `size` in whole blocks of `block` (SQL: the column `block_size` of `item_totals`, a
/// subquery of it, a parameter), a block of 1 where it is not set yet, as the Space page counts
/// a file it is not told the block of.
fn in_blocks(size: &str, block: &str) -> String {
    format!("(({size} + MAX({block}, 1) - 1) / MAX({block}, 1) * MAX({block}, 1))")
}

/// The place of the space on disk in [`TOTALS`] and [`shares`]: the one share rounded up to
/// whole blocks.
const LOCAL_BYTES: usize = 3;

/// SQL for what the row `row` adds to each total, in the order of [`TOTALS`], in the statement
/// that writes `item_totals`.
fn added(row: &str) -> [String; 6] {
    let mut shares = shares(row);
    shares[LOCAL_BYTES] = in_blocks(&shares[LOCAL_BYTES], "block_size");
    shares
}

/// The table, its one row, and the three triggers: what a new store is made with, and what the
/// step to version 38 makes (`schema::old_store`), before it counts the totals
/// ([`count_totals_anew`]).
pub(crate) fn schema() -> String {
    let columns: String = TOTALS.iter().map(|total| format!("{total} INTEGER NOT NULL DEFAULT 0, ")).collect();
    let (new, old) = (added("NEW."), added("OLD."));
    let set = |sign_new: Option<&str>, sign_old: Option<&str>| -> String {
        TOTALS
            .iter()
            .enumerate()
            .map(|(at, total)| {
                let plus = sign_new.map(|sign| format!(" {sign} {}", new[at])).unwrap_or_default();
                let minus = sign_old.map(|sign| format!(" {sign} {}", old[at])).unwrap_or_default();
                format!("{total} = {total}{plus}{minus}")
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let (new_shares, old_shares) = (shares("NEW."), shares("OLD."));
    let any_new = new_shares.iter().map(|share| format!("{share} != 0")).collect::<Vec<_>>().join(" OR ");
    let any_old = old_shares.iter().map(|share| format!("{share} != 0")).collect::<Vec<_>>().join(" OR ");
    let any_changed = new_shares.iter().zip(&old_shares).map(|(new, old)| format!("{old} IS NOT {new}")).collect::<Vec<_>>().join(" OR ");
    format!(
        "CREATE TABLE item_totals (id INTEGER PRIMARY KEY CHECK (id = 1), {columns}block_size INTEGER NOT NULL DEFAULT 0);
         INSERT INTO item_totals (id) VALUES (1);
         CREATE TRIGGER item_totals_insert AFTER INSERT ON items
             WHEN {any_new}
             BEGIN UPDATE item_totals SET {insert}; END;
         CREATE TRIGGER item_totals_update AFTER UPDATE OF {SHARE_COLUMNS} ON items
             WHEN {any_changed}
             BEGIN UPDATE item_totals SET {update}; END;
         CREATE TRIGGER item_totals_delete AFTER DELETE ON items
             WHEN {any_old}
             BEGIN UPDATE item_totals SET {delete}; END;",
        insert = set(Some("+"), None),
        update = set(Some("+"), Some("-")),
        delete = set(None, Some("-")),
    )
}

/// SQL for the totals counted anew from the rows, in the order of [`TOTALS`], with the block
/// `item_totals` has: one pass over the rows. What the step to version 38 sets the row from
/// ([`count_totals_anew`]), and what the tests hold the triggers' totals against.
pub(crate) fn counted_anew() -> String {
    let mut shares = shares("");
    shares[LOCAL_BYTES] = in_blocks(&shares[LOCAL_BYTES], "(SELECT block_size FROM item_totals)");
    let sums: Vec<String> = shares.iter().map(|share| format!("COALESCE(SUM({share}), 0)")).collect();
    format!("SELECT {} FROM items", sums.join(", "))
}

/// Sets the row from the totals counted anew ([`counted_anew`]): the step to version 38, once.
pub(crate) fn count_totals_anew(conn: &rusqlite::Connection) -> Result<(), TreeError> {
    conn.execute_batch(&format!("UPDATE item_totals SET ({}) = ({});", TOTALS.join(", "), counted_anew()))?;
    Ok(())
}

/// The totals as the row has them now. One read by the key.
fn find_item_totals(conn: &rusqlite::Connection) -> Result<ItemTotals, TreeError> {
    let totals = conn
        .prepare_cached(&format!("SELECT {} FROM item_totals", TOTALS.join(", ")))?
        .query_row([], |row| {
            let total = |at: usize| -> rusqlite::Result<u64> { Ok(row.get::<_, i64>(at)?.max(0) as u64) };
            Ok(ItemTotals { files_to_download: total(0)?, bytes_to_download: total(1)?, pinned_file_bytes: total(2)?, local_bytes: total(3)?, in_cloud: total(4)?, shown: total(5)? })
        })
        .optional()?;
    Ok(totals.unwrap_or_default())
}

impl ItemReader<'_> {
    /// The totals the store keeps of its rows ([`ItemTotals`]). One read by the key.
    pub fn find_item_totals(&self) -> Result<ItemTotals, TreeError> {
        find_item_totals(self.conn())
    }
}

impl ItemStore<'_> {
    /// The block of the backing directory's filesystem is `block_size` bytes: a file on disk
    /// takes a whole number of them. Where it is another than the store kept — the first start
    /// after the step to version 38, a folder on another filesystem — the space on disk is
    /// summed anew in the new block, once; else nothing is written. Called by the mount's build
    /// with what the filesystem says (`f_frsize`). One transaction.
    pub fn set_block_size(&mut self, block_size: u64) -> Result<(), TreeError> {
        let block_size = i64::try_from(block_size).unwrap_or(i64::MAX);
        self.write(|tx| {
            let kept: i64 = tx.prepare_cached("SELECT block_size FROM item_totals")?.query_row([], |row| row.get(0))?;
            if kept == block_size {
                return Ok(());
            }
            let local_bytes = in_blocks(&shares("")[LOCAL_BYTES], "?1");
            tx.prepare_cached(&format!("UPDATE item_totals SET block_size = ?1, local_bytes = (SELECT COALESCE(SUM({local_bytes}), 0) FROM items)"))?.execute([block_size])?;
            Ok(())
        })
    }
}

impl TreeStore {
    /// From now on `watcher` is told, after each job of the store's thread that changed them,
    /// the totals of the rows and the number of pins ([`ItemTotalsWatcher`]); it is told them once here, and replaces
    /// the watcher before. Called by the mount's build on the store's thread, with whoever
    /// writes the folder's state.
    pub fn watch_item_totals(&mut self, watcher: ItemTotalsWatcher) -> Result<(), TreeError> {
        self.note_emblem_changes()?;
        let told = TotalsTold { totals: find_item_totals(&self.conn)?, pins: count_pins(&self.conn)? };
        watcher(told);
        self.item_totals_watch = Some(ItemTotalsWatch { watcher, told, are_pins_to_count: false });
        Ok(())
    }

    /// The watcher is told nothing more, and let go. Called when the folder is forgotten,
    /// before its totals are taken off the bus: a job between that and the mount's stop would
    /// tell them again.
    pub fn stop_watching_item_totals(&mut self) {
        self.item_totals_watch = None;
    }

    /// Tells the watcher the totals and the number of pins when they are other than it was told
    /// last; the pins are counted only after a job that may have changed their number. Called by the
    /// store's thread after each job, once the job's transaction is committed or dropped, and
    /// before its caller has the answer. Nothing without a watcher.
    pub(crate) fn report_item_totals(&mut self) -> Result<(), TreeError> {
        let Some(watch) = self.item_totals_watch.as_mut() else { return Ok(()) };
        let pins = if watch.are_pins_to_count { count_pins(&self.conn)? } else { watch.told.pins };
        let now = TotalsTold { totals: find_item_totals(&self.conn)?, pins };
        watch.are_pins_to_count = false;
        if watch.told != now {
            (watch.watcher)(now);
            watch.told = now;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests;
