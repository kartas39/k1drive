//! The poller over a real cycle, the fixture's store and the tests' fake OneDrive, on the
//! real clock with short waits: a request to the fake is real I/O, which a paused clock
//! would run ahead of.

use std::sync::atomic::Ordering;
use std::time::Duration;

use k1drive_tree::{FullListingCause, ListingRoot};
use serde_json::{json, Value};

use super::*;
use crate::conditions::running::{Settings, SystemClock};
use crate::listing::listing_cycle::tests::{ListedFolder, SHARED_DRIVE};

const LONG: Duration = Duration::from_secs(3600);

/// How many cycles asked the cloud for a page so far.
fn count_page_requests(folder: &ListedFolder) -> usize {
    folder.graph.with(|cloud| cloud.count("GET", "root/delta"))
}

/// Waits until `is_so` answers yes, for ten seconds at most.
async fn wait_until(what: &str, mut is_so: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !is_so() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("never: {what}"));
}

/// Waits until a cycle's listing ended: `LastChecked` is written. The cycle itself may be
/// reading the counts still, and has not said yet how it ended.
async fn wait_for_first_cycle(folder: &ListedFolder) {
    wait_until("a first cycle ended", || folder.state.get().cycle.last_checked > 0).await;
}

/// A proxy that never changes.
fn no_proxy() -> tokio::sync::watch::Receiver<k1drive_proxy::proxy_setting::ProxySetting> {
    tokio::sync::watch::channel(Default::default()).1
}

fn start(folder: &ListedFolder, schedule: Schedule) -> ListingPoller {
    ListingPoller::start(Arc::clone(&folder.cycle), schedule, Arc::new(Running::default()), no_proxy())
}

#[tokio::test]
async fn a_cycle_runs_at_once_and_then_every_interval() {
    let folder = ListedFolder::start().await;
    let poller = start(&folder, Schedule::polled(Duration::from_millis(30), Vec::new()));

    wait_until("three cycles asked for a page", || count_page_requests(&folder) >= 3).await;

    poller.stop().await;
}

#[tokio::test]
async fn a_refresh_runs_a_cycle_now() {
    let folder = ListedFolder::start().await;
    let poller = start(&folder, Schedule::polled(LONG, Vec::new()));
    wait_for_first_cycle(&folder).await;
    let asked = count_page_requests(&folder);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(count_page_requests(&folder), asked, "no cycle runs before the interval");

    poller.handle().refresh();

    wait_until("the refresh ran a cycle", || count_page_requests(&folder) > asked).await;
    poller.stop().await;
}

#[tokio::test]
async fn a_refresh_given_while_a_cycle_runs_runs_another_after_it() {
    let folder = ListedFolder::start().await;
    let hold = folder.hold_next_page_request().await;
    let poller = start(&folder, Schedule::polled(LONG, Vec::new()));
    hold.wait_for_request().await;

    // The first cycle stands in its request: twice asked is one cycle more.
    poller.handle().refresh();
    poller.handle().refresh();
    hold.let_go();

    // The held request was answered by the test; what the fake counts is the cycle the
    // refresh ran, which no interval brings.
    wait_until("the refresh ran a cycle after the one under way", || count_page_requests(&folder) == 1).await;
    wait_until("it ended", || folder.fixture.read_rows(|reader| reader.find_listing_under_way(ListingRoot::Drive)).is_none()).await;
    poller.stop().await;
    assert_eq!(count_page_requests(&folder), 1);
}

#[tokio::test]
async fn a_failed_cycle_is_tried_again_on_the_retry_schedule() {
    let folder = ListedFolder::start().await;
    // The change cursor is refused once: the cycle fails, and the link is kept.
    folder.graph.with(|cloud| cloud.script("GET", "root/delta", wiremock::ResponseTemplate::new(400), 1));
    let poller = start(&folder, Schedule::polled(LONG, vec![Duration::from_millis(20)]));

    wait_for_first_cycle(&folder).await;

    // The cycle that failed said its trouble; the one tried again takes it away when it
    // ends, which is after its listing's end is told.
    wait_until("the cycle tried again ended with no trouble", || folder.state.get().cycle.sync_trouble.is_none()).await;
    assert_eq!(count_page_requests(&folder), 2);
    poller.stop().await;
}

