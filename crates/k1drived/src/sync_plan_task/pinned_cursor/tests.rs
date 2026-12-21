use super::*;

fn read(count: usize, has_step: bool, next_from: i64, queue_count: u64) -> PinnedFilesRead {
    PinnedFilesRead { count, has_step, next_from: Some(LocalItemId::new(next_from)), after_last: None, queue_count }
}

/// A queue of 3,000 files read 1,000 at a time: a read that gave steps is full while the queue
/// holds more; reads with no step go on until they passed over the whole queue once, and a plan
/// that gives a step again begins the count anew; a read of fewer than it may is never full.
#[test]
fn the_cursor_moves_to_where_the_plan_found_work_and_the_read_is_full_until_it_went_round() {
    let mut cursor = PinnedCursor::default();
    assert_eq!(cursor.from(), None, "the queue's first file");
    assert!(cursor.note_read(&read(1000, true, 1, 3000), 1000, 0), "steps given, and more in the queue");
    assert_eq!(cursor.from(), Some(LocalItemId::new(1)), "where the plan found work");

    assert!(cursor.note_read(&read(1000, false, 1001, 3000), 1000, 0), "all held: the next thousand");
    assert!(cursor.note_read(&read(1000, false, 2001, 3000), 1000, 0));
    assert!(!cursor.note_read(&read(1000, false, 1, 3000), 1000, 0), "round the queue once: no more at once");
    assert_eq!(cursor.from(), Some(LocalItemId::new(1)));

    assert!(cursor.note_read(&read(1000, true, 5, 3000), 1000, 0), "a step again");
    assert!(cursor.note_read(&read(1000, false, 1005, 3000), 1000, 0), "counted anew from that plan");
    assert!(!cursor.note_read(&read(400, true, 7, 400), 1000, 0), "the whole queue was read");
    assert!(!cursor.note_read(&PinnedFilesRead::default(), 1000, 0), "an empty queue");
    assert_eq!(cursor.from(), None);
}

/// The reads went round a queue all of it held, and an event came (a shared folder's first
/// listing ended, a pin): the reads go round it again from where the cursor is, for the event
/// may have freed any of its files.
#[test]
fn an_event_begins_a_new_pass_from_where_the_cursor_is() {
    let mut cursor = PinnedCursor::default();
    assert!(cursor.note_read(&read(1000, false, 1001, 3000), 1000, 0));
    assert!(cursor.note_read(&read(1000, false, 2001, 3000), 1000, 0));
    assert!(!cursor.note_read(&read(1000, false, 1, 3000), 1000, 0), "round the queue once");
    cursor.begin_pass();
    assert_eq!(cursor.from(), Some(LocalItemId::new(1)), "the cursor stays");
    assert!(cursor.note_read(&read(1000, false, 1001, 3000), 1000, 0), "round the queue again");
    assert!(cursor.note_read(&read(1000, false, 2001, 3000), 1000, 0));
    assert!(!cursor.note_read(&read(1000, false, 1, 3000), 1000, 0), "and once round it, no more");
}

/// The downloads whose try came due: the next read begins at the first of them, and the reads
/// may go round the queue anew; with none, the cursor stays.
#[test]
fn a_download_whose_try_came_due_is_read_next() {
    let mut cursor = PinnedCursor::default();
    assert!(cursor.note_read(&read(1000, false, 1001, 2000), 1000, 0));
    assert!(!cursor.note_read(&read(1000, false, 1, 2000), 1000, 0), "round the queue once");
    cursor.come_back_to([]);
    assert_eq!(cursor.from(), Some(LocalItemId::new(1)), "none due: as it was");
    cursor.come_back_to([LocalItemId::new(1700), LocalItemId::new(1500)]);
    assert_eq!(cursor.from(), Some(LocalItemId::new(1500)));
    assert!(cursor.note_read(&read(1000, false, 501, 2000), 1000, 0), "gone round anew from there");
}

/// A refresh after the reads went round the queue: the next read begins at its first file, and
/// the reads go round it anew.
#[test]
fn a_refresh_reads_the_queue_anew_from_its_first_file() {
    let mut cursor = PinnedCursor::default();
    assert!(cursor.note_read(&read(1000, false, 1001, 2000), 1000, 0));
    assert!(!cursor.note_read(&read(1000, false, 1, 2000), 1000, 0), "round the queue once");
    cursor.note_read(&read(1000, false, 1001, 2000), 1000, 0);
    cursor.begin_anew();
    assert_eq!(cursor.from(), None, "the queue's first file");
    assert!(cursor.note_read(&read(1000, false, 1001, 2000), 1000, 0), "gone round anew");
}

/// A read of 1,000 files whose plan gave steps from file 1, and every download of it waits for
/// space: taken as a read with no step, which goes on after its last file, 1001. With one
/// download that fits, it is taken as read.
#[test]
fn a_read_whose_every_download_waits_for_space_is_one_that_gave_no_step() {
    let read = PinnedFilesRead { count: 1000, has_step: true, next_from: Some(LocalItemId::new(1)), after_last: Some(LocalItemId::new(1001)), queue_count: 3000 };
    assert_eq!(decide_read_as_started(&read, true), PinnedFilesRead { has_step: false, next_from: Some(LocalItemId::new(1001)), ..read });
    assert_eq!(decide_read_as_started(&read, false), read);
}

/// A queue of 3,000 files read a thousand at a time, none given a step. All of them known to
/// wait for space: the read is not full, whatever was passed over. One that is not: the reads
/// go on. And a read that gave a step is full all the same.
#[test]
fn a_queue_that_waits_for_space_whole_is_not_gone_round() {
    let mut cursor = PinnedCursor::default();
    assert!(!cursor.note_read(&read(1000, false, 1001, 3000), 1000, 3000));
    cursor.begin_pass();
    assert!(cursor.note_read(&read(1000, false, 2001, 3000), 1000, 2999), "one may start");
    assert!(cursor.note_read(&read(1000, true, 2001, 3000), 1000, 3000));
}
