//! What tells whoever watches the folder that emblems changed: every
//! `ItemAnnouncement::MarksChanged` is queued here. Dolphin's plugin keeps the emblem of each
//! item it shows until the item, or a directory above it, is touched.
//!
//! **State owned:** none; it holds the bridge's queue and the mount's take-down.
//!
//! **Who tells it of what:** the store's thread, of what the rows say of an emblem, whoever
//! wrote them (`k1drive_tree::EmblemChanges`, [`EmblemAnnouncer::watch`]); and each part that
//! holds in memory what an emblem is answered from: the directories with a download below
//! (`DirectoriesWithDownloads`), the plan's answers and the access to the shared folders (the
//! plan's task, `SyncPlanTask::publish_round`). A caller names items: the bridge's thread finds
//! where the folder shows each when it touches it.
//!
//! **The root** has no emblem, and a touch of it makes the plugin read again all that it keeps.
//! So it is touched for a change of the whole folder alone, and left out of items: a download at
//! the top of the folder names it as a directory above the file.
//!
//! **Tested without the rest:**
// test: each_item_is_a_change_of_its_own_and_the_root_is_left_out
// test: what_the_rows_say_of_an_emblem_is_announced_whoever_wrote_it
// test: nothing_is_announced_once_a_take_down_was_asked

use std::sync::Arc;

use k1drive_tree::{EmblemChanges, LocalItemId, Store, TreeError};

use super::item_announcements::ItemAnnouncement;
use super::item_inotify_bridge::ItemInotifyBridge;
use super::mount_take_down::MountTakeDown;

/// The announcer of one mount's emblems. It never waits for the kernel: the bridge's queue
/// takes what it is told.
pub(crate) struct EmblemAnnouncer {
    inotify_bridge: Arc<ItemInotifyBridge>,
    mount_take_down: Arc<MountTakeDown>,
}

impl EmblemAnnouncer {
    /// Made by the mount's build, once the bridge's queue is there.
    pub(super) fn new(inotify_bridge: Arc<ItemInotifyBridge>, mount_take_down: Arc<MountTakeDown>) -> Self {
        Self { inotify_bridge, mount_take_down }
    }

    /// From now on what a job of `store` changes of the emblems is announced
    /// (`TreeStore::watch_emblem_changes`), until the mount is gone: the store holds nothing of
    /// it, and a mount built later gives its own.
    pub(super) fn watch(self: &Arc<Self>, store: &Store) -> Result<(), TreeError> {
        let announcer = Arc::downgrade(self);
        let watcher = move |changes: EmblemChanges| {
            let Some(announcer) = announcer.upgrade() else { return };
            match changes {
                EmblemChanges::Items(items) => announcer.announce_items(items),
                EmblemChanges::WholeFolder => announcer.announce(LocalItemId::ROOT),
            }
        };
        store.call_blocking(move |tree| tree.watch_emblem_changes(Box::new(watcher)))
    }

    /// The emblem of each of `items` may have changed: a file, or a directory with all that is
    /// shown in it. The root among them is passed over.
    pub(crate) fn announce_items(&self, items: impl IntoIterator<Item = LocalItemId>) {
        items.into_iter().filter(|item| *item != LocalItemId::ROOT).for_each(|item| self.announce(item));
    }

    /// Queues the touch of `item`, a change of its own to the bridge: none is held up by
    /// another's. Not once a take-down was asked: the folder is on its way down.
    fn announce(&self, item: LocalItemId) {
        if !self.mount_take_down.is_asked() {
            self.inotify_bridge.announce(vec![ItemAnnouncement::MarksChanged { item }]);
        }
    }
}

#[cfg(test)]
mod tests;
