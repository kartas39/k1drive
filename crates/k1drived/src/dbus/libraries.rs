//! `io.github.kartas39.K1Drive.Libraries` (`dbus/io.github.kartas39.K1Drive.Libraries.xml`): the
//! SharePoint document libraries the person of one account reaches, on the account's object. Finding
//! them is the account's (`account::sharepoint_sites`), once it has the consent to
//! (`Account.LibrariesConsent`); adding one, as an account, the manager's
//! (`daemon::manager::libraries`).

use std::path::Path;
use std::sync::Arc;

use zbus::{interface, Connection, OwnedObjectPath};

use k1drive_dbus::rows::{SharePointLibrary, SharePointSite};
use k1drive_onedrive::drive::sharepoint::{Found, Site};

use crate::daemon::manager::{Account, AccountManager};
use crate::dbus::fault::{Fault, Result};

pub(crate) struct Libraries {
    manager: Arc<AccountManager>,
    account: Arc<Account>,
}

/// The sites found, as the bus carries them.
fn site_rows(found: Found<Site>) -> (Vec<SharePointSite>, bool) {
    let rows = found.entries.into_iter().map(|site| SharePointSite { id: site.id, name: site.name, web_url: site.web_url });
    (rows.collect(), found.is_cut)
}

#[interface(name = "io.github.kartas39.K1Drive.Libraries")]
impl Libraries {
    #[zbus(out_args("sites", "is_cut"))]
    async fn followed_sites(&self) -> Result<(Vec<SharePointSite>, bool)> {
        Ok(site_rows(self.account.account.followed_sites().await?))
    }

    #[zbus(out_args("sites", "is_cut"))]
    async fn search_sites(&self, text: &str) -> Result<(Vec<SharePointSite>, bool)> {
        Ok(site_rows(self.account.account.search_sites(text).await?))
    }

    #[zbus(out_args("libraries", "is_cut"))]
    async fn site_libraries(&self, site: &str) -> Result<(Vec<SharePointLibrary>, bool)> {
        let found = self.account.account.site_libraries(site).await?;
        let rows = found.entries.into_iter().map(|library| SharePointLibrary { name: library.name, web_url: library.web_url });
        Ok((rows.collect(), found.is_cut))
    }

    #[zbus(out_args("account"))]
    async fn add(&self, address: &str, folder: &str, #[zbus(connection)] connection: &Connection) -> std::result::Result<OwnedObjectPath, Fault> {
        Ok(self.manager.add_library(&self.account.path.as_ref(), address, Path::new(folder), connection).await?)
    }
}

/// Serves `Libraries` of `account`, for which `manager` adds libraries, on the account's object.
pub(crate) async fn export(connection: &Connection, manager: &Arc<AccountManager>, account: &Arc<Account>) -> zbus::Result<()> {
    connection.object_server().at(&account.path, Libraries { manager: Arc::clone(manager), account: Arc::clone(account) }).await?;
    Ok(())
}
