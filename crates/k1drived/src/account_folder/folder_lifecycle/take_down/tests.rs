use std::path::PathBuf;
use std::sync::Arc;

use super::*;
use crate::mount::TakeDownCause;
use crate::account_folder::folder_lifecycle::folder::TakeDownTry;
use crate::account_folder::folder_lifecycle::staged_folder::{make_folder_lifecycle, make_kept_parts, read_sync, stage_folder, wait_for_folder, START, the_cause as store_failed};
use crate::account_folder::testing::{read_last_error, read_root_state};
use crate::mount::item_fixture::ItemFixture;

const MINUTE: i64 = 60;

/// The sync of a folder a fault took down, with `attempt` starts tried and the next due at
/// `next_try_at`.
fn taken_down(attempt: u32, next_try_at: Option<i64>) -> Sync {
    Sync::Stopped(Why::TakenDown { cause: the_cause(), attempt, next_try_at })
}

/// What the folders of these tests were taken down for.
fn the_cause() -> FolderTrouble {
    FolderTrouble::TakenDown { path: PathBuf::from("/home/u/OneDrive"), cause: TakeDownCause::UndoFailed { path: PathBuf::from("/home/u/OneDrive/a") } }
}

/// The count and the time of the next try of a folder that is taken down; `None` for any
/// other state.
async fn read_take_down(lifecycle: &FolderLifecycle) -> Option<(u32, Option<i64>)> {
    read_sync(lifecycle, |folder| match folder.up().map(|up| &up.sync) {
        Some(Sync::Stopped(Why::TakenDown { cause, attempt, next_try_at })) => {
            assert_eq!(*cause, the_cause(), "the cause is kept as it was");
            Some((*attempt, *next_try_at))
        }
        _ => None,
    })
    .await
}

#[test]
fn the_pause_before_a_try_grows_from_a_minute_to_an_hour_and_stays_there() {
    let cases = [(0, 1), (1, 5), (2, 30), (3, 60), (4, 60), (u32::MAX, 60)];
    for (attempt, minutes) in cases {
        assert_eq!(decide_retry_wait(attempt), std::time::Duration::from_secs(minutes * 60), "attempt {attempt}");
    }
}

#[test]
fn a_folder_taken_down_for_the_first_time_is_tried_as_the_first() {
    assert_eq!(decide_take_down_attempt(None, START), 1);
}

#[test]
fn a_try_that_was_taken_down_again_soon_is_followed_by_the_next() {
    let stayed_up = STAYED_UP_AFTER.as_secs() as i64;
    for (attempt, up_for) in [(1, 0), (1, 5), (3, stayed_up - 1), (0, 30)] {
        let last = TakeDownTry { attempt, started_at: START };
        assert_eq!(decide_take_down_attempt(Some(last), START + up_for), attempt + 1, "attempt {attempt}, up for {up_for} s");
    }
}

#[test]
fn a_try_that_stayed_up_starts_the_count_over() {
    let stayed_up = STAYED_UP_AFTER.as_secs() as i64;
    for up_for in [stayed_up, stayed_up + 1, 24 * 3600] {
        let last = TakeDownTry { attempt: 4, started_at: START };
        assert_eq!(decide_take_down_attempt(Some(last), START + up_for), 1, "up for {up_for} s");
    }
}

/// The owner's timer: each try that is refused is counted, and the next is due after the
/// pause of that count — 1, 5 and 30 minutes, then hourly. The service has no drive, so
/// every start is refused before anything is opened.
#[tokio::test]
async fn a_folder_taken_down_is_tried_again_after_a_growing_pause_and_each_refused_try_is_counted() {
    let lifecycle = make_folder_lifecycle();
    let clock = Arc::clone(&lifecycle.clock);
    let folder = tempfile::tempdir().unwrap();
    stage_folder(&lifecycle.part, folder.path(), taken_down(0, Some(START + MINUTE)), None).await;
    let timer = tokio::spawn(FolderLifecycle::retry_after_take_down(Arc::downgrade(&lifecycle.part)));

    let mut now = START;
    for (tried, pause_before, pause_after) in [(1, 1, 5), (2, 5, 30), (3, 30, 60), (4, 60, 60)] {
        // A moment before the try is due nothing was tried.
        clock.advance(pause_before * MINUTE - 1);
        tokio::task::yield_now().await;
        assert_eq!(read_take_down(&lifecycle.part).await, Some((tried - 1, Some(now + pause_before * MINUTE))), "before try {tried}");
        clock.advance(1);
        now += pause_before * MINUTE;
        wait_for_folder(&lifecycle.part, |folder| matches!(folder.up().map(|up| &up.sync), Some(Sync::Stopped(Why::TakenDown { attempt, .. })) if *attempt == tried)).await;
        assert_eq!(read_take_down(&lifecycle.part).await, Some((tried, Some(now + pause_after * MINUTE))), "after try {tried}");
        assert_eq!(read_sync(&lifecycle.part, |folder| folder.up().and_then(|up| up.take_down_try)).await, None, "a refused try is over");
    }
    assert!(!timer.is_finished(), "the timer waits for the next try");
    timer.abort();
}

