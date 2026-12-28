//! The card on Status, and its mark in the sidebar, of folders shared with an account that wait for
//! the person's permission: what waits ([`list_waiting`]), what the card says of it
//! ([`PermissionCard`]), and which folders were told in a notification or had their card closed
//! ([`PermissionCardMemory`]).

use k1drive_text::shared_folders::{decide_permission_need, PermissionNeed};

use crate::account_list::AccountList;
use crate::account_record::{AccountRecord, ALL_FILES_GIVEN_TO_READ, ALL_FILES_NOT_GIVEN, READ_WRITE, SIGNED_IN};
use crate::folder_text;

/// The folders of `record` that wait for the person's permission, by path. None while the account is
/// not signed in: it has to be before it can be allowed anything.
pub fn list_waiting(record: &AccountRecord) -> Vec<(&str, PermissionNeed)> {
    if !record.available() || record.account.state != SIGNED_IN {
        return Vec::new();
    }
    let consent = &record.account.all_files_consent;
    let folders = record.folder.shared_folders.iter();
    folders.filter_map(|folder| decide_permission_need(&folder.state, consent).map(|need| (folder.path.as_str(), need))).collect()
}

/// Allow Access… can be pressed: no other sign-in of the account is asked for or waits, and no
/// switch of its mode, which the permission is asked for.
pub fn is_allow_access_enabled(record: &AccountRecord) -> bool {
    !record.changing_registration() && !record.asking_all_files() && record.switching_to.is_empty() && !record.account.read_only_wanted
}

/// What the card is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionCard {
    ToSync { name: String },
    ToChange { name: String },
    Several { count: usize, is_read_write: bool },
}

impl PermissionCard {
    /// The card of the folders `waiting` of an account; none when nothing waits.
    pub fn of(waiting: &[(&str, PermissionNeed)], is_read_write: bool) -> Option<Self> {
        let name = |path: &str| folder_text::name(path).to_owned();
        match waiting {
            [] => None,
            [(path, PermissionNeed::Sync)] => Some(Self::ToSync { name: name(path) }),
            [(path, PermissionNeed::Change)] => Some(Self::ToChange { name: name(path) }),
            several => Some(Self::Several { count: several.len(), is_read_write }),
        }
    }

    pub fn title(&self) -> String {
        match self {
            Self::ToSync { name } => format!("“{name}” needs your permission"),
            Self::ToChange { name } => format!("K1Drive can't change “{name}” yet"),
            Self::Several { count, .. } => format!("{count} shared folders need your permission"),
        }
    }

    pub fn text(&self) -> &'static str {
        match self {
            Self::ToSync { .. } => "It is shared with you, so Microsoft asks you to allow K1Drive to sync it.",
            Self::ToChange { .. } => "Its files open and download. Microsoft asks you to allow K1Drive to upload your changes too.",
            Self::Several { is_read_write: true, .. } => {
                "They are shared with you, so Microsoft asks you to allow K1Drive to sync them and upload your changes. One permission covers them all."
            }
            Self::Several { is_read_write: false, .. } => {
                "They are shared with you, so Microsoft asks you to allow K1Drive to sync them. One permission covers them all."
            }
        }
    }
}

/// The folders the card was told of in a notification, and those it was closed for, each by its
/// account's id and its path. Kept over a restart of the window: a folder says that it waits only once
/// its listing was refused, after every start of the service anew.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PermissionCardMemory {
    pub notified: Vec<String>,
    pub closed: Vec<String>,
}

fn entry(record: &AccountRecord, path: &str) -> String {
    format!("{} {path}", record.id)
}

fn add(entries: &mut Vec<String>, entry: String) {
    if !entries.contains(&entry) {
        entries.push(entry);
    }
}

impl PermissionCardMemory {
    /// The card Status shows for `record`: of the folders that wait and whose card was not closed.
    pub fn card(&self, record: &AccountRecord) -> Option<PermissionCard> {
        PermissionCard::of(&self.list_shown(record), record.account.mode == READ_WRITE)
    }

    fn list_shown<'a>(&self, record: &'a AccountRecord) -> Vec<(&'a str, PermissionNeed)> {
        list_waiting(record).into_iter().filter(|(path, _)| !self.closed.contains(&entry(record, path))).collect()
    }

    /// Close: the card goes for the folders that wait now. One that waits later has a card again.
    pub fn close(&mut self, record: &AccountRecord) {
        for (path, _) in list_waiting(record) {
            add(&mut self.closed, entry(record, path));
        }
    }

    /// The card to tell in a notification, once for each time it appears: a folder that joins a card
    /// already told is on the card, and is told no more.
    pub fn take_untold(&mut self, record: &AccountRecord) -> Option<PermissionCard> {
        let shown: Vec<String> = self.list_shown(record).into_iter().map(|(path, _)| entry(record, path)).collect();
        let is_told = shown.iter().any(|entry| self.notified.contains(entry));
        for entry in shown {
            add(&mut self.notified, entry);
        }
        if is_told { None } else { self.card(record) }
    }

    /// Forgets the folders of an account that is gone or that may reach them now: if the permission is
    /// withdrawn, the card is news again. Before the service told its accounts, none is known to be gone.
    pub fn forget_settled(&mut self, list: &AccountList) {
        if !list.service_available {
            return;
        }
        let is_open = |entry: &String| {
            let id = entry.split(' ').next().unwrap_or_default();
            let record = list.records().iter().find(|record| record.id == id);
            record.is_some_and(|record| ["", ALL_FILES_NOT_GIVEN, ALL_FILES_GIVEN_TO_READ].contains(&record.account.all_files_consent.as_str()))
        };
        self.notified.retain(is_open);
        self.closed.retain(is_open);
    }
}

#[cfg(test)]
mod tests;
