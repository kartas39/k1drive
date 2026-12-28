//! The accounts of one daemon as they see each other ([`Siblings`]): the identity guard compares
//! a sign-in's drive with every other account's, and the drives of one sign-in (#70) go together.
//!
//! Each drive has an entry, a refresh token and a mode of its own. Those that sign in as the same
//! person with the same app registration are one sign-in, *neighbours*
//! (`Config::find_neighbours`): after a sign-in of one, each that is signed out gets a sign-in of
//! its own from it, with no browser, and each that is signed in asks for a fresh token
//! ([`AccountService::share_sign_in`]); a sign-out signs them all
//! out ([`AccountService::sign_out_everywhere`]); and they share one transfer pool and one
//! reachability ([`Siblings::find_connection_beside`]).
//!
//! **State owned:** the list of the accounts, held weakly, and the lock that lets one sign-in be
//! given or ended at a time.
//!
//! **Tested without the rest:** in `tests/neighbours.rs`, over a fake Microsoft; which accounts are
//! one sign-in, pure, in `config`'s tests; and:
// test: the_drives_of_one_sign_in_share_a_transfer_pool

use super::*;

/// The accounts of one daemon, as they see each other.
#[derive(Default)]
pub struct Siblings {
    accounts: std::sync::Mutex<Vec<Weak<AccountService>>>,
    /// Held while a sign-in is given to its other drives and while they are all signed out: a
    /// drive signed out is not signed in again by one whose turn has not come.
    sharing: Mutex<()>,
}

impl Siblings {
    /// Every one of them the guard cannot tell apart from a drive, by id
    /// ([`sign_in::settle`]): for a sign-in that belongs to none of them (`Accounts.SignIn`).
    pub async fn settle(&self) -> Vec<AccountId> {
        let all = crate::panic::lock(&self.accounts).iter().filter_map(Weak::upgrade).collect();
        sign_in::settle(all).await
    }

    /// `account` is one of them from now on.
    pub fn add(self: &Arc<Self>, account: &Arc<AccountService>) {
        crate::panic::lock(&self.accounts).push(Arc::downgrade(account));
        *crate::panic::lock(&account.siblings) = Some(Arc::clone(self));
    }

    /// Account `id` is not one of them any more.
    pub fn remove(&self, id: &AccountId) {
        crate::panic::lock(&self.accounts).retain(|a| a.upgrade().is_some_and(|a| a.id != *id));
    }

    pub(super) fn others(&self, id: &AccountId) -> Vec<Arc<AccountService>> {
        crate::panic::lock(&self.accounts).iter().filter_map(Weak::upgrade).filter(|a| a.id != *id).collect()
    }

    /// Those of them that `config` says are of the sign-in account `id` is of.
    fn neighbours(&self, config: &Config, id: &AccountId) -> Vec<Arc<AccountService>> {
        let neighbours = config.find_neighbours(id);
        self.others(id).into_iter().filter(|other| neighbours.iter().any(|a| a.id == other.id)).collect()
    }

    /// The connection of an account of the sign-in that `config` says account `id` is of, for `id`
    /// to be made on its pool and reachability; `None` where it is the first of its sign-in.
    pub(crate) fn find_connection_beside(&self, config: &Config, id: &AccountId) -> Option<DriveConnection> {
        self.neighbours(config, id).first().map(|neighbour| neighbour.connection())
    }
}

