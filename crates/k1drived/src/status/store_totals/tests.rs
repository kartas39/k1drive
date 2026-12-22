use super::*;
use crate::status::snapshot::SyncSnapshot;

/// One line for the journal as the queue fills from none, one as it empties; nothing while it
/// goes on holding files, more or fewer, and nothing while it holds none.
#[test]
fn the_download_of_pinned_files_begins_and_ends_once_each() {
    let queue = |count: u64, bytes: u64| PinnedQueue { count, bytes };
    let cases = [
        (0, queue(3, 9 << 20), PinnedDownloadNews::Began { count: 3, bytes: 9 << 20 }),
        (3, queue(2, 6 << 20), PinnedDownloadNews::Nothing),
        (2, queue(5, 15 << 20), PinnedDownloadNews::Nothing),
        (2, queue(0, 0), PinnedDownloadNews::Ended),
        (0, queue(0, 0), PinnedDownloadNews::Nothing),
    ];
    for (count_before, queue, news) in cases {
        assert_eq!(decide_download_news(count_before, queue, 1), news, "{count_before} {queue:?}");
    }
    assert_eq!(decide_download_news(2, queue(0, 0), 0), PinnedDownloadNews::NothingPinned, "emptied by the pins that were taken off");
    assert_eq!(decide_download_news(0, queue(0, 0), 0), PinnedDownloadNews::Nothing);
}

/// What the store tells is in the state: told once at the watching, and again after a pin.
#[test]
fn the_totals_the_store_tells_are_written_into_the_state() {
    let fixture = crate::mount::item_fixture::ItemFixture::new();
    let file = fixture.show_cloud_file("a.txt", b"0123456789");
    let state = SyncStateHandle::new(SyncSnapshot::default());
    StoreTotals::new(state.clone()).watch(&fixture.store, Some(4096), fixture.folder()).unwrap();
    let snapshot = state.get();
    assert_eq!((snapshot.cycle.items_listed, snapshot.cycle.items_placed, snapshot.transfers.pinned_queue), (1, 1, PinnedQueue::default()), "the file, at once: the root is not counted");

    let item = file.local_item_id;
    fixture.store.call_blocking(move |tree| tree.item_store().set_item_pin(item, true)).unwrap();
    let pinned = state.get();
    assert_eq!((pinned.transfers.pinned_queue, pinned.local.pinned_count, pinned.local.pinned_bytes, pinned.local.local_bytes), (PinnedQueue { count: 1, bytes: 10 }, 1, 10, 0), "the file is queued: none of it is here");
}