#[tokio::test]
async fn a_full_refresh_asks_the_store_for_a_full_listing_before_the_cycle() {
    let folder = ListedFolder::start().await;
    let poller = start(&folder, Schedule::polled(LONG, Vec::new()));
    wait_for_first_cycle(&folder).await;
    let asked = count_page_requests(&folder);
    // The caller asks the store; the handle only wakes the poller.
    folder.fixture.write_rows(|store| store.item_store().request_full_listing(FullListingCause::BoundByMarkAtStart));

    poller.handle().refresh_after_full_listing_request();

    wait_until("the full listing was begun", || !folder.fixture.read_rows(|reader| reader.is_full_listing_requested(ListingRoot::Drive))).await;
    wait_until("it ended", || folder.fixture.read_rows(|reader| reader.find_listing_under_way(ListingRoot::Drive)).is_none()).await;
    assert!(count_page_requests(&folder) > asked);
    // From the start, with no token: a full listing.
    assert!(folder.graph.server.received_requests().await.expect("the requests").last().is_some_and(|request| request.url.path() == "/me/drive/root/delta" && request.url.query().is_none()));
    poller.stop().await;
}

#[tokio::test]
async fn a_stop_cancels_the_cycle_between_two_requests_and_waits_for_the_page_being_written() {
    let folder = ListedFolder::start().await;
    folder.graph.with(|cloud| cloud.delay("GET", "root/delta", Duration::from_secs(60), 1));
    let poller = start(&folder, Schedule::polled(LONG, Vec::new()));
    let handle = poller.handle();
    wait_until("the cycle asked for its page", || count_page_requests(&folder) == 1).await;

    tokio::time::timeout(Duration::from_secs(10), poller.stop()).await.expect("the stop does not wait for OneDrive");

    // The cycle was under way and wrote nothing; its listing is the store's to go on with.
    assert_eq!(folder.state.get().cycle.last_checked, 0);
    assert!(folder.fixture.read_rows(|reader| reader.find_listing_under_way(ListingRoot::Drive)).is_some());
    // Asking a stopped poller does nothing.
    handle.refresh();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(count_page_requests(&folder), 1);
}

#[tokio::test]
async fn no_cycle_runs_while_the_accounts_work_is_stopped() {
    let folder = ListedFolder::start().await;
    let running = Arc::new(Running::new(Settings { paused_until: Some(0), ..Settings::default() }, Arc::new(SystemClock)));
    let poller = ListingPoller::start(Arc::clone(&folder.cycle), Schedule::polled(Duration::from_millis(20), Vec::new()), Arc::clone(&running), no_proxy());

    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(folder.graph.server.received_requests().await.expect("the requests").is_empty(), "OneDrive is not asked while paused");

    running.change(|settings| settings.paused_until = None);
    wait_for_first_cycle(&folder).await;
    poller.stop().await;
}

#[test]
fn a_handle_with_no_poller_counts_the_cycles_it_is_asked_for() {
    let (handle, asked_cycle_count) = ListingPollHandle::for_tests();

    handle.refresh();
    handle.refresh_after_full_listing_request();
    handle.wake_live();

    assert_eq!(asked_cycle_count.load(Ordering::SeqCst), 2);
}

/// The shortcut the rows have is listed right after the poller's first cycle of the account,
/// and again at its own interval while the account's is long; each round says the shared
/// folders the folder shows on the bus.
#[tokio::test]
async fn the_shortcuts_are_listed_after_the_accounts_cycle_and_again_when_due() {
    let folder = ListedFolder::start_with_shortcut().await;
    // The shortcut's row, listed and shown in the folder, as the plan shows it.
    folder.cycle.run(&tokio_util::sync::CancellationToken::new()).await.expect("the account's cycle");
    let listed = folder.fixture.find_item(folder.shortcut().shortcut).expect("the shortcut's row");
    folder.fixture.show_listed_item(&listed);
    let accounts_cycles = count_page_requests(&folder);
    let shortcut_listings = || folder.graph.with(|cloud| cloud.count("GET", "items/T/delta"));
    let poller = start(&folder, Schedule { shortcut_interval: Duration::from_millis(50), ..Schedule::polled(LONG, Vec::new()) });

    wait_until("the shortcut was listed after the account's first cycle", || shortcut_listings() >= 1).await;
    assert_eq!(count_page_requests(&folder), accounts_cycles + 1);
    wait_until("the shortcut was listed again at its own interval", || shortcut_listings() >= 3).await;
    assert_eq!(count_page_requests(&folder), accounts_cycles + 1, "the account's cycle waits for its own interval");
    wait_until("the shared folder is on the bus", || !folder.state.get().cycle.shared_folders.is_empty()).await;
    let shared = folder.state.get().cycle.shared_folders;
    assert!(shared[0].path.ends_with("Trips"), "{shared:?}");
    assert_eq!((shared[0].owner.as_str(), shared[0].access.as_str(), shared[0].state.as_str()), ("Ann", "read", "syncing"));

    poller.stop().await;
}

