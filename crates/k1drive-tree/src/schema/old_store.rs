//! What becomes of a store that an older version of the daemon left: the one place where
//! it is decided.
//!
//! **State owned:** none. [`decide_old_store`] is a pure function of what the file says of
//! itself; [`TreeStore::open_with_origin`] performs its answer, and `TreeStore::open` is
//! that call with the origin left out.
//!
//! **Answers for:** a store of any other version than
//! this build's is rebuilt, as one that was lost is, but for the versions just before,
//! which are brought to this build's in place where the change between them adds, renames
//! or makes an index anew — a rebuild loses the pins and the activity log, which an added
//! column, a renamed one, an index made from the rows or a full listing asked for is no
//! reason for.
//! The cases, by what the file says of itself:
//!
//! - *this build's version*: used as it is.
//! - *no file, or a database with no table*: the schema is made.
//! - *a version before* (`MIGRATED_VERSIONS`): migrated in place, in one
//!   transaction with the new version's number; what it held is all there.
//! - *any other version* — an older one, a newer daemon's — *no version, not a database*:
//!   made anew, as a store that was lost is. What is on disk is found again by the check at
//!   start.
//!
//! **The migration steps**, in one transaction:
//!
//! - version 39, to a store of any version from 31 on but 32. For the shortcuts to SharePoint
//!   libraries, which are shown from then on, it adds the columns [`COLUMNS_OF_39`] of
//!   `cloud_file_systems`: what drive each shared folder is in, whether it is its root, and the last
//!   answer about a library. Every one the store has is in a person's OneDrive. A store that holds a shortcut skipped for its library asks for one full
//!   listing, as a listing of changes does not name it while it does not change; any other asks the
//!   cloud for nothing;
//! - version 38, to a store of version 31, 33, 34, 35, 36 or 37. For the queue of the pinned files
//!   to download, the totals the bus shows and the files that want a thumbnail, which no read
//!   finds by a walk of the rows from then on, it adds the columns [`COLUMNS_OF_38`] of `items`:
//!   whether a pin holds for each row is set from the marks as the walk down from the pins found it
//!   (`pinned_queue::HELD_BY_PIN`), and whether a row's thumbnail is of its content and path now
//!   from its mark, with one read of its path. Then the index of the queue and its triggers, the
//!   table of the totals, counted from the rows with a block of 0 — the first start sets the
//!   block of the backing directory's filesystem and sums the space on disk in it
//!   (`ItemStore::set_block_size`) — and its triggers; and the index of the files that want a
//!   thumbnail with its triggers, in place of the index of every file of those types. Nothing is
//!   asked of the cloud;
//! - version 37, to a store of version 31, 33, 34, 35 or 36. For the names longer than Linux takes,
//!   which the folder shows shortened from then on ([`crate::shown_name`]), it adds the columns
//!   [`COLUMNS_OF_37`] of `items` and `request_records`. Every row the cloud has a place of is given
//!   the name the cloud has it under: its shown one, without the number and a web link's extension
//!   where it has them. A row whose shown name is longer than Linux takes is shown under the
//!   shortened one, whatever its placement: a folder shown at its own shortcut may be placed again
//!   with no listing naming it. A row skipped as too long is placed, or one of a reserved name where
//!   its name begins so; the plan shows it as an item that came, and the end of the next listing
//!   numbers two shortened to one. No full listing is asked for: until it ended the rows would have
//!   wrong own names. The index of web links goes, for the index of the rows shown under another
//!   name than their own, and a move on record is given the own name it leaves its item under. A
//!   numbered row whose name was cut for its number keeps what the cut left as its own name until a
//!   listing names its item; nothing is sent by it;
//! - version 36, to a store of version 31, 33, 34 or 35. For the folders shared with the account it
//!   adds the columns [`COLUMNS_OF_36`] of `items` and `step_memory` and the index of a cloud file
//!   system's rows, the table `cloud_file_systems`, and the drive of every pin. Every row is of the
//!   account's own file system, whose row in the table takes what `meta` kept of it: the drive, the
//!   change cursor, the listing under way and the full listing asked for; its root is the one row 1
//!   is bound to. `pins` is made anew, each pin with the drive of its binding's row, as a store
//!   before 36 has one drive; a pin of no row was of nothing and goes. A personal drive's id of 15
//!   digits, which Graph gave without its leading zero, is given it in every column that names a
//!   drive and in `meta`, as `DriveId` spells it from 36 on. For the OneNote notebooks, which are
//!   files from then on, it makes the triggers of a row's parents anew: the cloud may have items
//!   below a file; and a notebook the store holds as a directory (a row placed `skipped:onenote`)
//!   is one of a kind the folder cannot show. And a OneDrive store asks for one full listing
//!   ([`FullListingCause::MissingCloudFacts`](crate::FullListingCause::MissingCloudFacts)), which
//!   writes the two kinds of rows an older build wrote otherwise, as a listing of changes names
//!   neither while it does not change: a shortcut, a file skipped as shared there, is a directory
//!   with its target, and a notebook a file;
//! - version 35 adds the columns [`COLUMNS_OF_35`] of `items` and `request_records`, for
//!   Google Drive: the duplicate number and the web link extension of a cloud name, and the
//!   id a new item was asked to be made with, to a store of version 31, 33 or 34. A
//!   store before 35 is OneDrive's: none of its rows has either, and its folded names
//!   are folded by OneDrive's rule, which a store with no rule set has;
//! - version 34 renames what said OneDrive for the cloud's side: the columns
//!   ([`decide_column_name_of_34`](crate::schema::old_store::decide_column_name_of_34)),
//!   the indexes of `items` that named it (made anew under today's names) and the keys of
//!   `meta` of the change feed (`delta_link`, `listing_next_link`), in a store of version
//!   31 or 33;
//! - version 33 adds the columns `files_below`, `online_only_below` and `unsent_below` of
//!   `items`, counted from the rows, and the triggers that keep them, to a store of version
//!   31. Every count is counted anew and the triggers are this version's, for a store of 33
//!   too.
//!
//! A store of any older version is rebuilt.
//!
//! **Tested without the rest:**
// test: a_store_of_todays_version_is_used
// test: a_store_of_an_older_version_is_rebuilt_and_never_migrated
// test: a_store_of_a_version_before_is_migrated_in_place_and_keeps_what_it_held
// test: a_store_before_36_that_holds_a_notebook_as_a_directory_has_it_as_a_file_after_one_full_listing
// test: a_store_of_36_is_given_own_names_and_shows_a_long_name_shortened_with_no_full_listing
// test: a_column_of_a_store_before_34_is_named_as_the_clouds_and_any_other_keeps_its_name
// test: a_shortcut_an_older_build_skipped_as_shared_is_written_with_its_target_after_the_step_to_36
// test: a_personal_drive_id_stored_without_its_leading_zero_is_given_it_by_the_step_to_36
// test: the_cursor_and_the_listing_under_way_meta_kept_are_the_own_file_systems_after_the_step_to_36
// test: a_store_before_39_lists_the_drive_anew_only_where_a_library_was_skipped
// test: a_store_of_an_unknown_version_is_rebuilt
// test: a_file_that_is_no_database_is_rebuilt
// test: a_store_that_cannot_be_read_for_another_reason_is_left_alone
// test: where_there_is_no_store_one_is_made
// test: the_version_a_stores_file_says_is_read_without_changing_the_file
// test: a_stores_file_that_cannot_be_opened_is_an_error_and_no_version

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};

