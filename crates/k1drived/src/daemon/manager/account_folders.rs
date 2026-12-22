//! All the folders of one account as its sign-in asks them at a switch between the modes
//! ([`AccountFolders`]): its own and its document libraries', for they share its mode and the one
//! token that can write. What is unsent in any of them holds a switch back, and the token goes
//! when none of them has a request in flight.
//!
//! **State owned:** none: the account's own folder, and its list of libraries, which
//! `super::libraries` writes.
//!
//! **Tested without the rest:**
// test: an_account_waits_for_every_folder_it_has

use std::sync::Arc;

use async_trait::async_trait;
use futures_util::future::join_all;
use tokio::sync::watch;

use super::libraries::Library;
use crate::account::{AccountFolder, HeldUnsentChanges};
use crate::account_folder::folder_lifecycle::FolderLifecycle;
use crate::account_folder::SyncService;

pub(super) struct AccountFolders {
    own: Arc<SyncService>,
    libraries: watch::Receiver<Vec<Arc<Library>>>,
}

impl AccountFolders {
    pub(super) fn new(own: Arc<SyncService>, libraries: watch::Receiver<Vec<Arc<Library>>>) -> Self {
        Self { own, libraries }
    }

    /// The account's own folder, then its libraries', as they are now.
    fn list(&self) -> Vec<Arc<FolderLifecycle>> {
        let libraries = self.libraries.borrow().iter().map(|library| Arc::clone(library.sync.folder_lifecycle())).collect::<Vec<_>>();
        std::iter::once(Arc::clone(self.own.folder_lifecycle())).chain(libraries).collect()
    }
}

#[async_trait]
impl AccountFolder for AccountFolders {
    async fn count_unsent_to_send(&self) -> u64 {
        count_unsent(&self.list()).await
    }

    async fn is_coming_up(&self) -> bool {
        is_any_coming_up(&self.list()).await
    }

    async fn hold_unsent_changes(&self) -> HeldUnsentChanges {
        hold_all(&self.list()).await
    }

    fn has_request_in_flight(&self) -> bool {
        self.list().iter().any(|folder| folder.has_request_in_flight())
    }

    /// The account's quota is its own drive's: a library has another.
    fn quota_read(&self, quota: &k1drive_cloud::Quota) {
        self.own.folder_lifecycle().quota_read(quota);
    }
}

async fn count_unsent<F: AccountFolder>(folders: &[Arc<F>]) -> u64 {
    join_all(folders.iter().map(|folder| folder.count_unsent_to_send())).await.into_iter().sum()
}

async fn is_any_coming_up<F: AccountFolder>(folders: &[Arc<F>]) -> bool {
    join_all(folders.iter().map(|folder| folder.is_coming_up())).await.contains(&true)
}

/// Every folder at once: each may wait a while for a request of its own, and until it is told it
/// goes on sending.
async fn hold_all<F: AccountFolder>(folders: &[Arc<F>]) -> HeldUnsentChanges {
    let held = join_all(folders.iter().map(|folder| folder.hold_unsent_changes())).await;
    HeldUnsentChanges { unsent: held.iter().map(|one| one.unsent).sum(), is_request_in_flight: held.iter().any(|one| one.is_request_in_flight) }
}

#[cfg(test)]
mod tests;
