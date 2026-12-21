//! Which version of a file's content a thumbnail was last made for, kept by local item id, and
//! the files that want one.
//!
//! **State owned:** what tells that a thumbnail in the cache is of the content the row has
//! now: its content tag, its path and its time, and whether a thumbnail was written at all
//! (`is_written`, 0 where the cloud has none, refuses one or gives bytes that are no image).
//! Written by [`ItemStore::set_thumbnail_made`] and taken by
//! [`ItemStore::forget_thumbnail_marks`] alone.
//! Kept in a table of its own, `thumbnail_marks`, keyed by local item id, which goes with
//! the item's row by a trigger of its own (`thumbnail_marks_item_gone`). And, in the row,
//! `thumbnail_is_current`: the mark is of the row's cloud content and of the path the folder
//! shows it at now. Set by `set_thumbnail_made` for what it marks, taken by
//! `forget_thumbnail_marks`, and taken by two triggers, whoever writes: after a statement
//! changed the cloud's content of the row (`items_thumbnail_content_changed`), and after one
//! changed its local place, which for a directory is the path of every file below it
//! (`items_thumbnail_moved`: the cache names a thumbnail by the file's path). A content or a
//! place that changes and comes back makes the thumbnail again. The index of the files that
//! want one, `items_thumbnail_wanted`, holds the rows of [`HAS_THUMBNAIL_TYPE`](crate::item_store::thumbnail_marks::HAS_THUMBNAIL_TYPE) the folder
//! shows and the cloud has whose mark is not current. Version 38 of the schema made it in place
//! of `items_thumbnail_type`, which held every row of those types, and set the column from the
//! marks (`schema::old_store`).
//!
//! **Answers for:** the thumbnail filler's three questions (`desktop/thumbs.rs`): what to
//! make a thumbnail for, that one was made, and which of those written to look for in the
//! cache.
//!
//! **Tested without the rest:**
// test: the_shown_images_and_videos_without_a_thumbnail_of_their_content_are_candidates
// test: the_documents_a_thumbnail_is_made_for_are_candidates_and_plain_text_is_not
// test: a_file_whose_content_or_path_changed_since_its_thumbnail_is_a_candidate_again
// test: a_file_the_folder_does_not_show_is_no_candidate
// test: the_marks_that_stand_are_listed_in_batches_after_an_id
// test: a_forgotten_mark_makes_its_file_a_candidate_again
// test: a_listing_of_the_same_content_leaves_a_thumbnail_current
use std::path::PathBuf;

use rusqlite::types::Value;
use rusqlite::{params, params_from_iter};

use super::item_row::{content_values, find_item, item_from, CONTENT_COLUMNS, ITEM_COLUMNS};
use super::{find_path, ItemReader, ItemStore};
use crate::path_column::{path_from, path_value};
use crate::model::{ContentVersion, Item, LocalItemId};
use crate::TreeError;

/// A file a thumbnail is to be made for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThumbnailCandidate {
    pub item: Item,
    /// Where the folder shows it, relative to the root: the cache names a thumbnail by it.
    pub path: PathBuf,
}

/// A file whose mark stands and says a thumbnail was written: the cache is to hold it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThumbnailMark {
    pub item: LocalItemId,
    /// Where the folder shows it, relative to the root: the cache names a thumbnail by it.
    pub path: PathBuf,
}

/// SQL for "the MIME type the cloud gives for the row's content is one a thumbnail is made
/// for": an image's or a video's; PDF and PostScript; OpenDocument and Office Open XML;
/// the older Word, Excel and PowerPoint; EPUB. Not plain text: a folder of code would ask
/// for thousands of thumbnails. The index `items_thumbnail_wanted` holds those of them that
/// want a thumbnail ([`thumbnail_wanted`]).
pub(crate) const HAS_THUMBNAIL_TYPE: &str = concat!(
    "(cloud_mime LIKE 'image/%' OR cloud_mime LIKE 'video/%'",
    " OR cloud_mime IN ('application/pdf', 'application/postscript', 'application/msword', 'application/vnd.ms-excel', 'application/vnd.ms-powerpoint', 'application/epub+zip')",
    " OR cloud_mime LIKE 'application/vnd.oasis.opendocument.%' OR cloud_mime LIKE 'application/vnd.openxmlformats-officedocument.%')"
);

/// The table: one mark per item, by its local item id — the six columns of the content
/// the thumbnail was made for, the path it was made at, kept as a name of `items` is, and
/// whether a thumbnail was written; and the trigger that takes the mark with the item's row.
pub(crate) fn schema() -> String {
    String::from(
        "CREATE TABLE thumbnail_marks (
             marked_item_id INTEGER PRIMARY KEY,
             marked_size INTEGER NOT NULL, marked_mtime INTEGER, marked_mtime_nsec INTEGER, marked_hash TEXT, marked_content_tag TEXT, marked_change_count INTEGER,
             marked_path NOT NULL, is_written INTEGER NOT NULL DEFAULT 1);
         CREATE TRIGGER thumbnail_marks_item_gone AFTER DELETE ON items
             BEGIN DELETE FROM thumbnail_marks WHERE marked_item_id = OLD.local_item_id; END;"
    )
}