use k1drive_cloud::web_link::strip_extension;
use k1drive_cloud::{DriveKind, NameRule};
use k1drive_fs::directory_entry_name::{NAME_MAX, RESERVED_PREFIX};

use super::{at_version, cloud_indexes, parent_kept_trigger, parent_triggers, CLOUD_FILE_SYSTEM_INDEX, COLUMNS_OF_35, COLUMNS_OF_36, COLUMNS_OF_37, COLUMNS_OF_38, COLUMNS_OF_39, NOT_UNDER_OWN_NAME_INDEX, PARENT_TRIGGERS, PINS_TABLE, SCHEMA_VERSION};
use crate::cloud_file_system::CloudFileSystemId;
use crate::item_store::{
    ask_full_listing, cloud_file_systems_schema, count_below_anew, count_totals_anew, counts_below_schema, item_totals_schema, pinned_queue_schema, set_pinned_anew, set_thumbnails_current_anew, thumbnail_wanted_schema, FullListingCause,
    COUNTS_BELOW_COLUMNS, COUNTS_BELOW_TRIGGERS, NOT_PLACED,
};
use crate::model::{encode_placement, LocalItemId, Placement, SkipReason};
use crate::path_column::{path_from, path_value};
use crate::shown_name::make_shown_name;
use crate::{meta, FoldedName, TreeError};

/// The versions before this build's, the oldest first: those a store is brought from in place
/// ([`migrate`]).
const MIGRATED_VERSIONS: [&str; 7] = ["31", "33", "34", "35", "36", "37", "38"];

