use super::*;

fn read(count: usize, has_step: bool, next_from: i64, queue_count: u64) -> PinnedFilesRead {
    PinnedFilesRead { count, has_step, next_from: Some(LocalItemId::new(next_from)), queue_count }
}

/// A queue of 3,000 files read 1,000 at a time: a read that gave steps is full while the queue
/// holds more; reads with no step go on until they passed over the whole queue once, and a plan
/// that gives a step again begins the count anew; a read of fewer than it may is never full.
#[test]
fn the_cursor_moves_to_where_the_plan_found_work_and_the_read_is_full_until_it_went_round() {
    let mut cursor = PinnedCursor::default();
    assert_eq!(cursor.from(), None, "the queue's first file");
    assert!(cursor.note_read(&read(1000, true, 1, 3000), 1000), "steps given, and more in the queue");
    assert_eq!(cursor.from(), Some(LocalItemId::new(1)), "where the plan found work");

    assert!(cursor.note_read(&read(1000, false, 1001, 3000), 1000), "all held: the next thousand");
    assert!(cursor.note_read(&read(1000, false, 2001, 3000), 1000));
    assert!(!cursor.note_read(&read(1000, false, 1, 3000), 1000), "round the queue once: no more at once");
    assert_eq!(cursor.from(), Some(LocalItemId::new(1)));

    assert!(cursor.note_read(&read(1000, true, 5, 3000), 1000), "a step again");
    assert!(cursor.note_read(&read(1000, false, 1005, 3000), 1000), "counted anew from that plan");
    assert!(!cursor.note_read(&read(400, true, 7, 400), 1000), "the whole queue was read");
    assert!(!cursor.note_read(&PinnedFilesRead::default(), 1000), "an empty queue");
    assert_eq!(cursor.from(), None);
}

/// A queue that grew while all of it was held (a pin, a listing that brought files below one):
/// the reads go round it again, for the new files may download.
#[test]
fn a_queue_that_grew_is_gone_round_anew() {
    let mut cursor = PinnedCursor::default();
    assert!(cursor.note_read(&read(1000, false, 1001, 2000), 1000));
    assert!(!cursor.note_read(&read(1000, false, 1, 2000), 1000), "round the queue once");
    assert!(cursor.note_read(&read(1000, false, 1001, 2500), 1000), "500 more: round it again");
    assert!(cursor.note_read(&read(1000, false, 2001, 2500), 1000));
    assert!(!cursor.note_read(&read(1000, false, 501, 2500), 1000), "and once round it, no more");
    assert!(!cursor.note_read(&read(1000, false, 1501, 2400), 1000), "fewer files: nothing new to read");
}

/// The downloads whose try came due: the next read begins at the first of them, and the reads
/// may go round the queue anew; with none, the cursor stays.
#[test]
fn a_download_whose_try_came_due_is_read_next() {
    let mut cursor = PinnedCursor::default();
    assert!(cursor.note_read(&read(1000, false, 1001, 2000), 1000));
    assert!(!cursor.note_read(&read(1000, false, 1, 2000), 1000), "round the queue once");
    cursor.come_back_to([]);
    assert_eq!(cursor.from(), Some(LocalItemId::new(1)), "none due: as it was");
    cursor.come_back_to([LocalItemId::new(1700), LocalItemId::new(1500)]);
    assert_eq!(cursor.from(), Some(LocalItemId::new(1500)));
    assert!(cursor.note_read(&read(1000, false, 501, 2000), 1000), "gone round anew from there");
}

/// A refresh after the reads went round the queue: the next read begins at its first file, and
/// the reads go round it anew.
#[test]
fn a_refresh_reads_the_queue_anew_from_its_first_file() {
    let mut cursor = PinnedCursor::default();
    assert!(cursor.note_read(&read(1000, false, 1001, 2000), 1000));
    assert!(!cursor.note_read(&read(1000, false, 1, 2000), 1000), "round the queue once");
    cursor.note_read(&read(1000, false, 1001, 2000), 1000);
    cursor.begin_anew();
    assert_eq!(cursor.from(), None, "the queue's first file");
    assert!(cursor.note_read(&read(1000, false, 1001, 2000), 1000), "gone round anew");
}
