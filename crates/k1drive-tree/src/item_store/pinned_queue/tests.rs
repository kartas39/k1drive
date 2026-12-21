use super::*;
use crate::item_store::tests::listed_drive::{listed_directory, listed_file, listed_gone, reference, store_with_listed_root, write_listing_of_changes};
use crate::item_store::tests::shown_items::{assert_rules_hold, show, show_listed_directory, show_listed_file};
use crate::item_store::tests::{make_file, place};
use crate::model::{ContentPresence, LocalVersionChange};
use crate::TreeStore;

const ROOT: LocalItemId = LocalItemId::ROOT;

/// The column of every row is what the marks say, found anew from them ([`HELD_BY_PIN`]).
pub(crate) fn assert_pinned_holds(store: &TreeStore) {
    let sql = format!("{HELD_BY_PIN} SELECT local_item_id, is_pinned FROM items WHERE is_pinned != (local_item_id IN (SELECT id FROM held))");
    let wrong: Vec<(i64, i64)> = store.conn.prepare(&sql).unwrap().query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap().collect::<Result<_, _>>().unwrap();
    assert!(wrong.is_empty(), "the column is not what the marks say (item, column): {wrong:?}");
}

fn moved(store: &mut TreeStore, item: LocalItemId, to: LocalItemId, name: &str) {
    store.item_store().apply(&LocalVersionChange::Moved { item, place: place(to, name), is_name_ignored: false }).unwrap();
}

fn is_pinned(store: &mut TreeStore, item: LocalItemId) -> bool {
    store.item_store().is_pinned(item).unwrap()
}

/// The directory `D` with the file `A` and the directory `E`, which has the file `B`; the
/// directory `X` with the file `Y`; the file `C` in the root; all shown, no content on disk; and
/// the file `U` in `D`, which a listing named and the folder does not show yet.
fn store_with_shown_tree() -> (TreeStore, [LocalItemId; 7]) {
    let mut store = store_with_listed_root();
    let directory = show_listed_directory(&mut store, "D", "R", "d");
    let in_directory = show_listed_file(&mut store, "A", "D", "a", "h-a");
    let inner = show_listed_directory(&mut store, "E", "D", "e");
    let in_inner = show_listed_file(&mut store, "B", "E", "b", "h-b");
    let other = show_listed_directory(&mut store, "X", "R", "x");
    show_listed_file(&mut store, "Y", "X", "y", "h-y");
    let in_root = show_listed_file(&mut store, "C", "R", "c", "h-c");
    write_listing_of_changes(&mut store, &[listed_file("U", "D", "u", (3, "h-u"), "e-U")]);
    let not_shown = crate::item_store::tests::shown_items::bound(&mut store, "U").local_item_id;
    (store, [directory, in_directory, inner, in_inner, other, in_root, not_shown])
}

#[test]
fn the_column_says_what_the_marks_say_after_each_writer_of_marks_places_and_bindings() {
    let (mut store, [directory, in_directory, inner, in_inner, other, in_root, not_shown]) = store_with_shown_tree();
    assert_pinned_holds(&store);
    store.item_store().set_item_pin(directory, true).unwrap();
    assert_pinned_holds(&store);
    assert!(is_pinned(&mut store, in_inner) && !is_pinned(&mut store, not_shown), "what the folder shows below the pin, and nothing it does not show");

    store.item_store().set_item_pin(inner, false).unwrap();
    assert_pinned_holds(&store);
    assert!(is_pinned(&mut store, in_directory) && !is_pinned(&mut store, in_inner), "an exception below the pin");
    store.set_pin(&reference("B"), true).unwrap();
    assert_pinned_holds(&store);
    assert!(is_pinned(&mut store, in_inner), "a pin below the exception");

    moved(&mut store, inner, other, "e");
    assert_pinned_holds(&store);
    moved(&mut store, other, directory, "x");
    assert_pinned_holds(&store);
    assert!(is_pinned(&mut store, other), "moved under a pin here");
    show(&mut store, "U");
    assert_pinned_holds(&store);
    assert!(is_pinned(&mut store, not_shown), "shown in a pinned directory");

    // A program saves the pinned file `C` by a rename over it: the replacing file takes the binding, and the mark with it.
    store.set_pin(&reference("C"), true).unwrap();
    let replacing = make_file(&mut store, ROOT, "c.tmp");
    store.item_store().apply(&LocalVersionChange::SavedOver { replacing, replaced: in_root }).unwrap();
    assert_pinned_holds(&store);
    assert!(is_pinned(&mut store, replacing));
    write_listing_of_changes(&mut store, &[listed_gone("A")]);
    assert_pinned_holds(&store);

    store.item_store().set_item_pin(directory, false).unwrap();
    assert_pinned_holds(&store);
    store.item_store().set_item_pin(ROOT, true).unwrap();
    assert_pinned_holds(&store);
    assert_rules_hold(&mut store);
}