/// The indexes of `items` whose names said `onedrive` before version 34, dropped by
/// [`migrate`] and made anew under today's names (`schema::cloud_indexes`).
const INDEXES_BEFORE_34: [&str; 4] = ["items_onedrive_item", "items_onedrive_place", "items_onedrive_folded_place", "items_changed_in_onedrive"];

/// The keys of `meta` version 34 renamed: (before, from 34 on).
const META_KEYS_BEFORE_34: [(&str, &str); 2] = [("delta_link", "change_cursor"), ("listing_next_link", "listing_next_page")];

/// The keys of `meta` before version 36 that say of the account's drive what its own row of
/// `cloud_file_systems` says from then on.
const META_KEYS_BEFORE_36: [&str; 8] = ["drive_id", "root_item_id", "change_cursor", "listing_under_way", "full_listing_under_way", "listing_began_at_count", "listing_next_page", "full_listing_requested"];

/// What a column of a store before version 34 is named from 34 on, or `None` where its name
/// stays: OneDrive's words for the cloud's side become the cloud's — `onedrive_*` is
/// `cloud_*`, a content's cTag (`ctag`, `*_ctag`) its content tag, an eTag (`etag`,
/// `onedrive_etag`, `mismatched_etag`) the item's tag. Pure.
pub(super) fn decide_column_name_of_34(column: &str) -> Option<String> {
    let renamed = match column {
        "onedrive_etag" => "cloud_item_tag".to_owned(),
        "mismatched_etag" => "mismatched_item_tag".to_owned(),
        "etag" => "item_tag".to_owned(),
        "ctag" => "content_tag".to_owned(),
        _ => {
            let renamed = column.replace("onedrive_", "cloud_");
            match renamed.strip_suffix("_ctag") {
                Some(of) => format!("{of}_content_tag"),
                None => renamed,
            }
        }
    };
    (renamed != column).then_some(renamed)
}

/// What the file at the store's path says of itself, before anything is changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredVersion {
    /// No file, or a database with no table: a store is made.
    NoStore,
    /// A store that says its version.
    Version(String),
    /// Tables and no version: a build that died while it made them.
    NoVersion,
    /// SQLite says the file is no database, or is corrupt.
    NotADatabase,
}

/// What `TreeStore::open` does with the store it found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OldStoreDecision {
    /// This build's version: nothing to do.
    Use,
    /// No store: the schema is made.
    Make,
    /// A version before this build's, which this build's differs from only by what it
    /// adds and by an index made anew: the store is brought to this build's in place
    /// ([`migrate`]) and then used, with everything it held.
    Migrate,
    /// The file is removed and the store made empty; the folder's start then goes the way
    /// of a store that was lost.
    Rebuild,
}

/// How the store the folder's start was given came to be: what the start does next depends
/// on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreOrigin {
    /// It was there, of this build's version.
    Kept,
    /// It was made empty: there was none, or the one there could not be used. The check at
    /// start binds the marked entries, and the first listing is a full one.
    MadeEmpty,
}

/// What to do with a store that says `stored` of itself. Pure: the cases are in the
/// module's doc. Called by `TreeStore::open_with_origin` before anything is written.
pub fn decide_old_store(stored: &StoredVersion) -> OldStoreDecision {
    match stored {
        StoredVersion::NoStore => OldStoreDecision::Make,
        StoredVersion::Version(version) if version == SCHEMA_VERSION => OldStoreDecision::Use,
        StoredVersion::Version(version) if MIGRATED_VERSIONS.contains(&version.as_str()) => OldStoreDecision::Migrate,
        StoredVersion::Version(_) | StoredVersion::NoVersion | StoredVersion::NotADatabase => OldStoreDecision::Rebuild,
    }
}

/// Brings the store behind `conn`, which is of `stored`, one of [`MIGRATED_VERSIONS`], to
/// this build's version: before 34, version 34's renames ([`rename_for_34`]) and the counts
/// below each directory ([`count_below_for_33`]); before 35, version 35's columns
/// ([`COLUMNS_OF_35`]); before 36, version 36's step ([`bring_to_36`]); before 37, version 37's
/// ([`bring_to_37`]); before 38, version
/// 38's ([`bring_to_38`]); then version 39's ([`bring_to_39`]). One transaction with the version's
/// number: a crash or an error leaves the store at the version it had.
fn migrate(conn: &Connection, stored: &StoredVersion) -> Result<(), TreeError> {
    let version = match stored {
        StoredVersion::Version(version) => version.as_str(),
        StoredVersion::NoStore | StoredVersion::NoVersion | StoredVersion::NotADatabase => "",
    };
    let place = |version: &str| MIGRATED_VERSIONS.iter().position(|migrated| *migrated == version);
    // A version this build does not migrate is never given here; were it, every step is taken.
    let is_before = |later: &str| place(version).unwrap_or(0) < place(later).unwrap_or(MIGRATED_VERSIONS.len());
    at_version(conn, SCHEMA_VERSION, |tx| {
        if is_before("34") {
            rename_for_34(tx)?;
            count_below_for_33(tx)?;
        }
        if is_before("35") {
            add_columns(tx, &COLUMNS_OF_35)?;
        }
        if is_before("36") {
            bring_to_36(tx)?;
        }
        if is_before("37") {
            bring_to_37(tx)?;
        }
        if is_before("38") {
            bring_to_38(tx)?;
        }
        bring_to_39(tx, is_before("36"))
    })
}

