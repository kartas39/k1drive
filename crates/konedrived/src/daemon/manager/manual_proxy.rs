//! The proxy every connection goes through, as the manager changes it
//! (`docs/design/accounts.md` §12): the choice (`Accounts.SetProxy`), the manual proxy kept
//! (`Accounts.SetManualProxy`), and its password, which the wallet keeps
//! ([`Slot::ProxyPassword`]) and nothing else: not `config.toml`, the bus, the journal or a
//! refusal's text.
//!
//! **State owned:** none of its own. The manual proxy kept is the manager's `manual_proxy`,
//! and the choice its resolver's; both change here alone, under the manager's `changing`.
//!
//! **Order of a change of the manual proxy:** a new password goes into the wallet first, then
//! `config.toml` takes the address and the user name, and only then the password of an
//! earlier proxy or user is deleted and the connections take the new proxy. A change that
//! fails part of the way leaves `config.toml`, the wallet and what connections go through as
//! they were: a new password for the same proxy and user has the one it replaced put back.

use konedrive_proxy::proxy_setting::{ProxyLogin, ProxyServer, ProxySetting};

use super::{AccountManager, ManagerError};
use crate::account::secret::{SecretError, Slot};

/// The wallet item's label.
const PASSWORD_LABEL: &str = "KOneDrive: the proxy's password";

/// Where the password of `server`'s login is kept; none for a proxy that asks for no login.
fn password_slot(server: &ProxyServer) -> Option<Slot> {
    let login = server.login.as_ref()?;
    Some(Slot::ProxyPassword { address: server.address.to_string(), user: login.user().to_owned() })
}

impl AccountManager {
    /// `Accounts.ProxyAddress` and `ProxyUserName`: the manual proxy kept, gone through or
    /// not.
    pub fn manual_proxy(&self) -> Option<ProxyServer> {
        self.manual_proxy.borrow().clone()
    }

    /// `Accounts.SetProxy`: `system`, `none`, or `manual` for the manual proxy kept; refused
    /// `InvalidArgs` with the reason otherwise ([`ProxySetting::parse`]). Written to
    /// `config.toml`, then taken by the next request of every account at once, and by its
    /// notification socket. `none` forgets the manual proxy's login, its user name and its
    /// password, and keeps its address; `system` keeps both.
    pub(crate) async fn set_proxy(&self, asked: &str) -> Result<(), ManagerError> {
        let _changing = self.changing.lock().await;
        let setting = ProxySetting::parse(asked, self.manual_proxy().as_ref()).map_err(|refusal| ManagerError::InvalidArgs(refusal.to_string()))?;
        self.config.set_proxy(&setting)?;
        if setting == ProxySetting::NoProxy {
            self.forget_manual_login().await;
        }
        self.http.resolver().set_setting(setting);
        Ok(())
    }

    /// The manual proxy kept, from now on with no login: its password deleted from the wallet,
    /// once `config.toml` no longer names its user. One the wallet cannot delete stays there,
    /// with a warning.
    async fn forget_manual_login(&self) {
        let Some(kept) = self.manual_proxy().filter(|kept| kept.login.is_some()) else { return };
        if let Some(slot) = password_slot(&kept) {
            if let Err(e) = self.options.wallet.delete(&slot).await {
                tracing::warn!("the password of the proxy no longer used stays in the wallet: {e}");
            }
        }
        self.manual_proxy.send_replace(Some(ProxyServer { login: None, ..kept }));
    }

    /// `Accounts.SetManualProxy`: the manual proxy from now on, at `address`, logged in as
    /// `user` with `password` (no login with no user name; a password left out is the one kept
    /// for the same address and user name), and gone through; refused `InvalidArgs` with the
    /// reason otherwise ([`ProxyServer::parse`]), and `Failed` when the wallet or
    /// `config.toml` cannot take it.
    pub(crate) async fn set_manual_proxy(&self, address: &str, user: &str, password: &str) -> Result<(), ManagerError> {
        let _changing = self.changing.lock().await;
        let kept = self.manual_proxy();
        let server = ProxyServer::parse(address, user, password, kept.as_ref()).map_err(|refusal| ManagerError::InvalidArgs(refusal.to_string()))?;
        let (slot, kept_slot) = (password_slot(&server), kept.as_ref().and_then(password_slot));
        let wallet = &self.options.wallet;
        let cannot_keep = |e: SecretError| ManagerError::Failed(format!("cannot keep the proxy's password in the wallet: {e}"));
        // A password given is a new one: kept before anything names it. One that takes the
        // slot of the login kept takes its password's place: that one is read first, to be
        // put back if `config.toml` cannot take the change. One left out is in its slot
        // already.
        let mut replaced = None;
        if let (Some(slot), Some(login), false) = (&slot, &server.login, password.is_empty()) {
            if Some(slot) == kept_slot.as_ref() {
                replaced = Some(wallet.load(slot).await.map_err(cannot_keep)?);
            }
            wallet.store(slot, PASSWORD_LABEL, login.password()).await.map_err(cannot_keep)?;
        }
        let setting = ProxySetting::Manual(server.clone());
        if let Err(e) = self.config.set_proxy(&setting) {
            // The slot as it was: the password it held put back, or one of its own gone again.
            let undone = match (&slot, replaced) {
                (Some(slot), Some(Some(before))) => wallet.store(slot, PASSWORD_LABEL, &before).await,
                (Some(slot), Some(None)) => wallet.delete(slot).await,
                (Some(slot), None) if Some(slot) != kept_slot.as_ref() => wallet.delete(slot).await,
                _ => Ok(()),
            };
            if let Err(e) = undone {
                tracing::warn!("the proxy's password not taken stays in the wallet: {e}");
            }
            return Err(e.into());
        }
        if let Some(kept_slot) = kept_slot.filter(|kept_slot| Some(kept_slot) != slot.as_ref()) {
            if let Err(e) = wallet.delete(&kept_slot).await {
                tracing::warn!("the password of the proxy kept before stays in the wallet: {e}");
            }
        }
        self.manual_proxy.send_replace(Some(server));
        self.http.resolver().set_setting(setting);
        Ok(())
    }

    /// Takes the manual proxy's password from the wallet: run once at the start, beside the
    /// rest, so that a wallet that asks to be unlocked holds nothing up. Until it comes, the
    /// proxy is gone through without one. A change of the manual proxy meanwhile wins.
    pub async fn take_proxy_password(&self) {
        let Some(waiting) = self.manual_proxy().filter(|kept| kept.login.as_ref().is_some_and(|login| !login.has_password())) else { return };
        let Some(slot) = password_slot(&waiting) else { return };
        let password = match self.options.wallet.load(&slot).await {
            Ok(Some(password)) if !password.is_empty() => password,
            Ok(_) => {
                tracing::warn!("the wallet keeps no password for the proxy {waiting}: connections go through it without one");
                return;
            }
            Err(e) => {
                tracing::warn!("cannot read the proxy's password from the wallet: {e}; connections go through {waiting} without one");
                return;
            }
        };
        let _changing = self.changing.lock().await;
        if self.manual_proxy().as_ref() != Some(&waiting) {
            return;
        }
        let user = waiting.user().to_owned();
        let server = ProxyServer { login: Some(ProxyLogin::new(&user, &password)), ..waiting.clone() };
        self.manual_proxy.send_replace(Some(server.clone()));
        if self.http.resolver().setting() == ProxySetting::Manual(waiting) {
            self.http.resolver().set_setting(ProxySetting::Manual(server));
        }
    }
}