/// A shortcut to a folder inside the folder of another goes: the other, whose own next listing is
/// an hour away and would be one of changes, lists all it has at once, and the folder is in it
/// again with what is in it.
#[tokio::test]
async fn a_folder_whose_shortcut_is_gone_is_listed_at_once_in_the_shared_folder_it_is_in() {
    let folder = ListedFolder::start_with_shortcut().await;
    folder.graph.with(|cloud| {
        let shared = cloud.other_drive(SHARED_DRIVE);
        shared.add(crate::fake_onedrive::FakeItem { id: "B".into(), parent: Some("T".into()), name: "b".into(), folder: true, content: Vec::new(), hash: None, size: 0, item_tag: "e-B".into(), content_tag: "c-B".into(), mtime: 0 });
        shared.add_file("B!c.txt", "B", "c.txt", b"c");
        cloud.add_shortcut("S2", "R", "Inner", SHARED_DRIVE, "B");
    });
    let poller = start(&folder, Schedule { shortcut_interval: LONG, ..Schedule::polled(Duration::from_millis(50), Vec::new()) });
    let directory_of_c = || folder.item("B!c.txt").and_then(|row| row.cloud).and_then(|cloud| cloud.place).map(|place| place.parent_local_item_id);
    let id_of = |item: &str| folder.item(item).map(|row| row.local_item_id);
    wait_until("the folder is at its own shortcut", || directory_of_c().is_some_and(|directory| Some(directory) == id_of("S2"))).await;
    wait_until("and in the other as one that is shown there", || folder.item("B").is_some_and(|row| row.is_shown_at_shortcut())).await;

    folder.graph.with(|cloud| cloud.trash("S2"));
    wait_until("the folder is in the other with what is in it", || directory_of_c().is_some_and(|directory| Some(directory) == id_of("B"))).await;
    assert!(folder.item("B").is_some_and(|row| !row.is_shown_at_shortcut()));

    poller.stop().await;
}

/// The folder `B` of the shared drive, with `X`, `x.txt`, in it, is shared with the account too, and
/// `S2` is the account's shortcut to it: into the drive the shortcut `S` points into.
fn add_second_shortcut(folder: &ListedFolder) {
    folder.graph.with(|cloud| {
        let shared = cloud.other_drive(SHARED_DRIVE);
        add_shared_directory(shared, "B", "R");
        shared.add_file("X", "B", "x.txt", b"x");
        shared.share("B", "read");
        cloud.add_shortcut("S2", "R", "Other", SHARED_DRIVE, "B");
    });
}

fn add_shared_directory(drive: &mut crate::fake_onedrive::Cloud, id: &str, parent: &str) {
    drive.add(crate::fake_onedrive::FakeItem { id: id.into(), parent: Some(parent.into()), name: id.to_lowercase(), folder: true, content: Vec::new(), hash: None, size: 0, item_tag: format!("e-{id}"), content_tag: format!("c-{id}"), mtime: 0 });
}

