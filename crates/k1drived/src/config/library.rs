//! The document libraries of an account (`[[accounts.drives]]`, #70) and what `config.toml`
//! keeps of any folder, an account's own or a library's ([`FolderEntry`]).
//!
//! A library has an id of its own, of the shape of an account's and none an account or another
//! library has, so that one id says which folder is meant ([`Config::folder`],
//! [`Config::update_folder`]). It has no mode: a library's folder has its account's.
//!
//! **State owned:** none.
//!
//! **Tested without the rest:**
// test: a_folder_is_found_by_its_id_whether_an_accounts_or_a_librarys
// test: a_change_of_a_librarys_folder_changes_that_library_alone
// test: libraries_are_written_and_read_again_as_they_were
// test: a_file_with_no_libraries_is_written_without_them
// test: a_library_that_repeats_what_another_folder_has_is_held

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::ids::drive;
use super::model::{find_root_conflict, DEFAULT_FREE_SPACE_RESERVE_GB};
use super::{AccountHold, AccountId, Config, DriveId, RootConfig};

/// One document library of an account, `[[accounts.drives]]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryConfig {
    pub id: AccountId,
    /// What SharePoint calls the library, as it was added.
    pub name: String,
    /// What SharePoint calls the site it is in, as it was added.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub site: String,
    /// The library's page.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub web_url: String,
    /// The library's drive, which never changes. `None` only in a file edited by hand: such a
    /// library is held.
    #[serde(default, deserialize_with = "drive", skip_serializing_if = "Option::is_none")]
    pub drive_id: Option<DriveId>,
    /// Its folder; `None` when it was forgotten.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) root: Option<RootConfig>,
    /// As an account's: each library's folder has its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) ignore: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) machine_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) thumbnails: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) paused_until: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) free_space_reserve_gb: Option<u64>,
}

impl LibraryConfig {
    /// A library with no folder yet, every setting at its default.
    pub fn new(id: AccountId, drive: DriveId, name: String, site: String, web_url: String) -> Self {
        Self {
            id,
            name,
            site,
            web_url,
            drive_id: Some(drive),
            root: None,
            ignore: None,
            machine_name: String::new(),
            thumbnails: None,
            paused_until: None,
            free_space_reserve_gb: None,
        }
    }

    /// What people see of it: its site and its name, for many libraries are called "Documents".
    pub fn label(&self) -> String {
        match self.site.is_empty() {
            true => self.name.clone(),
            false => format!("{} - {}", self.site, self.name),
        }
    }
}

/// What `config.toml` keeps of a folder: an account's own, or a library's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderEntry {
    /// The account's label, or the library's.
    pub(crate) label: String,
    pub(crate) drive_id: Option<DriveId>,
    pub(crate) root: Option<RootConfig>,
    pub(crate) ignore: Option<Vec<String>>,
    pub(crate) machine_name: String,
    pub(crate) thumbnails: Option<bool>,
    pub(crate) paused_until: Option<i64>,
    pub(crate) free_space_reserve_gb: Option<u64>,
}

impl FolderEntry {
    /// `thumbnails`, absent meaning on.
    pub(crate) fn thumbnails_on(&self) -> bool {
        self.thumbnails.unwrap_or(true)
    }

    /// `free_space_reserve_gb`, absent meaning [`DEFAULT_FREE_SPACE_RESERVE_GB`].
    pub(crate) fn free_space_reserve_gb(&self) -> u64 {
        self.free_space_reserve_gb.unwrap_or(DEFAULT_FREE_SPACE_RESERVE_GB)
    }
}

/// The folder of `$section`, an account or a library, whose keys are spelled alike, under `$label`.
macro_rules! folder_of {
    ($section:expr, $label:expr) => {
        FolderEntry {
            label: $label,
            drive_id: $section.drive_id.clone(),
            root: $section.root.clone(),
            ignore: $section.ignore.clone(),
            machine_name: $section.machine_name.clone(),
            thumbnails: $section.thumbnails,
            paused_until: $section.paused_until,
            free_space_reserve_gb: $section.free_space_reserve_gb,
        }
    };
}

