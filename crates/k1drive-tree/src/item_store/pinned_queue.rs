//! Whether a pin holds for each row, kept in the row, and the queue of the pinned files to
//! download that it makes: the files a pin holds for whose content is all there is to do.
//!
//! **State owned:** the column `is_pinned` of `items`, the partial index of the queue
//! (`items_pinned_to_download`) and the five triggers that keep the column, whoever writes:
//! after a mark of `pins` is made, changed or taken off (`items_pinned_mark_set`,
//! `items_pinned_mark_changed`, `items_pinned_mark_gone`), after a row is made
//! (`items_pinned_inserted`), and after a row's local parent or binding changed
//! (`items_pinned_moved`). No operation writes the column, and it is in no `Item`: a write of
//! the whole row (`item_row::write_item`) leaves it as it is.
//!
//! **What the column says.** A row's value is 0 when the folder does not show it and it is not
//! the root; else the mark of its own binding when it has one in `pins` (1 a pin, 0 an
//! exception); else its parent's value; the root with no mark has 0. That is, a pin holds for the
//! row: the nearest mark from the row up its local tree is a pin. Each trigger writes the row it
//! is run for and then the rows below it, down as far as rows change, since what does not change
//! of a directory changes nothing below it: a pin set on a directory writes what it holds once,
//! a file shown in a pinned directory writes itself. A trigger runs only when what it depends on
//! really changed: a commit and a listing write every column of a row, mostly with the same
//! values. `set_item_pin`'s `INSERT OR REPLACE` runs no trigger of the delete it makes
//! (`recursive_triggers` is off: nothing turns it on), and the insert's writes the new value.
//!
//! **The queue** is the rows of [`pinned_to_download`](crate::item_store::pinned_queue::pinned_to_download): a file a pin holds for that agrees on
//! everything — shown here and in the cloud, not unsent, not changed in the cloud — and whose
//! content is not on disk. Every writer of those columns takes a row in or out of the index in its
//! own statement; what is kept back is not in it.
//!
//! **Answers for:** whether a pin holds for an item, and whether one would with no mark of its
//! own, each one read by the key ([`find_is_pinned`](crate::item_store::pinned_queue::find_is_pinned), [`find_is_pinned_above`](crate::item_store::pinned_queue::find_is_pinned_above)); and the queue,
//! read in bounded parts from where the last read ended, round it
//! ([`list_pinned_files_to_download`](crate::item_store::pinned_queue::list_pinned_files_to_download)). The totals of the queue are `item_totals`'.
//!
//! **Tested without the rest:**
// test: the_column_says_what_the_marks_say_after_each_writer_of_marks_places_and_bindings
// test: the_root_answers_no_pin_and_what_is_below_a_pinned_root_answers_one
// test: a_write_of_the_same_values_writes_no_mark_below
// test: the_queue_is_read_from_where_it_was_left_and_round_its_end
// test: the_queue_holds_the_files_a_pin_holds_that_are_only_to_be_downloaded

use rusqlite::{params, Connection, OptionalExtension};

use super::item_row::{changed_in_cloud, item_from, ITEM_COLUMNS};
use crate::model::{Item, ItemKind, LocalItemId, NOT_ON_DISK};
use crate::TreeError;

/// SQL for "the row `row` (`NEW.`, `OLD.`, or the empty text) is a file a pin holds for that
/// agrees on everything and whose content is not on disk": the queue. The index
/// `items_pinned_to_download` holds these rows, and a query finds them by it when it asks in
/// these words, with the empty text.
pub(crate) fn pinned_to_download(row: &str) -> String {
    format!(
        "({row}is_pinned != 0 AND {row}kind = '{file}' AND {row}content_presence = '{NOT_ON_DISK}' AND {row}local_parent_id IS NOT NULL AND {row}cloud_parent_id IS NOT NULL \
         AND {row}unsent_since IS NULL AND NOT {changed})",
        file = ItemKind::File.as_str(),
        changed = changed_in_cloud(row)
    )
}

