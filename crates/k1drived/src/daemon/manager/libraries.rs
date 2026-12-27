//! The document libraries of the accounts (#70): each a folder of its own beside its account's,
//! made as that is made, with the library's drive in place of the account's. A library is one
//! of the registry's folders, so it is brought up, held, routed to and stopped as an account's
//! own folder is; it is none of `Accounts.List`'s accounts, but its account's
//! ([`Account::libraries`]).
//!
//! **State owned:** none of its own: each account's list of its libraries is written here alone.
//!
//! **Tested without the rest:** in `tests/libraries.rs`, over the bus.

use std::path::Path;
use std::sync::{Arc, Mutex};

use k1drive_dbus::library_path;
use tokio::task::JoinHandle;
use zbus::{Connection, ObjectPath, OwnedObjectPath};

use super::{create_dir, remove_account_dir, Account, AccountManager, ManagerError};
use crate::account::folder_drive::FolderDrive;
use crate::account::library_drive::LibraryDrive;
use crate::account_folder::{AccountSection, SyncError, SyncService};
use crate::config::{AccountConfig, AccountId, ConfigTrouble, LibraryConfig, LibraryPaths};

/// One document library of an account: its folder, and the tasks that send its signals.
pub struct Library {
    pub path: OwnedObjectPath,
    /// The object of its account.
    pub(crate) account: OwnedObjectPath,
    /// As it was added: its id, its name, its site and its page, which do not change.
    pub(crate) entry: LibraryConfig,
    pub sync: Arc<SyncService>,
    paths: LibraryPaths,
    signals: Mutex<Vec<JoinHandle<()>>>,
}

impl Library {
    /// The library's folder takes the mode its account has now; a task follows it from then on.
    async fn follow_mode(&self) {
        self.sync.folder_lifecycle().follow_mode(self.sync.folder_drive().availability().mode).await;
    }
}

impl Account {
    /// The account's libraries, in the order they were added.
    pub fn libraries(&self) -> Vec<Arc<Library>> {
        self.libraries.borrow().clone()
    }

    /// `Libraries.List`.
    pub(crate) fn library_paths(&self) -> Vec<OwnedObjectPath> {
        self.libraries.borrow().iter().map(|library| library.path.clone()).collect()
    }
}

impl AccountManager {
    /// Loads the libraries of `account`, the account at `index` of `config.toml`, whose entry is
    /// `entry`, each as [`load`](Self::load) loads an account's own folder: one that repeats
    /// what another folder has is held back, and one whose id cannot name it, or names another
    /// folder, is not loaded, and `Accounts.LastError` says so.
    pub(super) async fn load_libraries(&self, account: &Account, index: usize, entry: &AccountConfig) {
        let config = self.config.snapshot();
        for (at, library) in entry.drives.iter().enumerate() {
            let held = config.library_hold(index, at);
            let taken = config.account(&library.id).is_some() || self.registry.accounts().iter().any(|folder| *folder.id() == library.id);
            if taken || library_path(&account.id, &library.id).is_none() || account.paths.library(&library.id).is_none() {
                self.config.note_trouble(ConfigTrouble::LibraryNotLoaded { label: library.label(), hold: held });
                continue;
            }
            match self.build_library(account, library) {
                Ok(library) => {
                    self.list_library(account, Arc::clone(&library));
                    // The folder starts in the mode the account does, before it is restored.
                    library.follow_mode().await;
                    if let Some(why) = &held {
                        library.sync.folder_lifecycle().hold_back(why).await;
                    }
                    library.sync.folder_lifecycle().restore().await;
                }
                Err(e) => self.config.note_trouble(ConfigTrouble::LibraryNotBuilt { label: library.label(), detail: e.to_string() }),
            }
        }
    }

