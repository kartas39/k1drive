//! Where the secrets are kept, and the switch to the other store (`Accounts.SetSecretStore`,
//! `docs/design/accounts.md` §9). Nothing moves from one store to the other: the secrets of
//! this configuration are deleted from the store left, every account is signed out, and the
//! manual proxy's password is asked for again.

use std::collections::BTreeSet;
use std::sync::Arc;

use super::manual_proxy::password_slot;
use super::unowned_tokens::STORE_ANSWER;
use super::{AccountManager, ManagerError, ProxyConfiguration};
use crate::account::secret::{SecretError, SecretId, SecretStore};
use crate::config::{AccountId, SecretStoreKind};

/// What a switch of the secret store did; its sentence is `Accounts.SetSecretStore`'s reply
/// and the journal's (`crate::sentences`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretStoreSwitch {
    /// The store the secrets were kept in.
    pub left: SecretStoreKind,
    /// The store they are kept in from now on; the same as `left` when nothing changed.
    pub kind: SecretStoreKind,
    /// How many accounts were signed out: each signs in again.
    pub signed_out: usize,
    /// The user name of the manual proxy's login, whose password is given again.
    pub proxy_user: Option<String>,
    /// Why the store left still holds secrets: it did not delete them all.
    pub left_behind: Option<String>,
}

impl AccountManager {
    /// Where the secrets are kept now (`Accounts.SecretStore`).
    pub fn secret_store_kind(&self) -> SecretStoreKind {
        self.config.secret_store()
    }

    /// The store `config.toml` names now.
    pub(super) fn secret_store(&self) -> Arc<dyn SecretStore> {
        self.config.secret_store().open(&self.options.secret_stores)
    }

    /// `Accounts.SetSecretStore`: `secret-service` or `files`; refused `InvalidArgs`
    /// otherwise. The same store changes nothing. Another, in this order, under `changing`:
    ///
    /// 1. written to `config.toml`: every secret goes to the new store from now on;
    /// 2. every account signed out, its token deleted from the new store, where it has none
    ///    unless an earlier switch left one there; a token being refreshed meanwhile is
    ///    stored first, and goes with it;
    /// 3. the manual proxy gone through without its password, as at a start before the
    ///    password is taken;
    /// 4. the secrets of this configuration deleted from the store left
    ///    ([`delete_secrets`](Self::delete_secrets)); what is not deleted, the reply says.
    pub(crate) async fn set_secret_store(&self, asked: &str) -> Result<SecretStoreSwitch, ManagerError> {
        let kind = SecretStoreKind::parse(asked)
            .ok_or_else(|| ManagerError::InvalidArgs(format!("{asked:?} is neither secret-service nor files")))?;
        let _changing = self.changing.lock().await;
        let left = self.config.secret_store();
        let mut switch = SecretStoreSwitch { left, kind, signed_out: 0, proxy_user: None, left_behind: None };
        if kind == left {
            return Ok(switch);
        }
        self.config.set_secret_store(kind)?;
        for account in self.accounts() {
            match account.account.sign_out().await {
                Ok(()) => switch.signed_out += 1,
                Err(e) => tracing::warn!("cannot sign the account {} out after the switch of the secret store: {e}", account.id),
            }
        }
        let snapshot = self.config.snapshot();
        let manual = snapshot.kept_manual_proxy();
        switch.proxy_user = manual.as_ref().and_then(|server| server.login.as_ref()).map(|login| login.user().to_owned());
        let proxy_password = manual.as_ref().and_then(password_slot);
        self.apply_proxy_configuration(ProxyConfiguration { setting: snapshot.proxy(), manual });
        let store = left.open(&self.options.secret_stores);
        switch.left_behind = self.delete_secrets(store.as_ref(), proxy_password).await.err();
        if switch.left_behind.is_some() {
            tracing::warn!("{switch}");
        } else {
            tracing::info!("{switch}");
        }
        Ok(switch)
    }

    /// Deletes from `store` the secrets this configuration keeps: the token of every account it
    /// runs or keeps a directory of, and `proxy_password`. They are deleted by name, never
    /// searched for: another configuration's daemon may keep its own in the same Secret
    /// Service. No unlock is asked and no prompt shown, and each delete waits at most
    /// [`STORE_ANSWER`]; the first not deleted ends it, and is why the rest stay.
    async fn delete_secrets(&self, store: &dyn SecretStore, proxy_password: Option<SecretId>) -> Result<(), String> {
        let mut accounts: BTreeSet<AccountId> = self.paths.account_directories().into_iter().collect();
        accounts.extend(self.accounts().iter().map(|account| account.id.clone()));
        for secret in accounts.into_iter().map(SecretId::AccountToken).chain(proxy_password) {
            match tokio::time::timeout(STORE_ANSWER, store.delete_while_open(&secret)).await {
                Ok(Ok(())) => {}
                Ok(Err(SecretError::Unavailable(_))) => return Err("no Secret Service answers on the session bus".to_owned()),
                Ok(Err(e)) => return Err(e.to_string()),
                Err(_) => return Err(format!("it did not answer in {} s", STORE_ANSWER.as_secs())),
            }
        }
        Ok(())
    }
}