/// Adds the columns `columns`, each to its table.
fn add_columns(tx: &Connection, columns: &[(&str, &str)]) -> Result<(), TreeError> {
    let batch: String = columns.iter().map(|(table, column)| format!("ALTER TABLE {table} ADD COLUMN {column};")).collect();
    Ok(tx.execute_batch(&batch)?)
}

/// Version 36's step in the store behind `tx`: what the shared folders ([`add_cloud_file_systems_for_36`])
/// and the OneNote notebooks ([`let_files_hold_items_for_36`]) need, and in a OneDrive store,
/// which alone has either, the drive ids as they are spelled now and the full listing that names
/// every shortcut with its target and every notebook as a file.
fn bring_to_36(tx: &Connection) -> Result<(), TreeError> {
    let is_onedrive = meta::name_rule(tx)? != NameRule::NotUnique;
    if is_onedrive {
        give_drive_ids_their_zero_for_36(tx)?;
    }
    add_cloud_file_systems_for_36(tx)?;
    let_files_hold_items_for_36(tx)?;
    if is_onedrive {
        ask_full_listing(tx, FullListingCause::MissingCloudFacts)?;
    }
    Ok(())
}

/// The cloud file system of every row and its index, the table of the file systems with what
/// `meta` kept of the account's own, the trigger that keeps the row one is shown at, the column of
/// a confirmed removal, and the pins by the drive of their binding's row: part of version 36's
/// step.
fn add_cloud_file_systems_for_36(tx: &Connection) -> Result<(), TreeError> {
    add_columns(tx, &COLUMNS_OF_36)?;
    let kept = |key: &str| format!("(SELECT value FROM meta WHERE key = '{key}')");
    let is_under_way = format!("{} IS NOT NULL", kept("listing_under_way"));
    Ok(tx.execute_batch(&format!(
        "DROP INDEX items_seen_in_full_listing;
         {CLOUD_FILE_SYSTEM_INDEX}
         {cloud_file_systems}
         DROP TRIGGER items_parent_kept;
         {parent_kept}
         UPDATE cloud_file_systems SET
             drive_id = COALESCE((SELECT cloud_drive_id FROM items WHERE local_item_id = {root}), {drive}),
             folder_id = (SELECT cloud_item_id FROM items WHERE local_item_id = {root}),
             change_cursor = {change_cursor},
             listing_id = CAST({listing} AS INTEGER),
             is_listing_full = CASE WHEN {is_under_way} THEN {full_listing} IS NOT NULL END,
             listing_began_at_count = CASE WHEN {is_under_way} THEN COALESCE(CAST({began_at_count} AS INTEGER), 0) END,
             listing_next_page = CASE WHEN {is_under_way} THEN {next_page} END,
             full_listing_requested = {requested};
         DELETE FROM meta WHERE key IN ({moved_keys});
         ALTER TABLE pins RENAME TO pins_of_35;
         {PINS_TABLE}
         INSERT INTO pins (drive_id, id, is_kept) SELECT items.cloud_drive_id, pins_of_35.id, pins_of_35.is_kept FROM pins_of_35 JOIN items ON items.cloud_item_id = pins_of_35.id;
         DROP TABLE pins_of_35;",
        cloud_file_systems = cloud_file_systems_schema(),
        parent_kept = parent_kept_trigger(),
        root = LocalItemId::ROOT,
        drive = kept("drive_id"),
        change_cursor = kept("change_cursor"),
        listing = kept("listing_under_way"),
        full_listing = kept("full_listing_under_way"),
        began_at_count = kept("listing_began_at_count"),
        next_page = kept("listing_next_page"),
        requested = kept("full_listing_requested"),
        moved_keys = META_KEYS_BEFORE_36.map(|key| format!("'{key}'")).join(", "),
    ))?)
}