/// SQL for "the file wants a thumbnail": of a type one is made for, shown here and in the cloud,
/// with no mark of its content at its path now. The index `items_thumbnail_wanted` holds these
/// rows, and a query finds them by it when it asks in these words.
fn thumbnail_wanted() -> String {
    format!("({HAS_THUMBNAIL_TYPE} AND thumbnail_is_current = 0 AND local_parent_id IS NOT NULL AND cloud_parent_id IS NOT NULL)")
}

/// The index of the files that want a thumbnail and the two triggers that take
/// `thumbnail_is_current` off: what a new store is made with, and what the step to version 38
/// makes (`schema::old_store`).
pub(crate) fn wanted_schema() -> String {
    let content_columns = CONTENT_COLUMNS.map(|column| format!("cloud_{column}")).join(", ");
    let content_changed = CONTENT_COLUMNS.map(|column| format!("OLD.cloud_{column} IS NOT NEW.cloud_{column}")).join(" OR ");
    format!(
        "CREATE INDEX items_thumbnail_wanted ON items(local_item_id) WHERE {wanted};
         CREATE TRIGGER items_thumbnail_content_changed AFTER UPDATE OF {content_columns} ON items
             WHEN NEW.thumbnail_is_current != 0 AND ({content_changed})
             BEGIN UPDATE items SET thumbnail_is_current = 0 WHERE local_item_id = NEW.local_item_id; END;
         CREATE TRIGGER items_thumbnail_moved AFTER UPDATE OF local_parent_id, local_name ON items
             WHEN (OLD.local_parent_id IS NOT NEW.local_parent_id OR OLD.local_name IS NOT NEW.local_name) AND (NEW.kind = '{directory}' OR NEW.thumbnail_is_current != 0)
             BEGIN UPDATE items SET thumbnail_is_current = 0 WHERE thumbnail_is_current != 0 AND local_item_id IN (
                 WITH RECURSIVE below(id) AS (SELECT NEW.local_item_id UNION SELECT child.local_item_id FROM below JOIN items child ON child.local_parent_id = below.id)
                 SELECT id FROM below); END;",
        wanted = thumbnail_wanted(),
        directory = crate::model::ItemKind::Directory.as_str(),
    )
}

/// Sets `thumbnail_is_current` of every row of the types a thumbnail is made for that the folder
/// shows and the cloud has from its mark: of the content the cloud has now, at the path the
/// folder shows it at. One read of the path per such row with a mark of its content: the step to
/// version 38, once, before the index of the files that want one is made.
pub(crate) fn set_thumbnails_current_anew(conn: &rusqlite::Connection) -> Result<(), TreeError> {
    let sql = format!(
        "SELECT local_item_id, marked_path FROM items JOIN thumbnail_marks ON marked_item_id = local_item_id
         WHERE {HAS_THUMBNAIL_TYPE} AND local_parent_id IS NOT NULL AND cloud_parent_id IS NOT NULL AND {is_of_content}",
        is_of_content = is_of_content()
    );
    let marked: Vec<(LocalItemId, PathBuf)> = conn.prepare(&sql)?.query_map([], |row| Ok((LocalItemId::new(row.get(0)?), path_from(row.get_ref(1)?))))?.collect::<Result<_, _>>()?;
    let mut set = conn.prepare("UPDATE items SET thumbnail_is_current = 1 WHERE local_item_id = ?1")?;
    for (item, marked_path) in marked {
        if find_path(conn, item)?.as_ref() == Some(&marked_path) {
            set.execute([item.as_i64()])?;
        }
    }
    Ok(())
}

/// SQL for "the mark is of the content the cloud has now", over a row of `items` joined with
/// its mark.
fn is_of_content() -> String {
    CONTENT_COLUMNS.map(|column| format!("marked_{column} IS cloud_{column}")).join(" AND ")
}

