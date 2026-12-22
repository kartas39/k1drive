use super::*;
use crate::item_store::tests::listed_drive::{listed_file, listed_gone, store_with_listed_root, write_listing_of_changes};
use crate::item_store::tests::shown_items::{assert_rules_hold, show_listed_directory, show_listed_file};
use crate::item_store::tests::{make_file, place};
use crate::model::{ContentPresence, ContentVersion, ItemKind, LocalItemId, LocalVersionChange};
use crate::{Store, TreeStore};

const ROOT: LocalItemId = LocalItemId::ROOT;

/// The totals the row keeps are those counted anew from the rows ([`counted_anew`]).
pub(crate) fn assert_totals_hold(store: &TreeStore) {
    let kept = find_item_totals(&store.conn).unwrap();
    let counted = store
        .conn
        .query_row(&counted_anew(), [], |row| {
            let total = |at: usize| -> rusqlite::Result<u64> { Ok(row.get::<_, i64>(at)? as u64) };
            Ok(ItemTotals { files_to_download: total(0)?, bytes_to_download: total(1)?, pinned_file_bytes: total(2)?, local_bytes: total(3)?, in_cloud: total(4)?, shown: total(5)? })
        })
        .unwrap();
    assert_eq!(kept, counted, "the totals kept, and counted anew");
}

fn totals(store: &mut TreeStore) -> ItemTotals {
    store.item_store().reader().find_item_totals().unwrap()
}

#[test]
fn each_total_is_what_the_rows_count_after_each_writer() {
    let mut store = store_with_listed_root();
    assert_eq!(totals(&mut store), ItemTotals::default());
    let directory = show_listed_directory(&mut store, "D", "R", "d");
    let file = show_listed_file(&mut store, "F", "D", "f", "h-f");
    let other = show_listed_file(&mut store, "G", "D", "g", "h-g");
    write_listing_of_changes(&mut store, &[listed_file("U", "D", "u", (3, "h-u"), "e-U")]);
    assert_eq!(totals(&mut store), ItemTotals { in_cloud: 4, shown: 3, ..ItemTotals::default() }, "`u` is listed and not shown");
    assert_totals_hold(&store);

    store.item_store().set_item_pin(directory, true).unwrap();
    assert_eq!(totals(&mut store), ItemTotals { files_to_download: 2, bytes_to_download: 6, pinned_file_bytes: 6, local_bytes: 0, in_cloud: 4, shown: 3 });
    store.item_store().set_content_presence(file, ContentPresence::OnDisk).unwrap();
    assert_eq!(totals(&mut store), ItemTotals { files_to_download: 1, bytes_to_download: 3, pinned_file_bytes: 6, local_bytes: 3, in_cloud: 4, shown: 3 }, "landed");
    assert_totals_hold(&store);

    let made = make_file(&mut store, directory, "made");
    store.item_store().apply(&LocalVersionChange::ClosedChanged { item: made, size: 0, mtime: 5, mtime_nsec: 0 }).unwrap();
    store.item_store().apply(&LocalVersionChange::Moved { item: other, place: place(ROOT, "g"), is_name_ignored: false }).unwrap();
    assert_totals_hold(&store);
    assert_eq!(totals(&mut store).files_to_download, 0, "`g` is unsent and out of the pin");
    write_listing_of_changes(&mut store, &[listed_file("F", "D", "f", (7, "h-f2"), "e-F2"), listed_gone("U")]);
    assert_totals_hold(&store);
    store.item_store().apply(&LocalVersionChange::Removed { item: made }).unwrap();
    store.item_store().set_item_pin(directory, false).unwrap();
    assert_totals_hold(&store);
    assert_rules_hold(&mut store);
}

#[test]
fn the_space_on_disk_is_summed_anew_in_whole_blocks_when_the_block_changes() {
    let mut store = store_with_listed_root();
    let sizes = [1, 4096, 5000];
    for (number, size) in sizes.into_iter().enumerate() {
        let content = ContentVersion::ChangedHere { size, mtime: 1, mtime_nsec: 0, change_count: 1 };
        let item = store.item_store().apply(&LocalVersionChange::Made { kind: ItemKind::File, place: place(ROOT, &format!("f{number}")), content: Some(content), is_name_ignored: false, replaced: None }).unwrap();
        store.item_store().set_content_presence(item, ContentPresence::OnDisk).unwrap();
    }
    assert_eq!(totals(&mut store).local_bytes, 9_097, "no block set yet: the sizes");
    store.item_store().set_block_size(4096).unwrap();
    assert_eq!(totals(&mut store).local_bytes, 4096 + 4096 + 8192);
    assert_totals_hold(&store);
    let landed = make_file(&mut store, ROOT, "landed");
    store.item_store().set_content_presence(landed, ContentPresence::OnDisk).unwrap();
    store.item_store().apply(&LocalVersionChange::ClosedChanged { item: landed, size: 10, mtime: 5, mtime_nsec: 0 }).unwrap();
    assert_eq!(totals(&mut store).local_bytes, 4096 * 5, "a file written from then on in whole blocks");
    store.item_store().set_block_size(512).unwrap();
    assert_eq!(totals(&mut store).local_bytes, 512 + 4096 + 5120 + 512);
    assert_totals_hold(&store);
}

