use super::*;

const GB: u64 = 1 << 30;

#[test]
fn every_download_that_fits_beyond_the_reserve_is_started() {
    assert_eq!(decide_downloads_held_for_space(&[GB, 2 * GB], 0, Some(13 * GB), 10 * GB), vec![false, false]);
}

#[test]
fn a_download_that_does_not_fit_is_held_and_a_smaller_one_after_it_is_not() {
    assert_eq!(decide_downloads_held_for_space(&[GB, 5 * GB, GB, 2 * GB], 0, Some(12 * GB), 10 * GB), vec![false, true, false, true]);
}

#[test]
fn the_downloads_that_run_count_with_their_whole_size() {
    assert_eq!(decide_downloads_held_for_space(&[GB], 2 * GB, Some(12 * GB), 10 * GB), vec![true]);
    assert_eq!(decide_downloads_held_for_space(&[GB], GB, Some(12 * GB), 10 * GB), vec![false]);
}

#[test]
fn with_less_free_than_the_reserve_every_download_with_content_is_held() {
    assert_eq!(decide_downloads_held_for_space(&[1, GB], 0, Some(9 * GB), 10 * GB), vec![true, true]);
}

#[test]
fn an_empty_file_is_never_held() {
    assert_eq!(decide_downloads_held_for_space(&[0], 0, Some(0), 10 * GB), vec![false]);
}

#[test]
fn free_space_that_cannot_be_measured_holds_nothing() {
    assert_eq!(decide_downloads_held_for_space(&[GB, 100 * GB], 0, None, 10 * GB), vec![false, false]);
}

/// Two downloads held, then one of them may start and another is held: the two that wait are
/// said, with their bytes, beside the free space and the reserve; none is said when the free
/// space could not be measured, nor when none waits any more.
#[test]
fn the_downloads_that_wait_are_kept_across_choices_until_they_may_start() {
    let id = LocalItemId::new;
    let mut waits = SpaceWaits::default();
    assert_eq!(waits.describe(Some(12 * GB), 10 * GB), None, "none waits");
    waits.note([id(1)], [(id(2), 5 * GB), (id(3), 3 * GB)], 100);
    waits.note([id(2)], [(id(4), 4 * GB)], 110);
    assert_eq!(waits.describe(Some(12 * GB), 10 * GB), Some(DiskSpaceShortage { count: 2, bytes: 7 * GB, free_space: 12 * GB, reserve: 10 * GB }));
    assert_eq!(waits.describe(None, 10 * GB), None, "the free space could not be measured");
    waits.note([id(3), id(4)], [], 120);
    assert_eq!((waits.describe(Some(12 * GB), 10 * GB), waits.find_check()), (None, None));
    assert_eq!(count_reserve_bytes(10), 10 * GB);
}

/// The check comes due `SPACE_CHECKED_EVERY` seconds after the first download held, whatever
/// choices held others since. With space for none, all wait on for the next check; with space
/// for two of the three beside a download that runs, those two are taken and the third waits;
/// with the last taken, no check is due.
#[test]
fn the_check_of_the_space_takes_what_fits_together_and_the_rest_waits_for_the_next() {
    let id = LocalItemId::new;
    let mut waits = SpaceWaits::default();
    waits.note([], [(id(7), GB)], 100);
    waits.note([], [(id(3), 2 * GB), (id(5), 4 * GB)], 130);
    assert_eq!(waits.find_check(), Some(100 + SPACE_CHECKED_EVERY));
    assert_eq!(waits.take_fitting(0, Some(10 * GB), 10 * GB, 160), Vec::new(), "no space beyond the reserve");
    assert_eq!((waits.list_items(), waits.find_check()), (vec![id(3), id(5), id(7)], Some(160 + SPACE_CHECKED_EVERY)));
    assert_eq!(waits.take_fitting(GB, Some(14 * GB), 10 * GB, 220), vec![id(3), id(7)]);
    assert_eq!((waits.list_items(), waits.find_check()), (vec![id(5)], Some(220 + SPACE_CHECKED_EVERY)));
    assert_eq!(waits.take_fitting(0, Some(40 * GB), 10 * GB, 280), vec![id(5)]);
    assert_eq!((waits.list_items(), waits.find_check()), (Vec::new(), None));
}

#[test]
fn a_file_that_left_the_queue_waits_no_more() {
    let id = LocalItemId::new;
    let mut waits = SpaceWaits::default();
    waits.note([], [(id(3), GB), (id(5), GB)], 100);
    waits.forget(&[id(3), id(9)].into());
    assert_eq!((waits.list_items(), waits.find_check()), (vec![id(5)], Some(100 + SPACE_CHECKED_EVERY)));
    waits.forget(&[id(5)].into());
    assert_eq!((waits.list_items(), waits.find_check()), (Vec::new(), None));
}

/// One download held and none that fits: every download is held. One that fits, or none at
/// all, and it is not.
#[test]
fn every_download_is_held_when_one_is_and_none_fits() {
    assert!(is_every_download_held(&[true]));
    assert!(is_every_download_held(&[true, true]));
    assert!(!is_every_download_held(&[true, false]), "one fits");
    assert!(!is_every_download_held(&[]), "no download");
}