impl ItemReader<'_> {
    /// The files that want a thumbnail ([`thumbnail_wanted`]): shown here and in the cloud, of a
    /// MIME type one is made for ([`HAS_THUMBNAIL_TYPE`]), with no thumbnail of the content the
    /// cloud has now at the path they are at; by local item id, after `after`, at most `limit`,
    /// each with its path. Called by the thumbnail filler after a listing ended and after steps
    /// changed the folder. By the index of those files: one read per directory above each file
    /// read, for its path.
    pub fn list_thumbnail_candidates(&self, after: Option<LocalItemId>, limit: usize) -> Result<Vec<ThumbnailCandidate>, TreeError> {
        let sql = format!("SELECT {ITEM_COLUMNS} FROM items INDEXED BY items_thumbnail_wanted WHERE {} AND local_item_id > ?1 ORDER BY local_item_id LIMIT ?2", thumbnail_wanted());
        let rows = self.conn().prepare_cached(&sql)?.query_map(params![after.map_or(0, LocalItemId::as_i64), limit as i64], item_from)?.collect::<Result<Vec<_>, _>>()?;
        let mut candidates = Vec::with_capacity(rows.len());
        for item in rows {
            if let Some(path) = find_path(self.conn(), item.local_item_id)? {
                candidates.push(ThumbnailCandidate { item, path });
            }
        }
        Ok(candidates)
    }

    /// The marks that stand and say a thumbnail was written: of a file the folder shows
    /// that the cloud has, of the content the cloud has now, at the path the file is at; by
    /// local item id, after `after`, at most `limit`. Called by the thumbnail filler when
    /// it looks into the cache. The marks are read by their key and the content compared in
    /// the statement; the path is read for each mark of the content, one read per directory
    /// above its file, as [`list_thumbnail_candidates`](Self::list_thumbnail_candidates)
    /// reads it.
    pub fn list_thumbnail_marks(&self, after: Option<LocalItemId>, limit: usize) -> Result<Vec<ThumbnailMark>, TreeError> {
        let sql = format!(
            "SELECT marked_item_id, marked_path FROM thumbnail_marks JOIN items ON local_item_id = marked_item_id
             WHERE marked_item_id > ?1 AND is_written AND local_parent_id IS NOT NULL AND cloud_parent_id IS NOT NULL AND {is_of_content}
             ORDER BY marked_item_id LIMIT ?2",
            is_of_content = is_of_content()
        );
        let mut marks = Vec::new();
        let mut after = after.map_or(0, LocalItemId::as_i64);
        // The marks of the content, a bounded number at a time, until enough of them are at
        // the path their file is at.
        while marks.len() < limit {
            let mut statement = self.conn().prepare_cached(&sql)?;
            let rows = statement
                .query_map(params![after, limit as i64], |row| Ok((LocalItemId::new(row.get(0)?), path_from(row.get_ref(1)?))))?
                .collect::<Result<Vec<_>, _>>()?;
            let Some((last, _)) = rows.last() else { break };
            after = last.as_i64();
            let is_last_read = rows.len() < limit;
            for (item, marked_path) in rows {
                if find_path(self.conn(), item)?.as_ref() == Some(&marked_path) {
                    marks.push(ThumbnailMark { item, path: marked_path });
                }
            }
            if is_last_read {
                break;
            }
        }
        marks.truncate(limit);
        Ok(marks)
    }
}

impl ItemStore<'_> {
    /// What the cloud's answer for the file `item` at `path` settled for `content`: a
    /// thumbnail written into the cache (`is_written`), or none to be had of it. Nothing is
    /// written when the row's cloud content is another by now. The mark is current where `path`
    /// is the one the folder shows the file at now: the file wants no thumbnail any more. Called
    /// by the thumbnail filler. One transaction.
    pub fn set_thumbnail_made(&mut self, item: LocalItemId, content: &ContentVersion, path: &std::path::Path, is_written: bool) -> Result<(), TreeError> {
        self.write(|tx| {
            let content_now = find_item(tx, item)?.and_then(|row| row.cloud).and_then(|cloud| cloud.content);
            if content_now.as_ref() != Some(content) {
                return Ok(());
            }
            let mut values: Vec<Value> = vec![item.as_i64().into()];
            values.extend(content_values(Some(content)));
            values.push(path_value(path));
            values.push(is_written.into());
            let columns = CONTENT_COLUMNS.map(|column| format!("marked_{column}")).join(", ");
            tx.prepare_cached(&format!("INSERT OR REPLACE INTO thumbnail_marks (marked_item_id, {columns}, marked_path, is_written) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"))?.execute(params_from_iter(values))?;
            let is_current = find_path(tx, item)?.as_deref() == Some(path);
            tx.prepare_cached("UPDATE items SET thumbnail_is_current = ?2 WHERE local_item_id = ?1")?.execute(params![item.as_i64(), is_current])?;
            Ok(())
        })
    }

    /// The marks of `items` are gone: their files are candidates again. Called by the
    /// thumbnail filler for the files whose thumbnail the cache does not hold whole. One
    /// transaction; an item with no mark is passed over.
    pub fn forget_thumbnail_marks(&mut self, items: &[LocalItemId]) -> Result<(), TreeError> {
        self.write(|tx| {
            let mut statement = tx.prepare_cached("DELETE FROM thumbnail_marks WHERE marked_item_id = ?1")?;
            let mut wanted = tx.prepare_cached("UPDATE items SET thumbnail_is_current = 0 WHERE local_item_id = ?1 AND thumbnail_is_current != 0")?;
            for item in items {
                statement.execute([item.as_i64()])?;
                wanted.execute([item.as_i64()])?;
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests;
