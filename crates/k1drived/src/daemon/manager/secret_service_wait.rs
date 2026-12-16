//! The daemon before the wallet (`docs/design/accounts.md` §9.1): at a start, the Secret
//! Service `config.toml` names may not be on the session bus yet, as KWallet before the
//! person opens it. The daemon then asks nothing of it: each account waits
//! (`SignInState::WaitingForSecretService`), its folder is brought up as at any start, and the
//! reading of the manual proxy's password and the clean-up of the secret stores wait too.
//! When the name appears, each account still waiting is restored as at a start, with no
//! restart. An account a switch to files signed out meanwhile is not waiting any more, and is
//! left as it is.
//!
//! **State owned:** the manager's `secret_store_awaited`, true from the start that found no
//! store until the store is there or a switch names another. After the start it goes from true
//! to false once, under `changing`: an account added under that lock waits, or not, as the
//! accounts loaded do.
// test: an_absent_store_holds_the_accounts_until_it_is_there
// test: a_start_on_files_waits_for_no_secret_service
// test: a_switch_to_files_while_waiting_signs_the_accounts_out_and_the_store_later_changes_nothing

use std::sync::{Arc, Weak};

use tokio::sync::watch;

use super::AccountManager;
use crate::account::secret::SecretStore;
use crate::account::state::SignInState;

impl AccountManager {
    /// At the start, before the accounts are loaded: whether the store `config.toml` names can
    /// be asked ([`SecretStore::is_there`]). When it cannot, the accounts [`load`](Self::load)
    /// loads wait for it, until
    /// [`restore_when_secret_service_is_there`](Self::restore_when_secret_service_is_there).
    pub(crate) async fn await_secret_store(&self) {
        if self.secret_store().is_there().await {
            return;
        }
        tracing::info!("the system's wallet is not running yet: the accounts wait for it, their folders up");
        self.secret_store_awaited.send_replace(true);
    }

    /// Whether the start waits for the secret store: true while it does
    /// ([`await_secret_store`](Self::await_secret_store)). The reading of the manual proxy's
    /// password and the clean-up of the stores wait for it to be false.
    pub(crate) fn secret_store_awaited(&self) -> watch::Receiver<bool> {
        self.secret_store_awaited.subscribe()
    }

    /// After [`load`](Self::load), when the start waits for the store: waits for it in a task
    /// of its own, with no bound, then restores each account still waiting
    /// ([`AccountService::startup`](crate::account::AccountService::startup)), under
    /// `changing`, never in the middle of a switch of the store. The task holds no manager
    /// while it waits: a daemon that stops meanwhile is not kept for it.
    pub(crate) fn restore_when_secret_service_is_there(self: &Arc<Self>) {
        if *self.secret_store_awaited.borrow() {
            tokio::spawn(Self::restore_after_wait(Arc::downgrade(self), self.secret_store()));
        }
    }

    async fn restore_after_wait(manager: Weak<Self>, store: Arc<dyn SecretStore>) {
        store.wait_until_there().await;
        let Some(manager) = manager.upgrade() else { return };
        let _changing = manager.changing.lock().await;
        if !*manager.secret_store_awaited.borrow() {
            return;
        }
        tracing::info!("the system's wallet is there: the accounts' sign-ins are read from it");
        for account in manager.accounts() {
            if account.account.state().get().state == SignInState::WaitingForSecretService {
                account.account.startup().await;
            }
        }
        manager.secret_store_awaited.send_replace(false);
    }
}
