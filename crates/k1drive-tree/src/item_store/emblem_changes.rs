//! Which emblems of the folder may have changed by what a job wrote into the rows: noted by
//! triggers, whoever writes, and told after the job.
//!
//! **State owned:** on the connection a watcher is given to
//! ([`TreeStore::watch_emblem_changes`]), and nowhere in the store's file: a table of the notes
//! and the triggers that write it, both `temp`, of that connection alone. A transaction taken
//! back takes its notes back. The store's thread hands the notes to the watcher after each job
//! and forgets them ([`TreeStore::report_emblem_changes`]).
//!
//! **What is noted** ([`notes`]), of all that the mount answers an emblem from:
//!
//! - an item that turned to or from unsent and not left here (`counts_below::is_unsent_item`),
//!   one whose refusal for good came to be remembered or was forgotten, and one with a refusal
//!   whose unsent change, place or content is written: the refusal is of what was there before,
//!   and may stand no more (`ItemMemory::split_by_standing`) with no write of the memory;
//! - a directory whose count of files, of online-only files or of unsent items below turned to
//!   or from 0: the one change of a count its emblem shows;
//! - the whole folder, as the row of the root, for what a pin or an exception changes: a mark
//!   says something of all that is below it, and of each directory above it. Those are a write
//!   of `pins`; a binding that has a mark and came to a row or left it, with no write of `pins`;
//!   and an exception that moved, by itself or with a directory above it.
//!
//! What an emblem takes from memory, and not from the rows — the plan's answers, the running
//! downloads —, is told by who holds it.
//!
//! **What is told** ([`decide_items_to_tell`]): the items one by one; a directory in place of
//! more than [`TOLD_ONE_BY_ONE`] items in it, since they are shown only where it is, and whoever
//! shows it asks again for all that is in it once; the whole folder alone when it is noted.
//!
//! **Answers for:** no writer of the rows has to say that an emblem changed.
//!
//! **Tested without the rest:**
// test: an_item_is_told_when_it_turns_unsent_or_agreed_and_not_when_it_is_written_the_same
// test: a_change_of_the_ignored_names_tells_the_items_it_turned
// test: a_refusal_that_comes_is_replaced_or_forgotten_is_told
// test: a_refused_item_that_is_written_is_told
// test: a_merge_and_a_commit_towards_the_cloud_tell_the_item_that_is_agreed_and_a_pin_handed_over_the_whole_folder
// test: a_mark_of_a_pin_set_or_gone_tells_the_whole_folder_once
// test: a_pin_that_goes_over_to_another_item_with_its_binding_tells_the_whole_folder
// test: an_exception_that_moves_tells_the_whole_folder_and_a_directory_with_none_below_does_not
// test: more_items_of_one_directory_than_are_told_one_by_one_are_told_as_the_directory
// test: a_job_taken_back_tells_nothing
// test: the_directories_whose_count_turned_to_or_from_0_are_told_after_the_job

use std::collections::{BTreeMap, BTreeSet};

use super::counts_below::is_unsent_item;
use super::item_pins::exception_below;
use crate::model::{ItemKind, LocalItemId};
use crate::{TreeError, TreeStore};

/// How many items of one directory are told one by one; more are told as the directory.
const TOLD_ONE_BY_ONE: usize = 16;

/// What a job changed of the emblems.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmblemChanges {
    /// The emblems of these items the folder shows, each a file, or a directory with all that is
    /// shown in it. The root is none of them.
    Items(Vec<LocalItemId>),
    /// Any emblem of the folder.
    WholeFolder,
}

/// Told, after a job of the store's thread that may have changed emblems, which.
pub type EmblemChangesWatcher = Box<dyn Fn(EmblemChanges) + Send>;

