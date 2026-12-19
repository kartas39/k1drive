use std::time::Duration;

use k1drive_tree::CloudItemId;

use super::*;

fn target(item: &str) -> CloudItemReference {
    CloudItemReference { drive_id: DriveId::new("d2").expect("a drive id"), item_id: CloudItemId::new(item) }
}

fn shortcut(id: i64, item: &str) -> Shortcut {
    Shortcut { shortcut: LocalItemId::new(id), target: target(item) }
}

fn ids(due: Vec<Shortcut>) -> Vec<i64> {
    due.into_iter().map(|shortcut| shortcut.shortcut.as_i64()).collect()
}

fn schedule() -> Schedule {
    Schedule { shortcut_interval: Duration::from_secs(300), retry: vec![Duration::from_secs(5)], ..Schedule::default() }
}

#[test]
fn a_new_shortcut_is_due_at_once_and_then_after_its_wait() {
    let now = Instant::now();
    let mut timers = ShortcutTimers::default();
    timers.follow(&[shortcut(1, "T1")], &HashSet::new(), now);
    assert_eq!(ids(timers.list_due(now)), [1]);

    timers.note_end(LocalItemId::new(1), ShortcutCycleEnd::Ended, &schedule(), now);
    assert_eq!(ids(timers.list_due(now)), Vec::<i64>::new());
    assert_eq!(timers.find_next_due(), Some(now + Duration::from_secs(300)));
    timers.follow(&[shortcut(1, "T1")], &HashSet::new(), now);
    assert_eq!(ids(timers.list_due(now + Duration::from_secs(300))), [1]);

    timers.note_end(LocalItemId::new(1), ShortcutCycleEnd::ChangesNotListed, &schedule(), now);
    assert_eq!(timers.find_next_due(), None);
}

#[test]
fn a_refresh_and_a_pointer_written_make_a_shortcut_due_and_a_changed_target_starts_anew() {
    let now = Instant::now();
    let mut timers = ShortcutTimers::default();
    let shortcuts = [shortcut(1, "T1"), shortcut(2, "T2"), shortcut(3, "T3")];
    timers.follow(&shortcuts, &HashSet::new(), now);
    for id in 1..=3 {
        timers.note_end(LocalItemId::new(id), ShortcutCycleEnd::Failed { failures_before: 0 }, &schedule(), now);
    }
    assert_eq!(timers.count_failures(LocalItemId::new(3)), 1);

    timers.follow(&shortcuts, &HashSet::from([target("T2")]), now);
    assert_eq!(ids(timers.list_due(now)), [2]);

    timers.follow(&[shortcut(1, "T1"), shortcut(2, "T2"), shortcut(3, "T9")], &HashSet::new(), now);
    assert_eq!(ids(timers.list_due(now)), [1, 2, 3], "and the others into the drive it pointed into");
    assert_eq!((timers.count_failures(LocalItemId::new(1)), timers.count_failures(LocalItemId::new(3))), (1, 0));

    for id in 1..=3 {
        timers.note_end(LocalItemId::new(id), ShortcutCycleEnd::Ended, &schedule(), now);
    }
    timers.refresh(now);
    assert_eq!(ids(timers.list_due(now)), [1, 2, 3]);
}

#[test]
fn a_shortcut_the_rows_do_not_have_is_forgotten_and_failures_count_up_to_an_end() {
    let now = Instant::now();
    let mut timers = ShortcutTimers::default();
    timers.follow(&[shortcut(1, "T1"), shortcut(2, "T2")], &HashSet::new(), now);
    timers.note_end(LocalItemId::new(2), ShortcutCycleEnd::Failed { failures_before: 0 }, &schedule(), now);
    assert_eq!(timers.find_next_due(), Some(now));
    timers.note_end(LocalItemId::new(2), ShortcutCycleEnd::Failed { failures_before: 1 }, &schedule(), now);
    assert_eq!(timers.count_failures(LocalItemId::new(2)), 2);
    timers.note_end(LocalItemId::new(2), ShortcutCycleEnd::Ended, &schedule(), now);
    assert_eq!(timers.count_failures(LocalItemId::new(2)), 0);

    timers.follow(&[shortcut(2, "T2")], &HashSet::new(), now);
    assert_eq!(ids(timers.list_due(now + Duration::from_secs(300))), [2]);
    timers.note_end(LocalItemId::new(1), ShortcutCycleEnd::Ended, &schedule(), now);
    assert_eq!(timers.count_failures(LocalItemId::new(1)), 0);
}

/// The folder a shortcut showed may be inside the one another shows, which lists it from then on:
/// each other shortcut into the same drive is due, and one into another drive is not.
#[test]
fn a_shortcut_that_goes_makes_the_others_into_its_drive_due() {
    let now = Instant::now();
    let elsewhere = Shortcut { shortcut: LocalItemId::new(4), target: CloudItemReference { drive_id: DriveId::new("d3").expect("a drive id"), item_id: CloudItemId::new("T4") } };
    let mut timers = ShortcutTimers::default();
    let follow = |timers: &mut ShortcutTimers, shortcuts: &[Shortcut]| {
        timers.follow(shortcuts, &HashSet::new(), now);
        let due = ids(timers.list_due(now));
        for id in 1..=4 {
            timers.note_end(LocalItemId::new(id), ShortcutCycleEnd::Ended, &schedule(), now);
        }
        due
    };
    assert_eq!(follow(&mut timers, &[shortcut(1, "T1"), shortcut(2, "T2"), shortcut(3, "T3"), elsewhere.clone()]), [1, 2, 3, 4]);
    assert_eq!(follow(&mut timers, &[shortcut(1, "T1"), shortcut(2, "T2"), elsewhere.clone()]), [1, 2], "the third is gone");
    assert_eq!(follow(&mut timers, &[shortcut(1, "T1"), shortcut(2, "T9"), elsewhere.clone()]), [1, 2], "the second points elsewhere");
    assert_eq!(follow(&mut timers, &[shortcut(1, "T1"), shortcut(2, "T9"), elsewhere]), Vec::<i64>::new());
}