#[test]
fn the_root_answers_no_pin_and_what_is_below_a_pinned_root_answers_one() {
    let mut store = store_with_listed_root();
    let top = show_listed_file(&mut store, "T", "R", "t", "h-t");
    store.item_store().set_item_pin(ROOT, true).unwrap();
    assert!(!is_pinned(&mut store, ROOT), "the root's column holds its own mark, for what is below it");
    assert!(is_pinned(&mut store, top));
    assert!(find_is_pinned_above(&store.conn, top).unwrap(), "the root's mark is above the top");
    assert!(!find_is_pinned_above(&store.conn, ROOT).unwrap());

    store.item_store().set_item_pin(top, false).unwrap();
    assert!(!is_pinned(&mut store, top), "unpinned below the pinned root: an exception of its own");
    assert_eq!(store.conn.query_row("SELECT is_kept FROM pins WHERE id = 'T'", [], |row| row.get::<_, bool>(0)).unwrap(), false);
    assert_pinned_holds(&store);
}

#[test]
fn a_write_of_the_same_values_writes_no_mark_below() {
    let (mut store, [directory, ..]) = store_with_shown_tree();
    store.item_store().set_item_pin(directory, true).unwrap();
    store.conn.execute_batch("CREATE TEMP TABLE pinned_writes (id INTEGER); CREATE TEMP TRIGGER pinned_written AFTER UPDATE OF is_pinned ON main.items BEGIN INSERT INTO pinned_writes VALUES (NEW.local_item_id); END;").unwrap();
    write_listing_of_changes(
        &mut store,
        &[listed_directory("D", "R", "d", "e-D"), listed_file("A", "D", "a", (3, "h-a"), "e-A"), listed_directory("E", "D", "e", "e-E"), listed_file("B", "E", "b", (3, "h-b"), "e-B")],
    );
    let landed = crate::item_store::tests::shown_items::bound(&mut store, "A").local_item_id;
    store.item_store().set_content_presence(landed, ContentPresence::OnDisk).unwrap();
    let written: i64 = store.conn.query_row("SELECT COUNT(*) FROM temp.pinned_writes", [], |row| row.get(0)).unwrap();
    assert_eq!(written, 0, "a listing that says what the rows say, and a landing, write no row's column");
    assert_pinned_holds(&store);
}

#[test]
fn the_queue_is_read_from_where_it_was_left_and_round_its_end() {
    let mut store = store_with_listed_root();
    let files: Vec<LocalItemId> = (0..5).map(|number| show_listed_file(&mut store, &format!("F{number}"), "R", &format!("f{number}"), "h")).collect();
    store.item_store().set_item_pin(ROOT, true).unwrap();
    let read = |store: &TreeStore, from: Option<LocalItemId>, limit: usize| -> Vec<LocalItemId> { list_pinned_files_to_download(&store.conn, from, limit).unwrap().iter().map(|item| item.local_item_id).collect() };
    assert_eq!(read(&store, None, 2), files[..2]);
    assert_eq!(read(&store, Some(files[1]), 3), files[1..4], "from the one given on");
    assert_eq!(read(&store, Some(files[3]), 4), [files[3], files[4], files[0], files[1]], "round the end, up to the one given");
    assert_eq!(read(&store, Some(files[2]), 10), [files[2], files[3], files[4], files[0], files[1]], "each once");
    assert_eq!(read(&store, Some(LocalItemId::new(files[4].as_i64() + 1)), 2), files[..2], "from past the last: from the first");
}

/// A pin on a directory queues every file below it that is only to be downloaded; neither one on
/// disk, one the cloud changed, one changed here, one made here, one the folder does not show
/// nor one excepted is in the queue.
#[test]
fn the_queue_holds_the_files_a_pin_holds_that_are_only_to_be_downloaded() {
    let (mut store, [directory, in_directory, inner, in_inner, _, _, not_shown]) = store_with_shown_tree();
    let queue = |store: &TreeStore| -> Vec<LocalItemId> { list_pinned_files_to_download(&store.conn, None, 100).unwrap().iter().map(|item| item.local_item_id).collect() };
    assert_eq!(queue(&store), []);
    store.item_store().set_item_pin(directory, true).unwrap();
    assert_eq!(queue(&store), [in_directory, in_inner], "the files below the pin the folder shows");
    assert!(find_is_pinned_to_download(&store.conn, in_inner).unwrap() && !find_is_pinned_to_download(&store.conn, inner).unwrap(), "each in it is said to be, and nothing else");
    make_file(&mut store, directory, "made");
    assert_eq!(queue(&store), [in_directory, in_inner], "a file made here has nothing to download");

    store.item_store().set_content_presence(in_directory, ContentPresence::OnDisk).unwrap();
    assert_eq!(queue(&store), [in_inner], "on disk");
    store.item_store().set_content_presence(in_directory, ContentPresence::NotOnDisk).unwrap();
    write_listing_of_changes(&mut store, &[listed_file("B", "E", "b", (4, "h-b2"), "e-B2")]);
    assert_eq!(queue(&store), [in_directory], "the cloud changed `b`: its change is taken first");
    moved(&mut store, in_directory, directory, "renamed");
    assert_eq!(queue(&store), [], "changed here");
    moved(&mut store, in_directory, directory, "a");
    store.item_store().set_item_pin(inner, false).unwrap();
    assert_eq!(queue(&store), [in_directory], "agreed on again; `b` is excepted");
    assert!(!queue(&store).contains(&not_shown));
    assert_pinned_holds(&store);
}