/// A folder the user started during the pause is not the timer's
/// try any more, and the timer changes nothing of it — it takes no change of the folder,
/// which would stop a sync that runs.
#[tokio::test]
async fn a_timer_that_finds_the_folder_started_by_the_user_changes_nothing() {
    let lifecycle = make_folder_lifecycle();
    let clock = Arc::clone(&lifecycle.clock);
    let folder = tempfile::tempdir().unwrap();
    stage_folder(&lifecycle.part, folder.path(), taken_down(0, Some(START + MINUTE)), None).await;
    let timer = tokio::spawn(FolderLifecycle::retry_after_take_down(Arc::downgrade(&lifecycle.part)));
    // The timer has read its try and waits.
    tokio::task::yield_now().await;

    // "Sync now" during the pause: the folder is no longer taken down.
    stage_folder(&lifecycle.part, folder.path(), Sync::Stopped(Why::NotStarted), None).await;
    let mut published = lifecycle.part.published_folder.subscribe();
    published.borrow_and_update();

    clock.advance(MINUTE);
    timer.await.unwrap();
    assert!(!published.has_changed().unwrap(), "no change of the folder was made: nothing was stopped");
    assert!(read_sync(&lifecycle.part, |folder| matches!(folder.up().map(|up| &up.sync), Some(Sync::Stopped(Why::NotStarted)))).await);
}

/// A folder taken down again while a timer of an earlier take-down waits: the earlier timer
/// tells its try from the new one by the time it is due, and leaves the new one alone.
#[tokio::test]
async fn a_timer_of_an_earlier_take_down_leaves_a_later_one_to_its_own_timer() {
    let lifecycle = make_folder_lifecycle();
    let clock = Arc::clone(&lifecycle.clock);
    let folder = tempfile::tempdir().unwrap();
    stage_folder(&lifecycle.part, folder.path(), taken_down(0, Some(START + MINUTE)), None).await;
    let earlier = tokio::spawn(FolderLifecycle::retry_after_take_down(Arc::downgrade(&lifecycle.part)));
    tokio::task::yield_now().await;

    // Started by the user and taken down again 30 s later: the same count, another time.
    stage_folder(&lifecycle.part, folder.path(), taken_down(0, Some(START + 30 + MINUTE)), None).await;
    clock.advance(MINUTE);
    earlier.await.unwrap();
    assert_eq!(read_take_down(&lifecycle.part).await, Some((0, Some(START + 30 + MINUTE))), "not tried by the earlier timer");
}

/// The daemon stops during the pause: no try is due any more, the timer ends without a
/// start, and nothing starts the folder afterwards.
#[tokio::test]
async fn the_daemons_end_during_the_pause_ends_the_timer_without_a_try() {
    let lifecycle = make_folder_lifecycle();
    let clock = Arc::clone(&lifecycle.clock);
    let folder = tempfile::tempdir().unwrap();
    stage_folder(&lifecycle.part, folder.path(), taken_down(2, Some(START + 30 * MINUTE)), None).await;
    let timer = tokio::spawn(FolderLifecycle::retry_after_take_down(Arc::downgrade(&lifecycle.part)));
    tokio::task::yield_now().await;

    assert_eq!(lifecycle.part.end_at_daemon_stop().await, None, "no mount to tell the desktop of");
    assert_eq!(read_take_down(&lifecycle.part).await, Some((2, None)));
    clock.advance(30 * MINUTE);
    timer.await.unwrap();
    assert_eq!(read_take_down(&lifecycle.part).await, Some((2, None)), "not tried, not counted");

    // "Sync now" after the daemon's end starts nothing either: the state is as it was.
    assert!(lifecycle.part.refresh().await.is_err());
    assert_eq!(read_take_down(&lifecycle.part).await, Some((2, None)));
}

/// A timer whose lifecycle is gone ends by itself.
#[tokio::test]
async fn a_timer_ends_when_its_lifecycle_is_gone() {
    let lifecycle = make_folder_lifecycle();
    let clock = Arc::clone(&lifecycle.clock);
    let folder = tempfile::tempdir().unwrap();
    stage_folder(&lifecycle.part, folder.path(), taken_down(0, Some(START + MINUTE)), None).await;
    let timer = tokio::spawn(FolderLifecycle::retry_after_take_down(Arc::downgrade(&lifecycle.part)));
    tokio::task::yield_now().await;
    drop(lifecycle);
    clock.advance(MINUTE);
    timer.await.unwrap();
}

