//! The files a pin holds for ("always keep on this device"), by local item id. A pin is kept
//! by the item id of the cloud of the file or directory it was put on
//! ([`TreeStore::pins`](crate::TreeStore::pins)): it follows the binding, and one on a
//! directory holds for every file the folder shows in it and below it, down to an item
//! that has an exception (`item_pins`). What is here reads the pins against the rows;
//! nothing here writes one.

use super::pinned_queue::{find_is_pinned, list_pinned_files_to_download};
use super::ItemStore;
use crate::model::{Item, LocalItemId};
use crate::TreeError;

impl ItemStore<'_> {
    /// Whether a pin holds for `item`: the nearest mark at it or above it in the folder
    /// is a pin. `false` for an item the folder does not show and for an id with no row. One
    /// read by the key.
    pub fn is_pinned(&self, item: LocalItemId) -> Result<bool, TreeError> {
        find_is_pinned(&self.store.conn, item)
    }

    /// The pinned files that agree on everything and whose content is not on disk: the
    /// two sides have the file at one place with one content, so that it is among neither
    /// the unsent items nor those the cloud changed, and all there is to do is to download
    /// it (`pinned_queue`). At most `limit` of them by local item id from `from` on, and round
    /// the queue's end up to `from`. By the index of the queue.
    pub fn list_pinned_files_to_download(&self, from: Option<LocalItemId>, limit: usize) -> Result<Vec<Item>, TreeError> {
        list_pinned_files_to_download(&self.store.conn, from, limit)
    }
}

#[cfg(test)]
mod tests;