/// The next listing of the shared folder `folder_id` is answered with a page of the items named, as
/// their drive has them, and of those `gone` from it; its next link is `…/delta/page-2`, or it is
/// the last with `is_last`.
fn script_shared_page(folder: &ListedFolder, folder_id: &str, items: &[&str], gone: &[&str], is_last: bool) {
    folder.graph.with(|cloud| {
        let whole = cloud.other_drive(SHARED_DRIVE).delta_body();
        let listed = whole["value"].as_array().expect("items").iter().filter(|item| items.iter().any(|id| item["id"] == *id)).cloned();
        let value: Vec<Value> = listed.chain(gone.iter().map(|id| json!({ "id": id, "deleted": {} }))).collect();
        let end = whole["@odata.deltaLink"].as_str().expect("a link").replace("root/delta", &format!("items/{folder_id}/delta"));
        let next = format!("{}/page-2", end.split('?').next().expect("a path"));
        let page = if is_last { json!({ "value": value, "@odata.deltaLink": end }) } else { json!({ "value": value, "@odata.nextLink": next }) };
        cloud.script("GET", &format!("items/{folder_id}/delta"), wiremock::ResponseTemplate::new(200).set_body_json(page), 1);
    });
}

/// Every page asked of the shared drive so far, in order: its path below the drive.
async fn list_shared_page_requests(folder: &ListedFolder) -> Vec<String> {
    let requests = folder.graph.server.received_requests().await.expect("the requests");
    requests.iter().filter_map(|request| request.url.path().strip_prefix(&format!("/drives/{SHARED_DRIVE}/"))).filter(|path| path.contains("/delta")).map(str::to_owned).collect()
}

/// A file moves from one shared folder into a directory of another, whose first listing names it
/// before the directory and fails before its second page. The folder it left is due at once, and
/// its listing says the file is gone: it waits for the other's, which goes on with that page, and
/// the file stays where it is.
#[tokio::test]
async fn a_listing_that_failed_between_two_pages_ends_before_another_into_its_drive_begins() {
    let folder = ListedFolder::start_with_shortcut().await;
    add_second_shortcut(&folder);
    let cancel = CancellationToken::new();
    folder.cycle.run(&cancel).await.expect("the account's cycle");
    let left = folder.fixture.read_rows(|reader| reader.list_shortcuts()).into_iter().find(|shortcut| shortcut.target.item_id.as_str() == "B").expect("the shortcut of B");
    folder.cycle.run_shortcut(&left, &cancel).await.expect("its cycle");
    folder.graph.with(|cloud| {
        let shared = cloud.other_drive(SHARED_DRIVE);
        add_shared_directory(shared, "D", "T");
        shared.rename("X", "D", "x.txt");
    });
    script_shared_page(&folder, "T", &["X"], &[], false);
    folder.graph.with(|cloud| cloud.script("GET", "items/T/delta/page-2", wiremock::ResponseTemplate::new(400), 1));
    script_shared_page(&folder, "T", &["T", "D", "T!x.txt"], &[], true);
    script_shared_page(&folder, "B", &[], &["X"], true);
    let asked = list_shared_page_requests(&folder).await.len();

    let poller = start(&folder, Schedule { shortcut_interval: LONG, ..Schedule::polled(LONG, vec![Duration::from_millis(50)]) });

    let (listed_b, root) = (|| folder.graph.with(|cloud| cloud.count("GET", "items/B/delta")), ListingRoot::Shortcut(left.shortcut));
    wait_until("the folder it left was listed again", || listed_b() >= 2 && folder.fixture.read_rows(move |reader| reader.find_listing_under_way(root)).is_none()).await;
    poller.stop().await;
    assert_eq!(list_shared_page_requests(&folder).await.split_off(asked), ["items/T/delta", "items/T/delta/page-2", "items/T/delta/page-2", "items/B/delta"]);
    let directory = folder.item("D").expect("the row of the directory").local_item_id;
    assert_eq!(folder.item("X").and_then(|row| row.cloud).and_then(|cloud| cloud.place).map(|place| place.parent_local_item_id), Some(directory));
}