/// A Forget is never refused, whatever the folder's sync is: a folder a fault took down is
/// forgotten, `config.toml` records none, and its timer finds nothing to try.
#[tokio::test]
async fn a_forget_of_a_folder_that_is_taken_down_is_made_and_its_timer_tries_nothing() {
    let lifecycle = make_folder_lifecycle();
    let clock = Arc::clone(&lifecycle.clock);
    let folder = tempfile::tempdir().unwrap();
    stage_folder(&lifecycle.part, folder.path(), taken_down(1, Some(START + 5 * MINUTE)), None).await;
    let timer = tokio::spawn(FolderLifecycle::retry_after_take_down(Arc::downgrade(&lifecycle.part)));
    tokio::task::yield_now().await;

    lifecycle.part.unregister_root().await.expect("a Forget is not refused");
    assert!(lifecycle.part.root().is_none());
    assert_eq!(read_root_state(&lifecycle.state), "none");
    clock.advance(5 * MINUTE);
    timer.await.unwrap();
    assert!(read_sync(&lifecycle.part, |folder| folder.record().is_none()).await);
    assert!(matches!(lifecycle.part.unregister_root().await, Err(SyncError::NoRoot)), "nothing is left to forget");
}

/// What is published of a folder and of its sync goes with it, whatever wrote it; what is the
/// account's stays.
#[tokio::test]
async fn a_forget_clears_all_that_is_published_of_the_folder_and_keeps_the_accounts() {
    let lifecycle = make_folder_lifecycle();
    let folder = tempfile::tempdir().unwrap();
    stage_folder(&lifecycle.part, folder.path(), Sync::Stopped(Why::CannotStart(store_failed())), None).await;
    lifecycle.state.update(|s| {
        s.cycle.items_listed = 7;
        s.cycle.last_checked = START;
        s.cycle.shared_folders = vec![k1drive_dbus::rows::SharedFolder { path: "/h/OneDrive/Trips".into(), owner: "Ann".into(), access: "read".into(), state: "unreachable".into() }];
        s.local.local_bytes = 4096;
        s.local.pinned_count = 2;
        s.local.scan.started = START;
        s.transfers.pinned_queue.count = 3;
        s.settings.free_space_reserve_gb = 5;
    });

    lifecycle.part.unregister_root().await.unwrap();
    assert_eq!(lifecycle.account.unsent_told(), Some(0), "an account counts nothing of a folder that is gone");
    let after = lifecycle.state.get();
    assert_eq!(after.cycle, crate::status::snapshot::CycleStatus::default());
    assert_eq!(after.local, crate::status::snapshot::LocalStatus::default());
    assert_eq!(after.transfers.pinned_queue, crate::status::snapshot::PinnedQueue::default());
    assert_eq!(after.settings.free_space_reserve_gb, 5, "the account's own setting");
}

/// Whoever shows a directory of a folder that is forgotten is told to read it again: every
/// directory the folder showed, one the cloud alone has too, by the store that goes with it.
#[test]
fn a_forget_tells_the_desktop_to_read_the_folders_directories_again() {
    use futures_util::StreamExt;

    let bus = k1drive_dbus::testing::TestBus::start();
    let fixture = ItemFixture::new();
    fixture.show_cloud_directory("docs");
    fixture.runtime().block_on(async {
        let listener = bus.connect().await;
        let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).interface("org.kde.KDirNotify").member("FilesAdded").build().unwrap();
        let mut told = zbus::MessageStream::for_match_rule(rule, &listener, None).await.unwrap();

        let lifecycle = crate::account_folder::testing::FolderFixture::new().with_folder_lifecycle(None, Some(bus.connect().await));
        stage_folder(&lifecycle.part, &fixture.folder(), Sync::Stopped(Why::NotStarted), Some(make_kept_parts(&fixture))).await;
        lifecycle.part.unregister_root().await.unwrap();

        for directory in [fixture.folder(), fixture.folder().join("docs")] {
            // The bound is the test's own guard against a signal that never comes, not a wait.
            let message = tokio::time::timeout(std::time::Duration::from_secs(30), told.next()).await.expect("the desktop is told").unwrap().unwrap();
            let (url,): (String,) = message.body().deserialize().unwrap();
            let expected = url::Url::from_directory_path(&directory).unwrap();
            assert_eq!(url, expected.as_str().trim_end_matches('/'));
        }
    });
}