/// SQL for the value the column is to have of the row `item`, an alias of `items`: 0 for a row
/// the folder does not show that is not the root; else its own mark; else its parent's column.
fn own_value() -> String {
    format!(
        "(CASE WHEN item.local_parent_id IS NULL AND item.local_item_id != {root} THEN 0
              ELSE COALESCE((SELECT mark.is_kept != 0 FROM pins mark WHERE mark.drive_id = item.cloud_drive_id AND mark.id = item.cloud_item_id),
                            (SELECT parent.is_pinned FROM items parent WHERE parent.local_item_id = item.local_parent_id), 0) END)",
        root = LocalItemId::ROOT
    )
}

/// SQL that writes the column of the row whose id `start` says (SQL: a trigger's column, or a
/// subquery), and of the rows the folder shows below it, from it down as far as rows change.
/// One statement: the rows to write are found first, by what they hold before it, and each
/// written once. A row with a mark of its own keeps its value whatever is above it, and so does
/// what is below it.
fn written_from(start: &str) -> String {
    let own_value = own_value();
    format!(
        "UPDATE items SET is_pinned = NOT is_pinned WHERE local_item_id IN (
             WITH RECURSIVE written(id, value, is_changed) AS (
                 SELECT item.local_item_id, {own_value}, item.is_pinned IS NOT {own_value} FROM items item WHERE item.local_item_id = {start}
                 UNION
                 SELECT child.local_item_id, COALESCE(mark.is_kept != 0, written.value), 1
                     FROM written JOIN items child ON child.local_parent_id = written.id
                     LEFT JOIN pins mark ON mark.drive_id = child.cloud_drive_id AND mark.id = child.cloud_item_id
                     WHERE child.is_pinned IS NOT COALESCE(mark.is_kept != 0, written.value))
             SELECT id FROM written WHERE is_changed);"
    )
}

/// SQL for the row a mark of `pins` (`NEW.` or `OLD.`) is of: the row of its binding.
fn row_of_mark(mark: &str) -> String {
    format!("(SELECT local_item_id FROM items WHERE cloud_drive_id = {mark}drive_id AND cloud_item_id = {mark}id)")
}

/// The index of the queue and the five triggers that keep the column: what a new store is made
/// with, after `pins`, and what the step to version 38 makes (`schema::old_store`).
pub(crate) fn schema() -> String {
    let changed_binding = "OLD.local_parent_id IS NOT NEW.local_parent_id OR OLD.cloud_drive_id IS NOT NEW.cloud_drive_id OR OLD.cloud_item_id IS NOT NEW.cloud_item_id";
    format!(
        "CREATE INDEX items_pinned_to_download ON items(local_item_id) WHERE {queue};
         CREATE TRIGGER items_pinned_mark_set AFTER INSERT ON pins
             BEGIN {written_of_new_mark} END;
         CREATE TRIGGER items_pinned_mark_changed AFTER UPDATE ON pins
             WHEN OLD.is_kept IS NOT NEW.is_kept OR OLD.drive_id IS NOT NEW.drive_id OR OLD.id IS NOT NEW.id
             BEGIN {written_of_old_mark} {written_of_new_mark} END;
         CREATE TRIGGER items_pinned_mark_gone AFTER DELETE ON pins
             BEGIN {written_of_old_mark} END;
         CREATE TRIGGER items_pinned_inserted AFTER INSERT ON items
             WHEN NEW.local_parent_id IS NOT NULL
             BEGIN {written_of_row} END;
         CREATE TRIGGER items_pinned_moved AFTER UPDATE OF local_parent_id, cloud_drive_id, cloud_item_id ON items
             WHEN {changed_binding}
             BEGIN {written_of_row} END;",
        queue = pinned_to_download(""),
        written_of_new_mark = written_from(&row_of_mark("NEW.")),
        written_of_old_mark = written_from(&row_of_mark("OLD.")),
        written_of_row = written_from("NEW.local_item_id"),
    )
}

/// SQL for the rows a pin holds for, as `held(id)`, found anew from the marks: from each row the
/// folder shows that has a pin, and the root when it has one, down by what the folder shows in
/// it, and not into a row that has an exception. What the step to version 38 sets the column
/// from ([`set_pinned_anew`]), and what the tests hold the triggers' column against.
pub(crate) const HELD_BY_PIN: &str = "WITH RECURSIVE held(id) AS (
             SELECT items.local_item_id FROM pins JOIN items ON items.cloud_drive_id = pins.drive_id AND items.cloud_item_id = pins.id WHERE pins.is_kept = 1 AND (items.local_parent_id IS NOT NULL OR items.local_item_id = 1)
             UNION
             SELECT child.local_item_id FROM held JOIN items child INDEXED BY items_local_place ON child.local_parent_id = held.id
                 WHERE NOT EXISTS (SELECT 1 FROM pins WHERE pins.drive_id = child.cloud_drive_id AND pins.id = child.cloud_item_id AND pins.is_kept = 0))";