/// The table of the notes and the triggers that write them, of the watching connection alone.
fn notes() -> String {
    let (was_unsent, is_unsent) = (is_unsent_item("OLD."), is_unsent_item("NEW."));
    let note = |row: &str| format!("BEGIN INSERT OR IGNORE INTO emblem_changes (local_item_id) VALUES ({row}); END;");
    let note_whole_folder = note(&LocalItemId::ROOT.to_string());
    let has_mark = |row: &str| format!("EXISTS (SELECT 1 FROM pins WHERE pins.drive_id = {row}cloud_drive_id AND pins.id = {row}cloud_item_id)");
    let is_refused = "refusal_reason IS NOT NULL";
    format!(
        "CREATE TEMP TABLE IF NOT EXISTS emblem_changes (local_item_id INTEGER PRIMARY KEY);
         CREATE TEMP TRIGGER IF NOT EXISTS emblem_changes_counts AFTER UPDATE OF files_below, online_only_below, unsent_below ON main.items
             WHEN NEW.local_parent_id IS NOT NULL AND ((OLD.files_below = 0) != (NEW.files_below = 0)
                 OR (OLD.online_only_below = 0) != (NEW.online_only_below = 0) OR (OLD.unsent_below = 0) != (NEW.unsent_below = 0))
             {note_new_item}
         CREATE TEMP TRIGGER IF NOT EXISTS emblem_changes_unsent
             AFTER UPDATE OF local_parent_id, cloud_item_id, unsent_since, is_name_ignored, is_below_ignored_directory ON main.items
             WHEN {was_unsent} != {is_unsent}
             {note_new_item}
         CREATE TEMP TRIGGER IF NOT EXISTS emblem_changes_refusal_kept BEFORE INSERT ON main.step_memory
             WHEN (NEW.{is_refused}) != EXISTS (SELECT 1 FROM step_memory WHERE step_memory.local_item_id = NEW.local_item_id AND step_memory.{is_refused})
             {note_new_item}
         CREATE TEMP TRIGGER IF NOT EXISTS emblem_changes_refusal_changed AFTER UPDATE OF refusal_reason ON main.step_memory
             WHEN (OLD.{is_refused}) != (NEW.{is_refused})
             {note_new_item}
         CREATE TEMP TRIGGER IF NOT EXISTS emblem_changes_refusal_forgotten AFTER DELETE ON main.step_memory
             WHEN OLD.{is_refused}
             {note_old_item}
         CREATE TEMP TRIGGER IF NOT EXISTS emblem_changes_refused_item
             AFTER UPDATE OF unsent_since, local_parent_id, local_name, local_size, local_mtime, local_mtime_nsec, local_hash, local_content_tag, local_change_count ON main.items
             WHEN EXISTS (SELECT 1 FROM step_memory WHERE step_memory.local_item_id = NEW.local_item_id AND step_memory.{is_refused})
             {note_new_item}
         CREATE TEMP TRIGGER IF NOT EXISTS emblem_changes_mark_set AFTER INSERT ON main.pins {note_whole_folder}
         CREATE TEMP TRIGGER IF NOT EXISTS emblem_changes_mark_changed AFTER UPDATE ON main.pins {note_whole_folder}
         CREATE TEMP TRIGGER IF NOT EXISTS emblem_changes_mark_gone AFTER DELETE ON main.pins {note_whole_folder}
         CREATE TEMP TRIGGER IF NOT EXISTS emblem_changes_binding AFTER UPDATE OF cloud_drive_id, cloud_item_id ON main.items
             WHEN (OLD.cloud_drive_id IS NOT NEW.cloud_drive_id OR OLD.cloud_item_id IS NOT NEW.cloud_item_id) AND ({had_mark} OR {has_mark})
             {note_whole_folder}
         CREATE TEMP TRIGGER IF NOT EXISTS emblem_changes_place AFTER UPDATE OF local_parent_id ON main.items
             WHEN OLD.local_parent_id IS NOT NEW.local_parent_id AND (
                 EXISTS (SELECT 1 FROM pins WHERE pins.drive_id = NEW.cloud_drive_id AND pins.id = NEW.cloud_item_id AND pins.is_kept = 0)
                 OR (NEW.kind = '{directory}' AND OLD.local_parent_id IS NOT NULL AND NEW.local_parent_id IS NOT NULL AND {exception_below}))
             {note_whole_folder}",
        note_new_item = note("NEW.local_item_id"),
        note_old_item = note("OLD.local_item_id"),
        had_mark = has_mark("OLD."),
        has_mark = has_mark("NEW."),
        directory = ItemKind::Directory.as_str(),
        exception_below = exception_below("NEW.local_item_id"),
    )
}