/// The triggers of a row's parents, which let the cloud have items below a file: part of version
/// 36's step. A OneNote notebook's directory keeps its version in
/// the cloud and is one the folder cannot show (`skipped:unsupported`) until the full listing
/// says it is a file; so the removal of a directory that holds it is sent no sooner than the
/// folder showed it.
fn let_files_hold_items_for_36(tx: &Connection) -> Result<(), TreeError> {
    let drops: String = PARENT_TRIGGERS.iter().map(|trigger| format!("DROP TRIGGER {trigger};")).collect();
    tx.execute_batch(&format!("{drops} {}", parent_triggers()))?;
    let unsupported = encode_placement(Placement::Skipped(SkipReason::Unsupported));
    tx.execute(&format!("UPDATE items INDEXED BY items_not_placed SET placement = ?1 WHERE {NOT_PLACED} AND placement = 'skipped:onenote'"), [unsupported])?;
    Ok(())
}

/// Version 37's step in the store behind `tx`, in its order: the columns, the own name of every
/// row, of a move on record, the shortened names, the rows skipped as too long, the index.
fn bring_to_37(tx: &Connection) -> Result<(), TreeError> {
    add_columns(tx, &COLUMNS_OF_37)?;
    tx.execute_batch(&format!(
        "DROP INDEX IF EXISTS items_web_links;
         {NOT_UNDER_OWN_NAME_INDEX}
         UPDATE items SET cloud_own_name = cloud_name WHERE cloud_name IS NOT NULL;"
    ))?;
    give_own_names_for_37(tx)?;
    give_moves_their_own_name_for_37(tx)?;
    shorten_long_names_for_37(tx)?;
    let reserved = encode_placement(Placement::Skipped(SkipReason::ReservedName));
    let placed = encode_placement(Placement::Placed);
    // A byte's prefix: GLOB compares letters as they are, as the folder's own check does.
    tx.execute(
        &format!("UPDATE items INDEXED BY items_not_placed SET placement = CASE WHEN cloud_name GLOB '{RESERVED_PREFIX}*' THEN ?1 ELSE ?2 END WHERE {NOT_PLACED} AND placement = 'skipped:name-too-long'"),
        params![reserved, placed],
    )?;
    Ok(())
}

/// Version 38's step in the store behind `tx`, in its order: the columns, whether a pin holds for
/// each row and whether its thumbnail is current, then the queue's index and triggers, the totals
/// counted, and the index of the files that want a thumbnail with its triggers in place of the
/// index of every file of those types. The columns are set before the triggers are made: what the
/// step writes runs none of them.
fn bring_to_38(tx: &Connection) -> Result<(), TreeError> {
    add_columns(tx, &COLUMNS_OF_38)?;
    set_pinned_anew(tx)?;
    set_thumbnails_current_anew(tx)?;
    tx.execute_batch(&format!("DROP INDEX items_thumbnail_type; {} {} {}", pinned_queue_schema(), item_totals_schema(), thumbnail_wanted_schema()))?;
    count_totals_anew(tx)
}

/// Version 39's step in the store behind `tx`: the kind of each shared folder's drive, a person's
/// OneDrive for every one a build before showed; and, where one skipped a shortcut to a SharePoint
/// library, the full listing that names it with its target. A store before 36 has the columns with
/// the table (`is_table_new`), and its full listing asked for.
fn bring_to_39(tx: &Connection, is_table_new: bool) -> Result<(), TreeError> {
    if !is_table_new {
        add_columns(tx, &COLUMNS_OF_39)?;
    }
    tx.execute("UPDATE cloud_file_systems SET drive_kind = ?1 WHERE cloud_file_system_id != ?2", params![DriveKind::OneDrive.as_str(), CloudFileSystemId::OWN.as_i64()])?;
    let library = encode_placement(Placement::Skipped(SkipReason::Library));
    let is_library_skipped: bool = tx.query_row(&format!("SELECT EXISTS (SELECT 1 FROM items INDEXED BY items_not_placed WHERE {NOT_PLACED} AND placement = ?1)"), [library], |row| row.get(0))?;
    if is_library_skipped {
        ask_full_listing(tx, FullListingCause::MissingCloudFacts)?;
    }
    Ok(())
}

