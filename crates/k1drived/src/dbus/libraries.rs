//! `io.github.kartas39.K1Drive.Libraries` (`dbus/io.github.kartas39.K1Drive.Libraries.xml`): the
//! SharePoint document libraries of one account, on the account's object. Finding them is the
//! account's (`account::sharepoint_sites`), once it has the consent to reach all files
//! (`Account.AllFilesConsent`); adding and removing them the manager's
//! (`daemon::manager::libraries`).

use std::path::Path;
use std::sync::Arc;

use tokio::task::JoinHandle;
use zbus::object_server::SignalEmitter;
use zbus::{interface, Connection, ObjectPath, OwnedObjectPath};

use k1drive_dbus::rows::{SharePointLibrary, SharePointSite};
use k1drive_onedrive::drive::sharepoint::{Found, Site};

use crate::daemon::manager::{Account, AccountManager};
use crate::dbus::fault::{Fault, Result};
use crate::dbus::properties::PropertiesChangedSender;

pub(crate) struct Libraries {
    manager: Arc<AccountManager>,
    account: Arc<Account>,
    /// Its properties as last sent: the watcher ([`export`]) and the calls send through it alike.
    sent: Arc<PropertiesChangedSender<LibrariesSnapshot>>,
}

impl Libraries {
    /// Sends what of its properties a call changed, before the call answers.
    async fn send_changed(&self) {
        self.sent.send_changed(|| LibrariesSnapshot::of(&self.account)).await;
    }
}

/// What `Libraries`' properties are read from.
pub(crate) struct LibrariesSnapshot {
    list: Vec<OwnedObjectPath>,
}

impl LibrariesSnapshot {
    fn of(account: &Account) -> Self {
        Self { list: account.library_paths() }
    }
}

const LIBRARIES: &str = k1drive_dbus::LIBRARIES_INTERFACE_NAME;

crate::dbus::properties::properties! {
    /// What `Libraries` emits of itself, read as its getters read it.
    PROPERTIES<LibrariesSnapshot>:
    LIST: Vec<OwnedObjectPath> = LIBRARIES, "List", |s| s.list.clone();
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

    #[zbus(out_args("library"))]
    async fn add(&self, address: &str, folder: &str, #[zbus(connection)] connection: &Connection) -> std::result::Result<OwnedObjectPath, Fault> {
        let added = self.manager.add_library(&self.account.path.as_ref(), address, Path::new(folder), connection).await;
        self.send_changed().await;
        Ok(added?)
    }

    async fn remove(&self, library: ObjectPath<'_>, #[zbus(connection)] connection: &Connection) -> std::result::Result<(), Fault> {
        let removed = self.manager.remove_library(&self.account.path.as_ref(), &library, connection).await;
        self.send_changed().await;
        Ok(removed?)
    }

    #[zbus(property)]
    async fn list(&self) -> Vec<OwnedObjectPath> {
        LIST.read_from(&LibrariesSnapshot::of(&self.account))
    }
}

/// Serves `Libraries` of `account`, whose libraries `manager` adds and removes, on the account's
/// object, and sends what of its properties changes; the task that sends, to stop when the
/// account goes.
pub(crate) async fn export(connection: &Connection, manager: &Arc<AccountManager>, account: &Arc<Account>) -> zbus::Result<JoinHandle<()>> {
    // Followed from before the interface is on the bus, so that no change is missed.
    let mut list = account.libraries.subscribe();
    let emitter = SignalEmitter::new(connection, account.path.clone())?.into_owned();
    let sent = Arc::new(PropertiesChangedSender::new(PROPERTIES, LibrariesSnapshot::of(account), emitter));
    let served = Libraries { manager: Arc::clone(manager), account: Arc::clone(account), sent: Arc::clone(&sent) };
    connection.object_server().at(&account.path, served).await?;
    // Weak: a daemon that stops is not kept for it.
    let followed = Arc::downgrade(account);
    Ok(crate::task_start::task(async move {
        loop {
            let (Ok(()), Some(account)) = (list.changed().await, followed.upgrade()) else { return };
            sent.send_changed(|| LibrariesSnapshot::of(&account)).await;
        }
    }))
}