#[test]
fn the_watcher_is_told_the_totals_at_once_and_after_a_job_that_changed_them_alone_until_let_go() {
    let mut tree = store_with_listed_root();
    let directory = show_listed_directory(&mut tree, "D", "R", "d");
    show_listed_file(&mut tree, "F", "D", "f", "h-f");
    let store = Store::new(tree);
    let (told, heard) = std::sync::mpsc::channel();
    store.call_blocking(move |tree| tree.watch_item_totals(Box::new(move |totals| told.send(totals).unwrap()))).unwrap();
    let wait = std::time::Duration::from_secs(10);
    assert_eq!(heard.recv_timeout(wait).unwrap(), TotalsTold { totals: ItemTotals { in_cloud: 2, shown: 2, ..ItemTotals::default() }, pins: 0 }, "at once");

    store.call_blocking(|tree| tree.item_store().reader().find_item_totals()).unwrap();
    store.call_blocking(move |tree| tree.item_store().set_item_pin(directory, true)).unwrap();
    assert_eq!(heard.recv_timeout(wait).unwrap(), TotalsTold { totals: ItemTotals { files_to_download: 1, bytes_to_download: 3, pinned_file_bytes: 3, in_cloud: 2, shown: 2, ..ItemTotals::default() }, pins: 1 }, "after the pin, and nothing after the read before it");
    store.call_blocking(move |tree| tree.item_store().set_item_pin(directory, true)).unwrap();
    store.call_blocking(|_| Ok(())).unwrap();
    assert!(heard.try_recv().is_err(), "a job that changed nothing tells nothing");
    store.call_blocking(|tree| Ok(tree.stop_watching_item_totals())).unwrap();
    store.call_blocking(move |tree| tree.item_store().set_item_pin(directory, false)).unwrap();
    assert!(heard.try_recv().is_err(), "let go: told nothing more");
}

/// The number told is kept by the notes of the marks and of the bindings alone: it is what the
/// marks count after each writer that sets one, takes one off or hands one over.
#[test]
fn the_number_of_pins_told_is_that_of_the_marks_after_each_writer_of_marks_and_bindings() {
    let mut tree = store_with_listed_root();
    let directory = show_listed_directory(&mut tree, "D", "R", "d");
    let file = show_listed_file(&mut tree, "F", "D", "f", "h-f");
    let other = show_listed_file(&mut tree, "G", "R", "g", "h-g");
    let store = Store::new(tree);
    let (told, heard) = std::sync::mpsc::channel();
    store.call_blocking(move |tree| tree.watch_item_totals(Box::new(move |totals| told.send(totals).unwrap()))).unwrap();
    let mut last = 0;
    let mut assert_told = |what: &str, pins: u64| {
        let counted = store.call_blocking(|tree| tree.item_store().reader().count_pins()).unwrap();
        last = heard.try_iter().last().map_or(last, |told: TotalsTold| told.pins);
        assert_eq!((last, counted), (pins, pins), "{what}");
    };
    let set = |item: LocalItemId, is_pinned: bool| store.call_blocking(move |tree| tree.item_store().set_item_pins(&[item], is_pinned)).unwrap();

    set(file, true);
    set(other, true);
    assert_told("two files pinned", 2);
    set(directory, true);
    assert_told("the directory's pin takes that of the file in it off", 2);
    set(file, false);
    assert_told("an exception is no pin", 2);
    store
        .call_blocking(move |tree| {
            let replacing = make_file(tree, ROOT, "g.tmp");
            tree.item_store().apply(&LocalVersionChange::SavedOver { replacing, replaced: other })
        })
        .unwrap();
    assert_told("handed over with its binding", 2);
    store.call_blocking(|tree| Ok(write_listing_of_changes(tree, &[listed_gone("G")]))).unwrap();
    assert_told("the cloud ceased to have the item", 1);
    set(ROOT, false);
    assert_told("Unpin All", 0);
}
