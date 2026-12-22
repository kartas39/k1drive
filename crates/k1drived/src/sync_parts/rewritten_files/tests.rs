//! The files the cloud rewrote, with nothing around them.

use super::*;

#[test]
fn a_rewritten_file_is_taken_once() {
    let files = RewrittenFiles::default();
    files.note_sent(LocalItemId::new(5), true);
    assert!(!files.take(LocalItemId::new(6)));
    assert!(files.take(LocalItemId::new(5)));
    assert!(!files.take(LocalItemId::new(5)));
}

#[test]
fn a_later_sending_the_cloud_kept_as_sent_takes_the_file_out() {
    let files = RewrittenFiles::default();
    files.note_sent(LocalItemId::new(5), true);
    files.note_sent(LocalItemId::new(5), false);
    assert!(!files.take(LocalItemId::new(5)));
}