/// A folder its owner stops sharing between two pages of its listing: the page the store kept is
/// given up when it is refused, and the other folder of the same drive, which waited, is listed.
#[tokio::test]
async fn a_folder_no_longer_shared_while_it_was_listed_holds_no_other_back() {
    let folder = ListedFolder::start_with_shortcut().await;
    add_second_shortcut(&folder);
    script_shared_page(&folder, "T", &["T!x.txt"], &[], false);
    folder.graph.with(|cloud| cloud.other_drive(SHARED_DRIVE).share("T", "none"));

    let poller = start(&folder, Schedule { shortcut_interval: LONG, ..Schedule::polled(LONG, vec![Duration::from_millis(50)]) });

    wait_until("the other folder is listed", || folder.item("X").is_some_and(|row| row.cloud.is_some())).await;
    poller.stop().await;
    let requests = list_shared_page_requests(&folder).await;
    assert_eq!(requests, ["items/T/delta", "items/T/delta/page-2", "items/T/delta/page-2", "items/T/delta", "items/B/delta"]);
    let shortcut = folder.item("S").expect("the shortcut's row").local_item_id;
    assert_eq!(folder.fixture.shortcut_states.find(shortcut).trouble, Some(ShortcutTrouble::TargetRefused));
}

/// Rows that cannot be read do not run the shortcuts again at once: the waits are the retry
/// schedule's, whichever of the two reads fails, and the refresh whose round failed is made up for.
#[tokio::test]
async fn shortcuts_whose_rows_cannot_be_read_wait_for_the_retry_schedule() {
    let folder = ListedFolder::start_with_shortcut().await;
    let (cancel, mut timers) = (CancellationToken::new(), ShortcutTimers::default());
    let (first, second, interval) = (Duration::from_secs(100), Duration::from_secs(200), Duration::from_secs(300));
    let schedule = Schedule { shortcut_interval: interval, ..Schedule::polled(LONG, vec![first, second]) };
    let rename = |from: &str, to: &str| {
        let sql = format!("ALTER TABLE {from} RENAME TO {to}");
        folder.fixture.write_rows(move |store| store.bench_sql(&sql));
    };
    folder.cycle.run(&cancel).await.expect("the account's cycle");

    let rounds = [(None, true, interval, 1), (Some("items"), true, first, 1), (Some("shortcut_listings"), false, second, 1), (None, false, interval, 2)];
    for (unreadable, is_refresh, wait, listed) in rounds {
        unreadable.into_iter().for_each(|table| rename(table, "unreadable"));
        let began_at = tokio::time::Instant::now();
        run_shortcut_cycles(&folder.cycle, &schedule, &mut timers, is_refresh, &cancel).await.expect("not stopped");
        let due = timers.find_next_due().expect("a next round");
        assert!((began_at + wait..=tokio::time::Instant::now() + wait).contains(&due), "{unreadable:?}: due in {:?}", due - began_at);
        assert_eq!(list_shared_page_requests(&folder).await.len(), listed, "{unreadable:?}");
        unreadable.into_iter().for_each(|table| rename("unreadable", table));
    }
}

/// The owner's drive refused to list a folder's changes once, and at the next refresh answers the
/// first page and fails before the second: the folder is tried again by the clock, and the other
/// folder of that drive, which waits for it, is listed.
#[tokio::test]
async fn a_folder_whose_changes_were_not_listed_once_holds_no_other_back_for_good() {
    let folder = ListedFolder::start_with_shortcut().await;
    add_second_shortcut(&folder);
    folder.graph.with(|cloud| cloud.script("GET", "items/T/delta", wiremock::ResponseTemplate::new(501), 1));
    let poller = start(&folder, Schedule { shortcut_interval: LONG, ..Schedule::polled(LONG, vec![Duration::from_millis(50)]) });
    let listed_b = || folder.graph.with(|cloud| cloud.count("GET", "items/B/delta"));
    wait_until("the other folder is listed", || listed_b() == 1).await;
    let shortcut = folder.item("S").expect("the shortcut's row").local_item_id;
    assert_eq!(folder.fixture.shortcut_states.find(shortcut).trouble, Some(ShortcutTrouble::ChangesNotListed));

    script_shared_page(&folder, "T", &["T!x.txt"], &[], false);
    folder.graph.with(|cloud| cloud.script("GET", "items/T/delta/page-2", wiremock::ResponseTemplate::new(400), 1));
    script_shared_page(&folder, "T", &["T"], &[], true);
    poller.handle().refresh();
    wait_until("the other folder is listed again", || listed_b() == 2).await;
    poller.stop().await;
    let requests = list_shared_page_requests(&folder).await;
    assert_eq!(requests, ["items/T/delta", "items/B/delta", "items/T/delta", "items/T/delta/page-2", "items/T/delta/page-2", "items/B/delta"]);
}
