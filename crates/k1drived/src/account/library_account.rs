//! A document library's folder as an account of its own ([`LibraryAccount`], #70): the folder
//! asks one [`FolderAccount`] for its sign-in, its mode, its drive and its quota, and a
//! library's answers differ from its account's in the last two.
//!
//! The sign-in is the account's, while the account has the consent to reach all files for the
//! mode it runs in (`all_files_consent`): without it no library is reached, as after a sign-out
//! and a sign-in, or a switch of mode, that the person did not allow it again. A library's folder
//! then waits, with its files as they are, until it is given again. The folder is read-only or
//! read-write as the account is, and what is unsent in it counts with what is unsent in the
//! account's own when the account is to turn read-only. Its drive is the library's, and its quota
//! is the one read of that drive.
//!
//! **State owned:** the library's snapshot, derived from the account's at each change of it
//! ([`derive()`]) by one task, which ends with the library; its quota is kept here alone.
//!
//! **Tested without the rest:**
// test: a_library_is_signed_in_while_its_account_has_the_consent_to_reach_all_files
// test: a_library_has_its_accounts_mode
// test: a_library_keeps_its_own_drive_and_quota_as_its_account_changes

use super::all_files_consent::AllFilesConsent;
use super::*;
use crate::config::LibraryConfig;

/// A library of an account, as its folder sees its account.
pub(crate) struct LibraryAccount {
    /// The account, whose sign-in and mode these are.
    account: Arc<AccountService>,
    /// The library's id, which its folder's counts are told under.
    id: AccountId,
    state: StateHandle,
    quota: Quota,
    span: tracing::Span,
    follower: tokio::task::JoinHandle<()>,
}

impl LibraryAccount {
    /// `library` of `account`, following the account from now on.
    pub(crate) fn new(account: &Arc<AccountService>, library: &LibraryConfig) -> Arc<Self> {
        let (label, drive) = (library.label(), library.drive_id.as_ref().map(|drive| drive.as_str().to_owned()).unwrap_or_default());
        let span = k1drive_logging::account_span(&label);
        // Seen before the first is derived: a change in between is followed.
        let mut changes = account.state().subscribe();
        let first = changes.borrow_and_update().clone();
        let own = AccountSnapshot { label, live_drive: drive, ..AccountSnapshot::default() };
        let state = StateHandle::new(derive(&first, &own));
        let following = state.clone();
        let follower = crate::task_start::task(async move {
            while changes.changed().await.is_ok() {
                let now = changes.borrow_and_update().clone();
                // Most changes of the account, its quota's among them, are none of the library's.
                if derive(&now, &following.get()) != following.get() {
                    following.update(|own| *own = derive(&now, own));
                }
            }
        });
        Arc::new(Self { account: Arc::clone(account), id: library.id.clone(), quota: Quota::new(state.clone(), None), state, span, follower })
    }
}

impl Drop for LibraryAccount {
    fn drop(&mut self) {
        self.follower.abort();
    }
}

impl FolderAccount for LibraryAccount {
    /// Of the account as it is now, whether the follower saw its last change or not: a switch to
    /// read-only tells the folder at once, and an older mode must not turn it back.
    fn snapshot(&self) -> AccountSnapshot {
        derive(&self.account.state().get(), &self.state.get())
    }

    fn changes(&self) -> tokio::sync::watch::Receiver<AccountSnapshot> {
        self.state.subscribe()
    }

    fn quota(&self) -> Quota {
        self.quota.clone()
    }

    fn recheck_mode(&self) {
        self.account.recheck_mode();
    }

    /// Said alone: the client asks for the library's drive by its id, so another one that
    /// answers is nothing the account's sign-in can be at fault for.
    fn drive_seen(&self, drive: &str) {
        tracing::warn!(parent: &self.span, "SharePoint answered with the drive {drive}, which is not the library's");
    }

    fn tell_unsent_count(&self, unsent: u64) {
        self.account.tell_unsent_count_of(&self.id, unsent);
    }

    fn span(&self) -> tracing::Span {
        self.span.clone()
    }
}

/// What a library's folder sees now: `account`'s sign-in, and what of `own`, the library's
/// snapshot until now, is not the account's. Pure.
fn derive(account: &AccountSnapshot, own: &AccountSnapshot) -> AccountSnapshot {
    let state = match account.state {
        SignInState::SignedIn if account.all_files_consent != AllFilesConsent::Given => SignInState::SignedOut,
        state => state,
    };
    AccountSnapshot {
        state,
        label: own.label.clone(),
        live_drive: own.live_drive.clone(),
        quota: own.quota.clone(),
        mode_note: None,
        read_only_wish: None,
        ..account.clone()
    }
}

#[cfg(test)]
mod tests;