/// While a shortcut is listed in part, the others into its drive are not listed, however long they
/// are due, and the poller is not woken for them; they go right after it. One into another drive
/// goes as ever.
#[test]
fn a_shortcut_listed_in_part_holds_back_the_others_into_its_drive_until_it_ended() {
    let (now, after) = (Instant::now(), |seconds| Duration::from_secs(seconds));
    let elsewhere = Shortcut { shortcut: LocalItemId::new(4), target: CloudItemReference { drive_id: DriveId::new("d3").expect("a drive id"), item_id: CloudItemId::new("T4") } };
    let mut timers = ShortcutTimers::default();
    timers.follow(&[shortcut(1, "T1"), shortcut(2, "T2"), shortcut(3, "T3"), elsewhere], &HashSet::new(), now);
    timers.note_end(LocalItemId::new(2), ShortcutCycleEnd::Failed { failures_before: 0 }, &schedule(), now);
    timers.follow_listed_in_part(&[LocalItemId::new(2)], &schedule(), now);
    assert_eq!(ids(timers.list_due(now)), [4]);
    timers.note_end(LocalItemId::new(4), ShortcutCycleEnd::Ended, &schedule(), now);
    assert_eq!(timers.find_next_due(), Some(now + after(5)), "when the one listed in part is tried again");
    assert_eq!(ids(timers.list_due(now + after(5))), [2]);

    timers.note_end(LocalItemId::new(2), ShortcutCycleEnd::Ended, &schedule(), now + after(5));
    timers.follow_listed_in_part(&[], &schedule(), now);
    assert_eq!(ids(timers.list_due(now + after(5))), [1, 3]);

    // Never is each held back by another.
    timers.follow_listed_in_part(&[LocalItemId::new(1), LocalItemId::new(3)], &schedule(), now);
    assert_eq!(ids(timers.list_due(now + after(5))), [1]);
}

/// Nothing is due by the clock before the rows are read again, however long a shortcut is due; a
/// refresh given meanwhile is kept.
#[test]
fn rows_that_cannot_be_read_are_read_again_on_the_retry_schedule() {
    let (now, after) = (Instant::now(), |seconds| Duration::from_secs(seconds));
    let mut timers = ShortcutTimers::default();
    timers.note_rows_unread(&schedule(), now);
    assert_eq!(timers.find_next_due(), Some(now + after(5)), "also before the first look");
    timers.follow(&[shortcut(1, "T1")], &HashSet::new(), now);
    assert_eq!(timers.find_next_due(), Some(now + after(5)));
    timers.note_rows_unread(&schedule(), now);
    assert_eq!(timers.find_next_due(), Some(now + after(300)), "beyond the schedule's end the shortcut's interval");

    timers.note_end(LocalItemId::new(1), ShortcutCycleEnd::Ended, &schedule(), now);
    timers.refresh(now + after(1));
    timers.note_rows_read();
    assert_eq!(timers.find_next_due(), Some(now + after(1)));
    timers.note_rows_unread(&schedule(), now);
    assert_eq!(timers.find_next_due(), Some(now + after(5)), "the failures are counted anew");
}

/// A shortcut whose drive lists no folder's changes is not asked by the clock; one whose listing
/// stopped between two pages is all the same, on the retry schedule, while others wait for it.
#[test]
fn a_shortcut_listed_in_part_is_always_tried_again_by_the_clock() {
    let (now, after) = (Instant::now(), |seconds| Duration::from_secs(seconds));
    let mut timers = ShortcutTimers::default();
    timers.follow(&[shortcut(1, "T1"), shortcut(2, "T2")], &HashSet::new(), now);
    let mut end_in_part = |now: Instant| {
        timers.note_end(LocalItemId::new(1), ShortcutCycleEnd::ChangesNotListed, &schedule(), now);
        timers.follow_listed_in_part(&[LocalItemId::new(1)], &schedule(), now);
        timers.find_next_due()
    };
    assert_eq!(end_in_part(now), Some(now + after(5)));
    assert_eq!(end_in_part(now + after(5)), Some(now + after(5 + 300)), "beyond the schedule's end the shortcut's interval");
    assert_eq!(ids(timers.list_due(now + after(305))), [1]);

    timers.note_end(LocalItemId::new(1), ShortcutCycleEnd::ChangesNotListed, &schedule(), now);
    timers.follow_listed_in_part(&[], &schedule(), now);
    assert_eq!(ids(timers.list_due(now + after(305))), [2], "with nothing of it listed in part it waits for a refresh, and the other for nothing");
}
