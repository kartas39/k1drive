//! The files one folder sent whose content the cloud made anew of the one sent
//! (`StoredContent::MayBeRewritten`, `ConfirmedItem::rewritten_from`): whose content is
//! to be downloaded at once after the plan took the cloud's in place of the copy here.
//!
//! Somebody saved the file here a moment ago, and it was whole on this computer. Taking the
//! cloud's content drops that copy, as for any change in the cloud; but nobody changed
//! this file in the cloud, and who saved it would find it online-only. So what the sending
//! took off the disk is brought back.
//!
//! **State owned:** the items, for the life of the folder's sync. Put by the sending
//! (`CloudSteps`), as its commit was written; taken by the plan's task, as the step that
//! took the cloud's content is settled. Kept nowhere else: after a stop of the daemon
//! between the two, the file is online-only until something reads it, and nothing is lost.
//!
//! **Tested without the rest:**
// test: a_rewritten_file_is_taken_once
// test: a_later_sending_the_cloud_kept_as_sent_takes_the_file_out

use std::collections::BTreeSet;

use k1drive_tree::LocalItemId;

/// The files sent whose content the cloud rewrote and the folder did not take yet.
#[derive(Debug, Default)]
pub(crate) struct RewrittenFiles {
    items: std::sync::Mutex<BTreeSet<LocalItemId>>,
}

impl RewrittenFiles {
    /// A content of `item` was sent, its commit written, and the cloud rewrote it
    /// (`is_rewritten`) or kept it as sent: what an earlier sending of the file said is void.
    pub(crate) fn note_sent(&self, item: LocalItemId, is_rewritten: bool) {
        let mut items = crate::panic::lock(&self.items);
        match is_rewritten {
            true => items.insert(item),
            false => items.remove(&item),
        };
    }

    /// Whether `item` is such a file; it is none from here on.
    pub(crate) fn take(&self, item: LocalItemId) -> bool {
        crate::panic::lock(&self.items).remove(&item)
    }
}

#[cfg(test)]
mod tests;
