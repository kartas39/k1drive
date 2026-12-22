//! The finding of a SharePoint library to add, as Add Library shows it: [`LibraryFinder`]. It
//! lists the sites the person follows or a search finds, the libraries of a site opened, the
//! library chosen (or an address pasted), and the adding once a folder is given. Each step
//! gives the calls to make; answers to an older finding are dropped.

use k1drive_dbus::Refusal;
use k1drive_dbus::rows::{SharePointLibrary, SharePointSite};
use zbus::OwnedObjectPath;

use crate::account_connection::{AccountCall, CallError};
use crate::folder_choice::{self, FolderAnswer};

/// One site listed, and the libraries read of it once it was opened.
#[derive(Debug, Clone, PartialEq)]
pub struct SiteEntry {
    pub site: SharePointSite,
    /// Its libraries are shown.
    pub open: bool,
    /// Its libraries, or why they could not be read; `None` until they answer.
    pub libraries: Option<Result<Vec<SharePointLibrary>, String>>,
}

/// What Add Library shows, and the calls it waits for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LibraryFinder {
    /// The sites were asked for since the dialog opened.
    pub started: bool,
    /// The text of the last search; empty for the sites followed.
    pub searched: String,
    /// The number of the last finding: an answer to an older one is dropped.
    number: u64,
    /// A finding waits for its answer.
    pub finding: bool,
    pub sites: Vec<SiteEntry>,
    /// More sites than listed were found.
    pub more: bool,
    /// Why the sites could not be read.
    pub find_error: String,
    /// The address of the library chosen, or pasted.
    pub chosen: String,
    /// The folder given, as typed or picked.
    pub folder: String,
    /// The adding waits for its answer.
    pub adding: bool,
    /// Why the last adding was refused.
    pub add_error: String,
    /// The library the last adding added: shown once the account lists it.
    pub added: Option<OwnedObjectPath>,
}

impl LibraryFinder {
    /// Opens the finding anew: the sites the person follows are asked for.
    pub fn start(&mut self) -> AccountCall {
        let number = self.number;
        *self = Self { number, ..Self::default() };
        self.started = true;
        self.find(None)
    }

    /// Closes it: what it showed goes, and answers still on their way are dropped.
    pub fn close(&mut self) {
        let number = self.number + 1;
        *self = Self { number, ..Self::default() };
    }

    /// The sites `text` finds, or those followed for an empty text.
    pub fn search(&mut self, text: &str) -> AccountCall {
        let text = text.trim();
        self.searched = text.to_owned();
        self.find((!text.is_empty()).then(|| text.to_owned()))
    }

    fn find(&mut self, text: Option<String>) -> AccountCall {
        self.number += 1;
        self.finding = true;
        self.find_error.clear();
        AccountCall::FindSites { number: self.number, text }
    }

    /// The sites of the finding numbered `number` answered.
    pub fn sites_found(&mut self, number: u64, answer: Result<(Vec<SharePointSite>, bool), String>) {
        if number != self.number || !self.started {
            return;
        }
        self.finding = false;
        match answer {
            Ok((sites, more)) => {
                self.sites = sites.into_iter().map(|site| SiteEntry { site, open: false, libraries: None }).collect();
                self.more = more;
            }
            Err(error) => {
                self.sites.clear();
                self.more = false;
                self.find_error = error;
            }
        }
    }

    /// Opens or closes the site with the id `site`: its libraries are read the first time it
    /// opens, and again after they could not be.
    pub fn toggle_site(&mut self, site: &str) -> Option<AccountCall> {
        let entry = self.sites.iter_mut().find(|entry| entry.site.id == site)?;
        entry.open = !entry.open;
        if !entry.open || matches!(entry.libraries, Some(Ok(_))) {
            return None;
        }
        entry.libraries = None;
        Some(AccountCall::SiteLibraries(site.to_owned()))
    }

    /// The libraries of the site with the id `site` answered.
    pub fn site_libraries_found(&mut self, site: &str, answer: Result<Vec<SharePointLibrary>, String>) {
        if let Some(entry) = self.sites.iter_mut().find(|entry| entry.site.id == site) {
            entry.libraries = Some(answer);
        }
    }

    /// The library at `address` is chosen: one listed, or an address pasted.
    pub fn choose(&mut self, address: &str) {
        self.chosen = address.trim().to_owned();
        self.add_error.clear();
    }

    /// Whether Add can be pressed with `folder` typed.
    pub fn can_add(&self, folder: &str) -> bool {
        !self.adding && !self.chosen.is_empty() && !folder.trim().is_empty()
    }

    /// Add: the library chosen, with `folder` as its folder, `~` standing for `home`. A folder
    /// that is not a full path is refused here.
    pub fn add(&mut self, folder: &str, home: &str) -> Option<AccountCall> {
        if !self.can_add(folder) {
            return None;
        }
        let folder = folder.trim();
        self.folder = folder.to_owned();
        let full = match folder.strip_prefix('~') {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{home}{rest}"),
            _ => folder.to_owned(),
        };
        if !full.starts_with('/') {
            self.add_error = "Type the folder's full path, from / or ~.".to_owned();
            return None;
        }
        self.adding = true;
        self.add_error.clear();
        Some(AccountCall::AddLibrary { address: self.chosen.clone(), folder: full })
    }

    /// The adding answered. A refusal names the folder as it was given.
    pub fn added(&mut self, answer: Result<OwnedObjectPath, CallError>) {
        if !self.adding {
            return;
        }
        self.adding = false;
        match answer {
            Ok(path) => self.added = Some(path),
            Err(error) => self.add_error = add_refusal_text(&error, &self.folder, ""),
        }
    }
}

/// Why `Libraries.Add` refused the library with `folder` as its folder, in the window's words.
pub fn add_refusal_text(error: &CallError, folder: &str, home: &str) -> String {
    if Refusal::parse(&error.name) == Refusal::InvalidArgs {
        return "That address is not in a library K1Drive can open. Copy it from the library's page in the browser.".to_owned();
    }
    match folder_choice::answer(&Err(error.clone()), folder, home) {
        FolderAnswer::Refused(refusal) => refusal.reason,
        FolderAnswer::Failed(reason) => reason,
        FolderAnswer::Taken => String::new(),
    }
}

#[cfg(test)]
mod tests;