/// `$folder` written back into `$section`: its folder and its settings. The label and the drive
/// are not the folder's to change.
macro_rules! write_folder {
    ($section:expr, $folder:expr) => {{
        $section.root = $folder.root;
        $section.ignore = $folder.ignore;
        $section.machine_name = $folder.machine_name;
        $section.thumbnails = $folder.thumbnails;
        $section.paused_until = $folder.paused_until;
        $section.free_space_reserve_gb = $folder.free_space_reserve_gb;
    }};
}

impl Config {
    /// The library `id`, whichever account has it.
    pub fn library(&self, id: &AccountId) -> Option<&LibraryConfig> {
        self.accounts.iter().flat_map(|account| &account.drives).find(|library| library.id == *id)
    }

    /// The folder `id`: an account's own, or a library's.
    pub fn folder(&self, id: &AccountId) -> Option<FolderEntry> {
        match self.account(id) {
            Some(account) => Some(folder_of!(account, account.label.clone())),
            None => self.library(id).map(|library| folder_of!(library, library.label())),
        }
    }

    /// `change` made to the folder `id`; `None` when there is none.
    pub(crate) fn update_folder<R>(&mut self, id: &AccountId, change: impl FnOnce(&mut FolderEntry) -> R) -> Option<R> {
        let mut folder = self.folder(id)?;
        let changed = change(&mut folder);
        match self.account_mut(id) {
            Some(account) => write_folder!(account, folder),
            None => {
                let library = self.accounts.iter_mut().flat_map(|account| &mut account.drives).find(|library| library.id == *id)?;
                write_folder!(library, folder);
            }
        }
        Some(changed)
    }

    /// Every id that is taken: the accounts' and the libraries'.
    pub(crate) fn folder_ids(&self) -> impl Iterator<Item = &AccountId> + Clone {
        self.accounts.iter().flat_map(|account| std::iter::once(&account.id).chain(account.drives.iter().map(|library| &library.id)))
    }

    /// The folders recorded, each account's own and its libraries'.
    pub(crate) fn recorded_folders(&self) -> Vec<PathBuf> {
        self.folder_ids().filter_map(|id| self.folder(id)?.root).map(|root| root.path).collect()
    }

    /// The label of the account or the library that has `drive`, if one has.
    pub(crate) fn find_label_with_drive(&self, drive: &DriveId) -> Option<String> {
        let library = || self.accounts.iter().flat_map(|account| &account.drives).find(|library| library.drive_id.as_ref() == Some(drive));
        self.find_account_with_drive(drive, None).map(|account| account.label.clone()).or_else(|| library().map(LibraryConfig::label))
    }

    /// Why the library at `at` of the account at `account` cannot be brought up, if it cannot, as
    /// [`holds`](Self::holds) says it of an account: its id cannot name it, it has no drive, or it
    /// repeats the id, the drive or the folder of any account or of an earlier library.
    pub(crate) fn library_hold(&self, account: usize, at: usize) -> Option<AccountHold> {
        let library = self.accounts.get(account)?.drives.get(at)?;
        if !library.id.is_valid() {
            return Some(AccountHold::BadId { id: library.id.clone() });
        }
        if library.drive_id.is_none() {
            return Some(AccountHold::NoDrive);
        }
        let accounts = self.accounts.iter().map(|other| (&other.id, folder_of!(other, other.label.clone())));
        let earlier = self.accounts.iter().enumerate().flat_map(|(i, other)| {
            let count = match i.cmp(&account) {
                std::cmp::Ordering::Less => other.drives.len(),
                std::cmp::Ordering::Equal => at,
                std::cmp::Ordering::Greater => 0,
            };
            other.drives[..count].iter().map(|other| (&other.id, folder_of!(other, other.label())))
        });
        accounts.chain(earlier).find_map(|(id, other)| {
            if *id == library.id {
                return Some(AccountHold::SameId { other: other.label });
            }
            if other.drive_id == library.drive_id {
                return Some(AccountHold::SameLibrary { other: other.label });
            }
            find_root_conflict(other.label, other.root.as_ref(), library.root.as_ref())
        })
    }
}

#[cfg(test)]
mod tests;