/// The rows of `items` the cloud has a place of, as `(local item id, shown name, web link
/// extension, duplicate number)`, of those `filter` keeps.
fn list_cloud_names_for_37(tx: &Connection, filter: &str) -> Result<Vec<(i64, OsString, Option<String>, Option<u32>)>, TreeError> {
    let mut statement = tx.prepare(&format!("SELECT local_item_id, cloud_name, cloud_web_link_extension, duplicate_number FROM items WHERE cloud_name IS NOT NULL AND ({filter})"))?;
    let rows = statement.query_map([], |row| Ok((row.get(0)?, path_from(row.get_ref(1)?).into_os_string(), row.get(2)?, row.get(3)?)))?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// The own name of a row shown under a number or with a web link's extension: its shown name
/// without the two, as the build before shows it ([`name_before_number_of_36`]). Part of version
/// 37's step.
fn give_own_names_for_37(tx: &Connection) -> Result<(), TreeError> {
    for (id, shown, extension, number) in list_cloud_names_for_37(tx, "duplicate_number IS NOT NULL OR cloud_web_link_extension IS NOT NULL")? {
        let before_number = number.map_or_else(|| shown.clone(), |number| name_before_number_of_36(&shown, extension.as_deref(), number));
        let Some(before_number) = before_number.to_str() else { continue };
        let own_name = strip_extension(before_number, extension.as_deref().unwrap_or_default());
        tx.execute("UPDATE items SET cloud_own_name = ?2 WHERE local_item_id = ?1", params![id, own_name])?;
    }
    Ok(())
}

/// The name a build before 37 shows under `number` from: `shown` without the mark ` (number)`
/// it put before the last dot of the name, or before a web link's extension, and `shown` where
/// that is not there. Of a name cut for its mark, what was kept of it. Pure.
fn name_before_number_of_36(shown: &OsStr, extension: Option<&str>, number: u32) -> OsString {
    let name = shown.as_bytes();
    let extension = extension.map(str::as_bytes).filter(|extension| name.len() > extension.len() && name.ends_with(extension)).unwrap_or_default();
    let (before_extension, extension) = name.split_at(name.len() - extension.len());
    let (stem, last_part) = match before_extension.iter().rposition(|byte| *byte == b'.') {
        Some(dot) if dot > 0 => before_extension.split_at(dot),
        _ => (before_extension, &[][..]),
    };
    let mark = format!(" ({number})");
    match (stem.strip_suffix(mark.as_bytes()), last_part.strip_suffix(mark.as_bytes())) {
        (Some(kept), _) => OsString::from_vec([kept, last_part, extension].concat()),
        (None, Some(kept)) => OsString::from_vec([stem, kept, extension].concat()),
        (None, None) => shown.to_owned(),
    }
}

/// A move on record is given the own name it leaves its item under: the row's own name where it
/// is shown under the name the move sent, the name sent without a web link's extension
/// otherwise. A record whose name is no text keeps none, and is read as no record. Part of
/// version 37's step, after the rows have their own names and before a long one is shortened.
fn give_moves_their_own_name_for_37(tx: &Connection) -> Result<(), TreeError> {
    let moves = {
        let mut statement = tx.prepare(
            "SELECT request_records.local_item_id, request_records.name, items.cloud_name IS request_records.name, items.cloud_own_name, items.cloud_web_link_extension
               FROM request_records JOIN items ON items.local_item_id = request_records.local_item_id WHERE request_records.kind = 'send-move'",
        )?;
        let moves = statement
            .query_map([], |row| Ok((row.get::<_, i64>(0)?, path_from(row.get_ref(1)?).into_os_string(), row.get::<_, bool>(2)?, row.get::<_, Option<String>>(3)?, row.get::<_, Option<String>>(4)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        moves
    };
    for (id, sent, is_shown_as_sent, own_name, extension) in moves {
        let own_name_after = match (is_shown_as_sent, own_name) {
            (true, Some(own_name)) => Some(own_name),
            _ => sent.to_str().map(|sent| strip_extension(sent, extension.as_deref().unwrap_or_default()).to_owned()),
        };
        tx.execute("UPDATE request_records SET own_name_after = ?2 WHERE local_item_id = ?1", params![id, own_name_after])?;
    }
    Ok(())
}

/// A row whose shown name is longer than Linux takes is shown under the name
/// [`make_shown_name`] gives it, with its folded form. The bytes are counted: SQLite's `length`
/// of a text counts its letters. Part of version 37's step.
fn shorten_long_names_for_37(tx: &Connection) -> Result<(), TreeError> {
    let rule = meta::name_rule(tx)?;
    let rows = list_cloud_names_for_37(tx, &format!("length(CAST(cloud_name AS BLOB)) > {NAME_MAX}"))?;
    for (id, _, extension, number) in rows {
        let own_name: Option<String> = tx.query_row("SELECT cloud_own_name FROM items WHERE local_item_id = ?1", [id], |row| row.get(0))?;
        let Some(own_name) = own_name else { continue };
        let shown = make_shown_name(&own_name, extension.as_deref(), number);
        let folded = FoldedName::of(&shown, rule);
        tx.execute(
            "UPDATE items SET cloud_name = ?2, cloud_folded_name = ?3 WHERE local_item_id = ?1",
            params![id, path_value(Path::new(&shown)), path_value(Path::new(folded.as_os_str()))],
        )?;
    }
    Ok(())
}

/// The columns a store before 36 names a drive in, each by its table.
const DRIVE_COLUMNS_BEFORE_36: [(&str, &str); 5] = [
    ("items", "cloud_drive_id"),
    ("request_records", "cloud_drive_id"),
    ("request_records", "parent_drive_id"),
    ("step_memory", "mismatched_drive_id"),
    ("mismatched_item_removals", "cloud_drive_id"),
];

/// Gives a personal drive's id of 15 hexadecimal digits, as Graph gave it with its leading zero
/// dropped, that zero, in each of [`DRIVE_COLUMNS_BEFORE_36`] the OneDrive store behind `tx` has
/// and in `meta`: `DriveId::new` spells it so from 36 on. Part of version 36's step, before its
/// tables take an id from there.
fn give_drive_ids_their_zero_for_36(tx: &Connection) -> Result<(), TreeError> {
    const DROPPED_ZERO: &str = "length({c}) = 15 AND {c} NOT GLOB '*[^0-9a-fA-F]*'";
    for (table, column) in DRIVE_COLUMNS_BEFORE_36 {
        let has: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)", [table, column], |row| row.get(0))?;
        if has {
            tx.execute(&format!("UPDATE {table} SET {column} = '0' || lower({column}) WHERE {}", DROPPED_ZERO.replace("{c}", column)), [])?;
        }
    }
    tx.execute(&format!("UPDATE meta SET value = '0' || lower(value) WHERE key = 'drive_id' AND {}", DROPPED_ZERO.replace("{c}", "value")), [])?;
    Ok(())
}

/// The columns of what each directory counts below it that the store behind `tx` lacks,
/// every count counted from the rows, and the triggers that keep them, made anew: version
/// 33's step.
fn count_below_for_33(tx: &Connection) -> Result<(), TreeError> {
    {
        let has: Vec<String> = tx.prepare("SELECT name FROM pragma_table_info('items')")?.query_map([], |row| row.get(0))?.collect::<Result<_, _>>()?;
        let columns: String = COUNTS_BELOW_COLUMNS
            .iter()
            .filter(|(name, _)| !has.iter().any(|has| has == name))
            .map(|(_, column)| format!("ALTER TABLE items ADD COLUMN {column};"))
            .collect();
        let triggers: String = COUNTS_BELOW_TRIGGERS.iter().map(|trigger| format!("DROP TRIGGER IF EXISTS {trigger};")).collect();
        Ok(tx.execute_batch(&format!("{triggers} {columns} {}; {}", count_below_anew(), counts_below_schema()))?)
    }
}

/// Version 34's renames in the store behind `tx`: every column of every table that
/// [`decide_column_name_of_34`] names anew, the indexes [`INDEXES_BEFORE_34`] made anew
/// under today's names, and the keys [`META_KEYS_BEFORE_34`]. SQLite rewrites the indexes,
/// triggers and checks that name a renamed column.
fn rename_for_34(tx: &Connection) -> Result<(), TreeError> {
    let tables: Vec<String> = tx.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")?.query_map([], |row| row.get(0))?.collect::<Result<_, _>>()?;
    let mut batch: String = INDEXES_BEFORE_34.iter().map(|index| format!("DROP INDEX IF EXISTS {index};")).collect();
    for table in &tables {
        let columns: Vec<String> = tx.prepare("SELECT name FROM pragma_table_info(?1)")?.query_map([table], |row| row.get(0))?.collect::<Result<_, _>>()?;
        for column in &columns {
            if let Some(renamed) = decide_column_name_of_34(column) {
                batch.push_str(&format!("ALTER TABLE {table} RENAME COLUMN {column} TO {renamed};"));
            }
        }
    }
    batch.push_str(&cloud_indexes());
    for (before, now) in META_KEYS_BEFORE_34 {
        batch.push_str(&format!("UPDATE meta SET key = '{now}' WHERE key = '{before}';"));
    }
    Ok(tx.execute_batch(&batch)?)
}

/// Whether SQLite says of the file that it is no database, or is corrupt.
fn is_no_database(error: &rusqlite::Error) -> bool {
    matches!(error, rusqlite::Error::SqliteFailure(failure, _) if matches!(failure.code, rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt))
}

fn has_table(conn: &Connection, table: &str) -> rusqlite::Result<bool> {
    conn.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1", [table], |row| row.get::<_, i64>(0)).map(|count| count > 0)
}

/// What the file at the store's path says of itself. Reads `sqlite_master` and `meta`;
/// changes nothing. An error is one that is no finding: permission denied, the disk — the
/// store is then left alone.
pub(super) fn read_stored_version(conn: &Connection) -> Result<StoredVersion, TreeError> {
    let read = || -> rusqlite::Result<StoredVersion> {
        let tables: i64 = conn.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table'", [], |row| row.get(0))?;
        if tables == 0 {
            return Ok(StoredVersion::NoStore);
        }
        if !has_table(conn, "meta")? {
            return Ok(StoredVersion::NoVersion);
        }
        let version: Option<Option<String>> = conn.query_row("SELECT value FROM meta WHERE key = ?1", [meta::SCHEMA_VERSION], |row| row.get(0)).optional()?;
        Ok(version.flatten().map_or(StoredVersion::NoVersion, StoredVersion::Version))
    };
    match read() {
        Ok(stored) => Ok(stored),
        Err(error) if is_no_database(&error) => Ok(StoredVersion::NotADatabase),
        Err(error) => Err(error.into()),
    }
}

/// What the file at `path` says of itself, read through a connection opened read-only for
/// the question and closed before the answer: the file is not changed. `NoStore` where
/// there is no file. An error is one that is no finding — permission denied, the disk —
/// as [`read_stored_version`] answers it. Blocking.
///
/// For whoever must tell a store of this build's version from one a start would make or
/// rebuild ([`decide_old_store`] of the answer) without opening it as a store: the count
/// of what is unsent in a folder that keeps no open store
/// (`sync_tasks::stop_order::count_unsent_of_closed_store`).
pub fn find_stored_version(path: &Path) -> Result<StoredVersion, TreeError> {
    use rusqlite::OpenFlags;
    if !path.try_exists()? {
        return Ok(StoredVersion::NoStore);
    }
    match Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX) {
        Ok(conn) => {
            conn.busy_timeout(std::time::Duration::from_secs(5))?;
            read_stored_version(&conn)
        }
        Err(error) if is_no_database(&error) => Ok(StoredVersion::NotADatabase),
        Err(error) => Err(error.into()),
    }
}

impl crate::TreeStore {
    /// Opens the store at `path` and says how it came to be: used as it is (also one of
    /// the version before, migrated in place first), made where there was none, or
    /// made anew where the one there cannot be used ([`decide_old_store`]). Every other
    /// error — permission denied, disk I/O, a lock that outlasts the busy
    /// timeout — is returned unchanged and nothing on disk is touched: a failure that
    /// passes is not corruption, and must never cost the user their store.
    ///
    /// Called by the folder's start (`sync_tasks::start_order`), which runs the check
    /// at start and asks for a full listing by the answer; and by `TreeStore::open`.
    pub fn open_with_origin(path: &Path) -> Result<(Self, StoreOrigin), TreeError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if !path.try_exists()? {
            return Ok((Self::open_file(path)?, StoreOrigin::MadeEmpty));
        }
        // The file is there, so opening it makes none; nothing is written through this
        // connection, which is closed before the store is opened or its file removed.
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let stored = read_stored_version(&conn)?;
        match decide_old_store(&stored) {
            OldStoreDecision::Use => {
                drop(conn);
                Ok((Self::open_file(path)?, StoreOrigin::Kept))
            }
            OldStoreDecision::Make => {
                drop(conn);
                Ok((Self::open_file(path)?, StoreOrigin::MadeEmpty))
            }
            OldStoreDecision::Migrate => {
                migrate(&conn, &stored)?;
                drop(conn);
                tracing::info!("{} was {stored:?} and is of version {SCHEMA_VERSION} now; what it held is kept", path.display());
                Ok((Self::open_file(path)?, StoreOrigin::Kept))
            }
            OldStoreDecision::Rebuild => {
                drop(conn);
                let why = match &stored {
                    StoredVersion::Version(version) => format!("it is of version {version}, and this build reads {SCHEMA_VERSION}"),
                    StoredVersion::NoVersion => "it says no version".to_owned(),
                    StoredVersion::NotADatabase | StoredVersion::NoStore => "it is not a database, or is damaged".to_owned(),
                };
                tracing::warn!("{} cannot be used: {why}; it is made anew, and the folder is listed in full", path.display());
                for suffix in ["", "-wal", "-shm"] {
                    match std::fs::remove_file(format!("{}{suffix}", path.display())) {
                        Ok(()) => {}
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                        Err(error) => return Err(error.into()),
                    }
                }
                Ok((Self::open_file(path)?, StoreOrigin::MadeEmpty))
            }
        }
    }
}

#[cfg(test)]
mod tests;