/// Sets the column of every row from the marks ([`HELD_BY_PIN`]): the step to version 38, once.
pub(crate) fn set_pinned_anew(conn: &Connection) -> Result<(), TreeError> {
    conn.execute_batch(&format!("{HELD_BY_PIN} UPDATE items SET is_pinned = local_item_id IN (SELECT id FROM held);"))?;
    Ok(())
}

/// Whether a pin holds for `item`: its column, for an item the folder shows. `false` for the
/// root, whose column holds its own mark for what is below it, for an item the folder does not
/// show and for an id with no row. One read by the key.
pub(super) fn find_is_pinned(conn: &Connection, item: LocalItemId) -> Result<bool, TreeError> {
    let is_pinned: Option<bool> = conn.prepare_cached("SELECT is_pinned != 0 AND local_parent_id IS NOT NULL FROM items WHERE local_item_id = ?1")?.query_row([item.as_i64()], |row| row.get(0)).optional()?;
    Ok(is_pinned.unwrap_or(false))
}

/// Whether `item` is in the queue: a file a pin holds that is only to be downloaded
/// ([`pinned_to_download`]). `false` for an id with no row. One read by the key.
pub(super) fn find_is_pinned_to_download(conn: &Connection, item: LocalItemId) -> Result<bool, TreeError> {
    let sql = format!("SELECT {} FROM items WHERE local_item_id = ?1", pinned_to_download(""));
    let is_queued: Option<bool> = conn.prepare_cached(&sql)?.query_row([item.as_i64()], |row| row.get(0)).optional()?;
    Ok(is_queued.unwrap_or(false))
}

/// Whether a pin would hold for `item` with no mark of its own: the column of its parent in the
/// folder, the root's own mark among them, so that an item at the top of a pinned root is held.
/// `false` for an item the folder does not show, the root and an id with no row. What a mark of
/// the item is decided against (`item_pins::decide_own_pin_mark`). One read by the key.
pub(super) fn find_is_pinned_above(conn: &Connection, item: LocalItemId) -> Result<bool, TreeError> {
    let sql = "SELECT COALESCE((SELECT parent.is_pinned != 0 FROM items parent WHERE parent.local_item_id = item.local_parent_id), 0) FROM items item WHERE item.local_item_id = ?1";
    let is_pinned: Option<bool> = conn.prepare_cached(sql)?.query_row([item.as_i64()], |row| row.get(0)).optional()?;
    Ok(is_pinned.unwrap_or(false))
}

/// The files of the queue, at most `limit` of them: by local item id from `from` on, and, where
/// fewer are there, from the first on up to `from`; from the first with no `from`. So a read
/// that begins where the one before stopped takes the queue round, and what could not be done
/// at its head is read again only when the reads come round to it. By the index of the queue.
pub(super) fn list_pinned_files_to_download(conn: &Connection, from: Option<LocalItemId>, limit: usize) -> Result<Vec<Item>, TreeError> {
    let sql = format!("SELECT {ITEM_COLUMNS} FROM items INDEXED BY items_pinned_to_download WHERE {} AND local_item_id >= ?1 AND local_item_id < ?2 ORDER BY local_item_id LIMIT ?3", pinned_to_download(""));
    let mut statement = conn.prepare_cached(&sql)?;
    let from = from.map_or(0, LocalItemId::as_i64);
    let mut items = statement.query_map(params![from, i64::MAX, limit as i64], item_from)?.collect::<Result<Vec<_>, _>>()?;
    if items.len() < limit && from > 0 {
        let left = limit - items.len();
        items.extend(statement.query_map(params![0, from, left as i64], item_from)?.collect::<Result<Vec<_>, _>>()?);
    }
    Ok(items)
}

#[cfg(test)]
pub(crate) mod tests;
