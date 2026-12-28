//! A SharePoint document library made an account of its own (#70), beside the account whose person
//! reaches it: with a refresh token of its own, that the other's gives, and with the library as its
//! drive. From then on it is an account as any other.
//!
//! **State owned:** none.
//!
//! **Tested without the rest:** in `tests/libraries.rs`, over the bus.

use std::path::Path;

use zbus::{Connection, ObjectPath, OwnedObjectPath};

use super::{AccountManager, ManagerError};
use crate::account::{attempt, NewAccountAccess, NewAccountRegistration, NewLibrary, Refused};
use crate::cloud_service::ForService;
use crate::config::{LibraryConfig, Mode};

impl AccountManager {
    /// `Libraries.Add`: the library that `address`, as the browser shows it, is in, added as an
    /// account that signs in as the one at `account` does, in the mode that one runs in, with the
    /// folder `folder`, as `Folder.Register` takes one. One step for the caller: a library whose
    /// folder is refused is not added, and the refusal is the folder's own.
    pub(crate) async fn add_library(&self, account: &ObjectPath<'_>, address: &str, folder: &Path, connection: &Connection) -> Result<OwnedObjectPath, ManagerError> {
        let beside = self.account(account).ok_or_else(|| ManagerError::NoAccount(account.to_string()))?.account.clone();
        // Asked before the lock: SharePoint may take its time.
        let Some((site, found)) = beside.library_at(address).await? else {
            return Err(ManagerError::InvalidArgs(format!("{address:?} is in no SharePoint library this account reaches")));
        };
        let service = beside.service();
        let failed = |why: String| ManagerError::Failed(why);
        let tokens = beside.tokens().sign_in_for_another().await.map_err(|e| failed(e.to_string()))?;
        let mode = beside.mode();
        let scopes = crate::cloud_service::access_scopes(service, true);
        let Some(scope) = scopes.for_sign_in(mode == Mode::ReadWrite, tokens.scope.as_deref().unwrap_or_default()) else {
            return Err(failed("K1Drive may not reach this account's SharePoint libraries yet: allow access to them first".into()));
        };
        let signed_in = attempt::confirm(tokens, service, true, &self.options.endpoints, &self.http)
            .await
            .map_err(|failure| failed(failure.said(service).to_string()))?;
        let new = NewAccountRegistration {
            service,
            registration: beside.state().get().registration,
            client_secret: None,
            library: Some(NewLibrary { drive: found.drive, config: LibraryConfig { name: found.name, site: site.name, web_url: found.web_url } }),
        };
        let _changing = self.changing.lock().await;
        let library = self.make_signed_in(connection, &signed_in, NewAccountAccess { scope, mode }, &new, &[]).await.map_err(|refused| match refused {
            Refused::AlreadyConnected { label, .. } => failed(format!("this library is already added as '{label}'")),
            refused => failed(refused.said(service).to_string()),
        })?;
        if let Err(refused) = library.sync.folder_lifecycle().register_root(folder).await {
            if let Err(e) = self.remove_held(&library.path.as_ref(), connection).await {
                tracing::warn!("the library {} was added without a folder, and cannot be removed again: {e}", library.id);
            }
            return Err(refused.into());
        }
        tracing::info!("added a SharePoint library as the account {:?} ({})", library.account.state().get().label, library.id);
        Ok(library.path.clone())
    }
}
