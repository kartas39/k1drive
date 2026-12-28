//! A file system in the cloud that the account syncs ([`CloudFileSystem`]): the account's own
//! drive from its root, or a folder shared with the account that it has a shortcut to.
//! One listing lists one, and a rename stays within one.
//!
//! **State owned:** none: the rows of `cloud_file_systems` as one read gave them
//! ([`CloudFileSystems`]), and what is asked of them and of a row of `items`.
//!
//! **The rule.** An item is of the file system inside its directory
//! ([`CloudFileSystems::find_inside`]): the one shown at the directory, else the directory's own.
//! Whoever writes an item's row writes that into it (`Item::cloud_file_system`), and whoever asks
//! whose an item is reads the row. Nothing walks the tree to learn it: a walk up to a shortcut's
//! row breaks between two pages of a listing, so a directory named before it was listed, and an
//! item no directory leads to, would have no answer. The row of a shortcut's directory is of the
//! account's own, as its name and place are the shortcut's; what is in it is of the folder shown
//! there.
//!
//! **Tested without the rest:**
// test: what_is_in_a_directory_is_of_the_file_system_shown_at_it_else_of_the_directorys_own
// test: what_is_sent_into_a_shortcuts_directory_goes_into_the_shared_folder
// test: what_is_in_the_own_drive_is_the_accounts_and_in_another_the_owners
// test: the_root_of_a_drive_is_the_folders_own_or_the_directory_a_whole_drive_is_shown_at
// test: a_folder_is_inside_another_through_any_between_them

use k1drive_cloud::{DriveKind, LibraryReadOnly};

use crate::model::{CloudItemReference, Item, LocalItemId};

/// The key of a [`CloudFileSystem`] in the store: never given a second time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CloudFileSystemId(i64);

impl CloudFileSystemId {
    /// The account's own drive, which every store has from its making.
    pub const OWN: Self = Self(1);

    pub const fn new(id: i64) -> Self {
        Self(id)
    }

    pub(crate) const fn as_i64(self) -> i64 {
        self.0
    }
}

impl std::fmt::Display for CloudFileSystemId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

/// One file system in the cloud that the account syncs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudFileSystem {
    pub id: CloudFileSystemId,
    /// The folder it is: the account's drive and its root, or the target of a shortcut.
    pub folder: CloudItemReference,
    /// The row of the directory it is shown at: the root's, or the shortcut's.
    pub shown_at: LocalItemId,
    /// What drive the folder shared with the account is in, as its shortcut says: how it is opened
    /// and sent to. `None` until the account's listing named the shortcut (a folder shown by the
    /// mark on its directory), and of the account's own, which the account knows.
    pub drive_kind: Option<DriveKind>,
    /// `folder` is the root of its drive: the account's own always, a shared one where its shortcut
    /// says so.
    pub is_drive_root: bool,
    /// Why `folder`, a SharePoint library or a folder in one, takes no changes, as SharePoint last
    /// answered: `NotChecked` until it did. `None` where it takes them, and of any other folder.
    pub library_rule: Option<LibraryReadOnly>,
    /// The shared folder whose listing has `folder` in it too: the owner moved the one into the
    /// other. It is shown at its own shortcut alone ([`Item::is_shown_at_shortcut`]).
    pub inside: Option<CloudFileSystemId>,
}

/// The file systems of the account, as one read of the store gave them
/// ([`ItemReader::read_cloud_file_systems`](crate::ItemReader::read_cloud_file_systems)), by id.
/// The account's own is among them once its drive and root are known.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CloudFileSystems(Vec<CloudFileSystem>);

impl CloudFileSystems {
    pub fn new(file_systems: Vec<CloudFileSystem>) -> Self {
        Self(file_systems)
    }

    pub fn find(&self, id: CloudFileSystemId) -> Option<&CloudFileSystem> {
        self.0.iter().find(|file_system| file_system.id == id)
    }

    /// The folders shared with the account.
    pub fn list_shared_folders(&self) -> impl Iterator<Item = &CloudFileSystem> {
        self.0.iter().filter(|file_system| file_system.id != CloudFileSystemId::OWN)
    }

    /// The shared folder shown at `directory`, when that is a shortcut's row.
    pub fn find_shown_at(&self, directory: LocalItemId) -> Option<&CloudFileSystem> {
        self.list_shared_folders().find(|shared| shared.shown_at == directory)
    }

    /// The file system that is `folder`.
    pub fn find_of_folder(&self, folder: &CloudItemReference) -> Option<&CloudFileSystem> {
        self.0.iter().find(|file_system| file_system.folder == *folder)
    }

    /// The file system inside `directory`: what every item in it is of, by the rule of the module.
    pub fn find_inside(&self, directory: &Item) -> CloudFileSystemId {
        self.find_shown_at(directory.local_item_id).map_or(directory.cloud_file_system, |shared| shared.id)
    }

    /// The file system what is at a place in `directory` is of, `file_system` being the one its row
    /// says, and whether `directory` is the root of its drive.
    pub fn find_drive_place(&self, directory: LocalItemId, file_system: CloudFileSystemId) -> (CloudFileSystemId, bool) {
        match self.find_shown_at(directory) {
            Some(shared) => (shared.id, shared.is_drive_root),
            None => (file_system, directory == LocalItemId::ROOT),
        }
    }

    /// The directory of the cloud that what is put into `directory` is sent into: the shared
    /// folder shown at it, else the one it is bound to itself.
    pub fn find_contents_binding<'a>(&'a self, directory: &'a Item) -> Option<&'a CloudItemReference> {
        self.find_shown_at(directory.local_item_id).map(|shared| &shared.folder).or(directory.cloud_item.as_ref())
    }

    /// Whether what is of `id` is in the account's own drive, and so takes the account's space: in
    /// another, a folder shared with the account, it takes its owner's.
    pub fn is_in_own_drive(&self, id: CloudFileSystemId) -> bool {
        let drive_of = |id| self.find(id).map(|file_system| &file_system.folder.drive_id);
        id == CloudFileSystemId::OWN || drive_of(id).is_some_and(|drive| drive_of(CloudFileSystemId::OWN) == Some(drive))
    }

    /// Whether the folder of `inner` is in that of `outer`, at any depth: the listing of `outer`
    /// names what is in `inner` too.
    pub fn is_inside(&self, inner: CloudFileSystemId, outer: CloudFileSystemId) -> bool {
        let mut above = self.find(inner).and_then(|file_system| file_system.inside);
        for _ in 0..self.0.len() {
            match above {
                Some(found) if found == outer => return true,
                Some(found) => above = self.find(found).and_then(|file_system| file_system.inside),
                None => return false,
            }
        }
        false
    }
}

#[cfg(test)]
mod tests;