impl AccountService {
    /// After a sign-in of this account, whichever way: its neighbours signed in with it, and what
    /// it allowed taken by those that are ([`sign_neighbours_in`](Self::sign_neighbours_in)), in a
    /// task of their own.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub(crate) fn share_sign_in(&self) {
        let Some(this) = self.me.upgrade() else { return };
        crate::task_start::task(async move { this.sign_neighbours_in().await });
    }

    /// Each neighbour that is signed out is signed in as well,
    /// with a refresh token of its own that Microsoft gives for this account's. One that cannot
    /// be stays signed out, and the log says why; the person can sign in to it as to any. One that
    /// is signed in asks for a fresh token ([`renew_token`](Self::renew_token)).
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    async fn sign_neighbours_in(&self) {
        let Some(siblings) = self.siblings() else { return };
        let mut signed_in = Vec::new();
        {
            let _sharing = siblings.sharing.lock().await;
            for neighbour in siblings.neighbours(&self.config.snapshot(), &self.id) {
                match neighbour.state.get().state {
                    SignInState::SignedOut => {}
                    SignInState::SignedIn => {
                        neighbour.renew_token().await;
                        continue;
                    }
                    SignInState::SigningIn | SignInState::WaitingForSecretService => continue,
                }
                match self.give_sign_in(&neighbour).await {
                    Ok(true) => signed_in.push(neighbour),
                    Ok(false) => {}
                    Err(e) => tracing::warn!("cannot sign the account {:?} in with this one: {e}", neighbour.id),
                }
            }
        }
        for neighbour in signed_in {
            neighbour.refresh_account_info().await;
        }
    }

    /// A fresh token in place of the one kept: Microsoft answers with all the person ever allowed,
    /// so what they just allowed in a neighbour counts here now, not once the token kept runs out.
    /// What it was granted is taken as after any refresh (`note_granted`), which shares nothing
    /// further. With no answer the next request that needs a token asks again.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    async fn renew_token(&self) {
        // A refresh under way may have been asked before: it is waited for, and its token dropped.
        drop(self.tokens.forget_cached().await);
        if let Err(e) = self.tokens.access_token().await {
            tracing::warn!("the account {:?} got no fresh token after a sign-in of its neighbour: {e}", self.id);
        }
    }

    /// Signs `neighbour` in with a sign-in this account's refresh token gives; `false` when either
    /// is no longer what it was by then: this one signed in, that one signed out and its neighbour.
    /// The sign-in is taken as one of its own is: only for the drive it is of, or a library's person.
    async fn give_sign_in(&self, neighbour: &AccountService) -> Result<bool, String> {
        let said = |refused: Refused| refused.said(self.drive_kind()).to_string();
        let tokens = self.tokens.sign_in_for_another().await.map_err(|e| e.to_string())?;
        // What the person allowed may be of no use to that drive: a library needs more than their own does.
        let read_write = neighbour.configured_mode() == Mode::ReadWrite;
        let Some(asked) = neighbour.scopes().for_sign_in(read_write, tokens.scope.as_deref().unwrap_or_default()) else {
            return Err("access to it was not allowed".into());
        };
        let signed_in = attempt::confirm(tokens, self.service, neighbour.library.is_some(), &self.endpoints, &self.http).await.map_err(|failure| said(Refused::Failed(failure)))?;
        let _session = neighbour.session.lock().await;
        let is_still = self.state.get().state == SignInState::SignedIn
            && neighbour.state.get().state == SignInState::SignedOut
            && !neighbour.is_retired()
            && self.config.snapshot().find_neighbours(&self.id).iter().any(|a| a.id == neighbour.id);
        if !is_still {
            return Ok(false);
        }
        neighbour.claim(&signed_in.identity, &[]).map_err(said)?;
        neighbour.keep_sign_in(&signed_in, asked).await.map_err(said)?;
        tracing::info!("the account {:?} is signed in again, with the sign-in of {:?}", neighbour.id, self.id);
        Ok(true)
    }

    /// The tokens of a sign-in for another drive of this account's person that is to be added, with a
    /// refresh token of its own that Microsoft gives for this account's: `scope` is what they
    /// allowed. `Err` says why there are none, a signed-out account among it.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub(crate) async fn tokens_for_another(&self) -> Result<TokenResponse, String> {
        if self.state.get().state != SignInState::SignedIn || self.is_retired() {
            return Err("this account is signed out: sign in to it first".into());
        }
        self.tokens.sign_in_for_another().await.map_err(|e| e.to_string())
    }

    /// `Account.Person` as `config.toml` has it now: after each write that may record who the
    /// account signs in as.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub(super) fn tell_person(&self) {
        let person = self.config.account(&self.id).map(|mine| mine.person).unwrap_or_default();
        self.state.update(|s| s.person = person);
    }

    /// A sign-in for a SharePoint library of this account's person that is to be added, with no
    /// browser: a refresh token of its own that Microsoft gives for this account's. Whether it was
    /// allowed to find libraries its `scope` says. The person it is of is this account's, and is
    /// recorded where they were not yet, so that the library is known to be of the same sign-in.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub(crate) async fn sign_in_for_library(&self) -> Result<attempt::SignedIn, String> {
        if self.service != CloudService::OneDrive {
            return Err(SignInFailure::NoLibraries.said(self.drive_kind()).to_string());
        }
        let tokens = self.tokens_for_another().await?;
        let signed_in = attempt::confirm(tokens, self.service, true, &self.endpoints, &self.http).await.map_err(|failure| failure.said(self.drive_kind()).to_string())?;
        if let Some(person) = signed_in.identity.person.as_ref().filter(|_| self.config.account(&self.id).is_some_and(|mine| mine.person.is_empty())) {
            self.config.record_person(&self.id, person).map_err(|e| e.to_string())?;
            self.tell_person();
        }
        Ok(signed_in)
    }

    /// `Account.SignOut`: this account and its neighbours signed out, each as
    /// [`sign_out`](Self::sign_out) signs one out. A neighbour whose refresh token the secret store
    /// does not delete stays signed in, and its `LastError` says so; for this account the refusal
    /// is the answer. Refused before any while the account waits for the Secret Service.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub async fn sign_out_everywhere(&self) -> Result<(), AccountError> {
        self.refuse_while_waiting().map_err(AccountError::Failed)?;
        let Some(siblings) = self.siblings() else { return self.sign_out().await };
        let _sharing = siblings.sharing.lock().await;
        let neighbours = siblings.neighbours(&self.config.snapshot(), &self.id);
        let signed_out = self.sign_out().await;
        for neighbour in neighbours {
            if let Err(e) = neighbour.sign_out().await {
                neighbour.state.update(|s| {
                    if s.state == SignInState::SignedIn {
                        s.set_error(AccountTrouble::NotSignedOut { detail: e.to_string() });
                    }
                });
            }
        }
        signed_out
    }
}

#[cfg(test)]
mod tests;