    /// One library's folder, as [`build`](Self::build) makes an account's own, not yet listed
    /// and not yet on the bus. It follows its account's sign-in from now on.
    fn build_library(&self, account: &Account, entry: &LibraryConfig) -> anyhow::Result<Arc<Library>> {
        let path = library_path(&account.id, &entry.id).ok_or_else(|| anyhow::anyhow!("{:?} cannot name an object", entry.id))?;
        let paths = account.paths.library(&entry.id).ok_or_else(|| anyhow::anyhow!("{:?} is not a library's id", entry.id))?;
        create_dir(&paths.dir);
        let connection = match &entry.drive_id {
            Some(drive) => (self.options.drive)(&account.account)?.and_then(|own| own.for_library(drive.clone())),
            None => None,
        };
        let account_section = AccountSection::new(Arc::clone(&self.config), entry.id.clone(), account.account.service(), paths.folder_record.clone());
        let folder_drive = LibraryDrive::new(&account.account, entry) as Arc<dyn FolderDrive>;
        let sync = self.build_folder(folder_drive, account_section, connection, &paths.tree_db);
        let follower = {
            let changes = sync.folder_drive().changes();
            crate::task_start::task(crate::account_folder::folder_lifecycle::mode::watch_account(changes, Arc::downgrade(sync.folder_lifecycle())))
        };
        Ok(Arc::new(Library { path, account: account.path.clone(), entry: entry.clone(), sync, paths, signals: Mutex::new(vec![follower]) }))
    }

    /// Makes `library` one of `account`'s, after its others, and one of the daemon's folders.
    /// Nobody is told of it before [`announce_libraries`](Self::announce_libraries): a client reads
    /// a library's objects as soon as it is told, once, and they have to be on the bus.
    fn list_library(&self, account: &Account, library: Arc<Library>) {
        account.libraries.send_if_modified(|libraries| {
            self.registry.add(&library.sync);
            libraries.push(library);
            false
        });
    }

    /// `Libraries.List` says the libraries `account` has now.
    fn announce_libraries(&self, account: &Account) {
        account.libraries.send_modify(|_| {});
    }

    /// Takes `library` out of both lists.
    fn unlist_library(&self, account: &Account, library: &Library) {
        account.libraries.send_modify(|libraries| {
            libraries.retain(|other| other.entry.id != library.entry.id);
            self.registry.remove(&library.entry.id);
        });
        // A switch to read-only that waits for what is unsent waits for nothing of it any more.
        library.sync.folder_drive().tell_unsent_count(0);
    }

    /// Puts `library`'s objects on the bus.
    async fn export_library(&self, connection: &Connection, library: &Arc<Library>) -> zbus::Result<()> {
        let signals = self.options.bus.export_library(connection, library).await?;
        crate::panic::lock(&library.signals).extend(signals);
        Ok(())
    }

    /// Takes `library`'s objects off the bus; `partly` when not all of them may be there.
    async fn unexport_library(&self, connection: &Connection, library: &Library, partly: bool) {
        for signals in crate::panic::lock(&library.signals).drain(..) {
            signals.abort();
        }
        if let Err(e) = self.options.bus.unexport_library(connection, &library.path.as_ref(), partly).await {
            tracing::warn!("cannot take {} off the bus: {e}", library.path);
        }
    }

    /// Puts every library of `account` on the bus, at the start.
    pub(super) async fn export_libraries(&self, connection: &Connection, account: &Account) -> zbus::Result<()> {
        for library in account.libraries() {
            self.export_library(connection, &library).await?;
        }
        Ok(())
    }

    /// `Libraries.Add`: the library that `address`, as the browser shows it, is in, added to the
    /// account at `account` with the folder `folder`, as `Folder.Register` takes one. One step
    /// for the caller: a library whose folder is refused is not added, and the refusal is the
    /// folder's own.
    pub(crate) async fn add_library(&self, account: &ObjectPath<'_>, address: &str, folder: &Path, connection: &Connection) -> Result<OwnedObjectPath, ManagerError> {
        let find = || self.account(account).ok_or_else(|| ManagerError::NoAccount(account.to_string()));
        // Asked before the lock: SharePoint may take its time.
        let Some((site, found)) = find()?.account.library_at(address).await? else {
            return Err(ManagerError::InvalidArgs(format!("{address:?} is in no SharePoint library this account reaches")));
        };
        let _changing = self.changing.lock().await;
        let account = find()?;
        let entry = self.config.add_library(&account.id, |id| LibraryConfig::new(id, found.drive, found.name, site.name, found.web_url))?;
        let library = match self.build_library(&account, &entry) {
            Ok(library) => library,
            Err(e) => {
                self.forget_library_entry(&entry);
                return Err(ManagerError::Failed(e.to_string()));
            }
        };
        // Listed before it is on the bus, as an account is, and before its folder is registered:
        // no other folder may overlap it from then on.
        self.list_library(&account, Arc::clone(&library));
        library.follow_mode().await;
        let made = match self.export_library(connection, &library).await {
            Ok(()) => {
                self.announce_libraries(&account);
                library.sync.folder_lifecycle().register_root(folder).await.map_err(ManagerError::from)
            }
            Err(e) => Err(ManagerError::Failed(format!("cannot put the library on the bus: {e}"))),
        };
        if let Err(refused) = made {
            if let Err(e) = library.sync.folder_lifecycle().retire().await {
                tracing::warn!("cannot forget the folder of the library {:?}, which could not be added: {e}", entry.label());
            }
            self.unexport_library(connection, &library, true).await;
            self.unlist_library(&account, &library);
            self.forget_library_entry(&entry);
            remove_account_dir(&library.paths.dir);
            return Err(refused);
        }
        tracing::info!("added the library {:?} ({}) to the account {:?}", entry.label(), entry.id, account.id);
        Ok(library.path.clone())
    }

