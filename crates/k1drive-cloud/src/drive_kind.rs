//! Which drive an account is of, as a person knows it ([`DriveKind`]): what every text names it.
//! Told from the account's service and from whether its drive is a SharePoint library, once, by
//! whoever holds the account; the sentences ask it for the name, and none asks about libraries.
//!
//! **State owned:** none: an enum and its names.
//!
//! **Tested without the rest:**
// test: a_library_is_sharepoint_whose_service_is_onedrive
// test: every_kind_is_read_back_from_its_word

use crate::CloudService;

/// The drive of an account, as texts name it. A closed set: a sentence that differs for a drive
/// is a `match` the compiler names.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum DriveKind {
    /// A person's own OneDrive.
    #[default]
    OneDrive,
    /// A document library of a SharePoint site.
    SharePoint,
    /// A person's own Google Drive.
    GoogleDrive,
}

impl DriveKind {
    /// Every drive there is.
    pub const ALL: [DriveKind; 3] = [DriveKind::OneDrive, DriveKind::SharePoint, DriveKind::GoogleDrive];

    /// The drive of an account of `service`: a SharePoint library where `is_library` says so, else
    /// the person's own.
    pub fn of(service: CloudService, is_library: bool) -> Self {
        match service {
            CloudService::OneDrive if is_library => DriveKind::SharePoint,
            CloudService::OneDrive => DriveKind::OneDrive,
            CloudService::GoogleDrive => DriveKind::GoogleDrive,
        }
    }

    /// The service the drive is reached through.
    pub fn service(self) -> CloudService {
        match self {
            DriveKind::OneDrive | DriveKind::SharePoint => CloudService::OneDrive,
            DriveKind::GoogleDrive => CloudService::GoogleDrive,
        }
    }

    /// Its word on the bus, where a client is to name the drive (`Files.Menu`), and in the tree
    /// store.
    pub fn as_str(self) -> &'static str {
        match self {
            DriveKind::OneDrive => "onedrive",
            DriveKind::SharePoint => "sharepoint",
            DriveKind::GoogleDrive => "google-drive",
        }
    }

    /// The drive of `word` ([`as_str`](Self::as_str)); `None` for one this build does not know.
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == word)
    }

    /// Its name, as a person reads it: "OneDrive", "SharePoint", "Google Drive".
    pub fn name(self) -> &'static str {
        match self {
            DriveKind::OneDrive => "OneDrive",
            DriveKind::SharePoint => "SharePoint",
            DriveKind::GoogleDrive => "Google Drive",
        }
    }

    /// The drive itself, as a sentence speaks of it: "your OneDrive", "the library", "your Google
    /// Drive". A library is nobody's own.
    pub fn itself(self) -> &'static str {
        match self {
            DriveKind::OneDrive => "your OneDrive",
            DriveKind::SharePoint => "the library",
            DriveKind::GoogleDrive => "your Google Drive",
        }
    }

    /// [`itself`](Self::itself) where it begins a sentence.
    pub fn itself_first(self) -> &'static str {
        match self {
            DriveKind::OneDrive => "Your OneDrive",
            DriveKind::SharePoint => "The library",
            DriveKind::GoogleDrive => "Your Google Drive",
        }
    }

    /// The storage that is full when the drive is, as a sentence says it: a library's is its site's,
    /// Google Drive's the account's, which Gmail and Google Photos share.
    pub fn storage(self) -> &'static str {
        match self {
            DriveKind::OneDrive => "OneDrive",
            DriveKind::SharePoint => "the SharePoint site's storage",
            DriveKind::GoogleDrive => "the Google account's storage",
        }
    }

    /// What is one and the same where two accounts have this drive, as a sentence says it: "Microsoft
    /// account", "SharePoint library", "Google account".
    pub fn told_apart_by(self) -> &'static str {
        match self {
            DriveKind::OneDrive => "Microsoft account",
            DriveKind::SharePoint => "SharePoint library",
            DriveKind::GoogleDrive => "Google account",
        }
    }

    /// The company whose accounts sign in to it: [`CloudService::company`].
    pub fn company(self) -> &'static str {
        self.service().company()
    }
}

/// The person's own drive at a service.
impl From<CloudService> for DriveKind {
    fn from(service: CloudService) -> Self {
        Self::of(service, false)
    }
}

#[cfg(test)]
mod tests;