/// What is told of the items `noted`, each with the directory the folder shows it in; `None`
/// for one it does not show, of which nothing is told, and for the root, which stands for the
/// whole folder. Pure.
fn decide_items_to_tell(noted: &[(LocalItemId, Option<LocalItemId>)]) -> EmblemChanges {
    if noted.iter().any(|(item, _)| *item == LocalItemId::ROOT) {
        return EmblemChanges::WholeFolder;
    }
    let mut by_directory: BTreeMap<LocalItemId, Vec<LocalItemId>> = BTreeMap::new();
    for (item, directory) in noted {
        if let Some(directory) = directory {
            by_directory.entry(*directory).or_default().push(*item);
        }
    }
    let mut items = BTreeSet::new();
    for (directory, in_it) in by_directory {
        match in_it.len() {
            0..=TOLD_ONE_BY_ONE => items.extend(in_it),
            _ if directory == LocalItemId::ROOT => return EmblemChanges::WholeFolder,
            _ => {
                items.insert(directory);
            }
        }
    }
    EmblemChanges::Items(items.into_iter().collect())
}

impl TreeStore {
    /// From now on `watcher` is told, after each job of the store's thread, which emblems the
    /// job may have changed ([`EmblemChanges`]); it replaces the watcher before. Called by the
    /// mount's build on the store's thread, with the announcer of the folder's emblems.
    pub fn watch_emblem_changes(&mut self, watcher: EmblemChangesWatcher) -> Result<(), TreeError> {
        self.note_emblem_changes()?;
        self.emblem_changes_watcher = Some(watcher);
        Ok(())
    }

    /// What changes an emblem is noted from now on, on this connection. For either watcher: the
    /// totals' is told the number of the pins by the notes too.
    pub(super) fn note_emblem_changes(&mut self) -> Result<(), TreeError> {
        Ok(self.conn.execute_batch(&notes())?)
    }

    /// Hands what was noted since the last call to the watcher, and forgets it; the pins are
    /// counted again where the whole folder was noted, as every change of their number notes it
    /// ([`report_item_totals`](Self::report_item_totals), called next). A read that fails
    /// leaves the notes for after the next job. Called by the store's thread after each job,
    /// once the job's transaction is committed or dropped. Nothing without a watcher.
    pub(crate) fn report_emblem_changes(&mut self) -> Result<(), TreeError> {
        if self.emblem_changes_watcher.is_none() && self.item_totals_watch.is_none() {
            return Ok(());
        }
        let noted: Vec<(LocalItemId, Option<LocalItemId>)> = self
            .conn
            .prepare_cached("SELECT noted.local_item_id, items.local_parent_id FROM temp.emblem_changes noted LEFT JOIN items ON items.local_item_id = noted.local_item_id")?
            .query_map([], |row| Ok((LocalItemId::new(row.get(0)?), row.get::<_, Option<i64>>(1)?.map(LocalItemId::new))))?
            .collect::<Result<_, _>>()?;
        if noted.is_empty() {
            return Ok(());
        }
        self.conn.prepare_cached("DELETE FROM temp.emblem_changes")?.execute([])?;
        let changes = decide_items_to_tell(&noted);
        if let (EmblemChanges::WholeFolder, Some(watch)) = (&changes, self.item_totals_watch.as_mut()) {
            watch.count_pins_again();
        }
        match &self.emblem_changes_watcher {
            Some(watcher) if changes != EmblemChanges::Items(Vec::new()) => watcher(changes),
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