    /// Takes a library that could not be added out of `config.toml` again.
    fn forget_library_entry(&self, entry: &LibraryConfig) {
        if let Err(e) = self.config.remove_library(&entry.id) {
            tracing::warn!("cannot take the library {:?} out of config.toml again: {e}", entry.label());
        }
    }

    /// `Libraries.Remove`: the library's folder forgotten as `Folder.Unregister` forgets it,
    /// then the library taken out of `config.toml`, off the bus, and its directory deleted. The
    /// folder's files are kept. One that cannot be taken out of `config.toml` stays a library,
    /// with no folder, and can be removed again.
    pub(crate) async fn remove_library(&self, account: &ObjectPath<'_>, library: &ObjectPath<'_>, connection: &Connection) -> Result<(), ManagerError> {
        let _changing = self.changing.lock().await;
        let account = self.account(account).ok_or_else(|| ManagerError::NoAccount(account.to_string()))?;
        let Some(library) = account.libraries().into_iter().find(|other| other.path.as_str() == library.as_str()) else {
            return Err(ManagerError::InvalidArgs(format!("{library} is no library of this account")));
        };
        library.sync.folder_lifecycle().retire().await?;
        if let Err(e) = self.config.remove_library(&library.entry.id) {
            library.sync.folder_lifecycle().unretire().await;
            return Err(ManagerError::Failed(format!("the library {:?} is not removed, and its folder is no longer registered: {e}. Remove it again", library.entry.label())));
        }
        remove_account_dir(&library.paths.dir);
        self.unexport_library(connection, &library, false).await;
        self.unlist_library(&account, &library);
        tracing::info!("removed the library {:?} ({})", library.entry.label(), library.entry.id);
        Ok(())
    }

    /// The folders of `account`'s libraries forgotten, before `Accounts.Remove` forgets its own;
    /// the folders there were. The first that cannot be leaves the ones before it without a
    /// folder, which the failure says, and every library a library.
    pub(super) async fn retire_libraries(&self, account: &Account) -> Result<Vec<std::path::PathBuf>, (Vec<std::path::PathBuf>, SyncError)> {
        let mut forgotten = Vec::new();
        for library in account.libraries() {
            match library.sync.folder_lifecycle().retire().await {
                Ok(folder) => forgotten.extend(folder),
                Err(e) => {
                    self.unretire_libraries(account).await;
                    return Err((forgotten, e));
                }
            }
        }
        Ok(forgotten)
    }

    /// The libraries of an account that could not be removed take a folder again.
    pub(super) async fn unretire_libraries(&self, account: &Account) {
        for library in account.libraries() {
            library.sync.folder_lifecycle().unretire().await;
        }
    }

    /// The libraries of an account that was removed, gone with it: off the bus and out of the
    /// registry. Their directories are in the account's own.
    pub(super) async fn drop_libraries(&self, connection: &Connection, account: &Account) {
        for library in account.libraries() {
            self.unexport_library(connection, &library, false).await;
            self.unlist_library(account, &library);
        }
    }

    /// The libraries a directory was left of, of the accounts there are: those `config.toml` no
    /// longer has, and the daemon does not run.
    pub(super) fn unowned_libraries(&self) -> Vec<(AccountId, LibraryPaths)> {
        let Some(config) = self.config.current() else { return Vec::new() };
        let mut unowned = Vec::new();
        for account in self.accounts() {
            let running = account.libraries();
            for id in account.paths.library_directories() {
                if config.library(&id).is_none() && running.iter().all(|library| library.entry.id != id) {
                    unowned.extend(account.paths.library(&id).map(|paths| (id, paths)));
                }
            }
        }
        unowned
    }
}