/// `Accounts.Remove`'s first step is a Forget that is not refused either, and retires the
/// account: with a folder it answers the folder, with none it answers none.
#[tokio::test]
async fn a_retirement_forgets_the_folder_and_takes_no_registration_afterwards() {
    let lifecycle = make_folder_lifecycle();
    let folder = tempfile::tempdir().unwrap();
    stage_folder(&lifecycle.part, folder.path(), Sync::Stopped(Why::CannotStart(store_failed())), None).await;
    assert_eq!(lifecycle.part.retire().await.unwrap(), Some(folder.path().to_owned()));
    assert!(matches!(lifecycle.part.register_root(folder.path()).await, Err(SyncError::Removing)));
    assert_eq!(lifecycle.part.retire().await.unwrap(), None, "an account with no folder is retired all the same");
}

/// The account's own record of its folder says what `config.toml` does: written with it, and
/// gone with a Forget.
#[tokio::test]
async fn a_forget_takes_the_accounts_own_record_of_its_folder_with_it() {
    let lifecycle = make_folder_lifecycle();
    let folder = tempfile::tempdir().unwrap();
    let section = &lifecycle.account_section;
    let record = section.folder_record_path().to_owned();
    let root = crate::folder::root::SyncRoot { path: folder.path().to_owned(), root_id: "root-id".into() };
    section.save_root(Some(&section.make_root_config(&root, true))).unwrap();
    let recorded = crate::config::folder_record::read(&record).unwrap().map(|root| (root.path, root.baloo_excluded));
    assert_eq!(recorded, Some((folder.path().to_owned(), true)));

    stage_folder(&lifecycle.part, folder.path(), Sync::Stopped(Why::CannotStart(store_failed())), None).await;
    lifecycle.part.unregister_root().await.unwrap();
    assert!(!record.exists());
}

/// A record that cannot be removed refuses the Forget before anything is changed: the folder
/// stays registered, and recorded in both.
#[tokio::test]
async fn a_forget_whose_record_cannot_go_is_refused_and_changes_nothing() {
    // SAFETY: no arguments, no failure. Root removes a file whatever the directory's mode.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    let lifecycle = make_folder_lifecycle();
    let folder = tempfile::tempdir().unwrap();
    let section = &lifecycle.account_section;
    let record = section.folder_record_path().to_owned();
    let root = crate::folder::root::SyncRoot { path: folder.path().to_owned(), root_id: "root-id".into() };
    section.save_root(Some(&section.make_root_config(&root, false))).unwrap();
    stage_folder(&lifecycle.part, folder.path(), Sync::Stopped(Why::CannotStart(store_failed())), None).await;
    let directory = record.parent().unwrap().to_owned();
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o555)).unwrap();

    let refused = lifecycle.part.unregister_root().await;
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(matches!(refused, Err(SyncError::Config(_))), "{refused:?}");
    assert!(lifecycle.part.root().is_some(), "the folder stays registered");
    assert!(record.exists());
    assert!(section.read_root().is_some(), "and recorded in config.toml");
}

/// A report of a take-down that reaches the owner for a mount that did not ask for one —
/// the folder's mount is another by now — takes nothing down: the folder keeps its parts
/// and its sync is what it was.
#[test]
fn a_report_for_a_mount_that_did_not_ask_takes_nothing_down() {
    use crate::account_folder::folder_lifecycle::staged_folder::make_kept_parts;
    use crate::mount::item_fixture::ItemFixture;

    let fixture = ItemFixture::new();
    fixture.runtime().block_on(async {
        let lifecycle = make_folder_lifecycle();
        let kept = make_kept_parts(&fixture);
        let mount = Arc::clone(&kept.mount);
        assert!(!mount.is_take_down_asked());
        stage_folder(&lifecycle.part, &fixture.folder(), Sync::Stopped(Why::NotStarted), Some(kept)).await;

        FolderLifecycle::take_folder_down_for_fault(Arc::downgrade(&lifecycle.part), TakeDownCause::UndoFailed { path: "of another mount".into() }).await;
        assert!(read_sync(&lifecycle.part, |folder| matches!(folder.up().map(|up| &up.sync), Some(Sync::Stopped(Why::NotStarted)))).await);
        assert!(lifecycle.part.published_folder().mount().is_some_and(|kept| Arc::ptr_eq(&kept, &mount)), "the folder keeps its mount");
        assert_eq!(read_last_error(&lifecycle.state), "");

        let kept = lifecycle.part.folder.write().await.record_mut().and_then(|record| record.kept.parts.take());
        lifecycle.part.published_folder.send_replace(crate::account_folder::folder_lifecycle::folder::PublishedFolder::default());
        tokio::task::spawn_blocking(move || drop((kept, mount))).await.unwrap();
    });
}
