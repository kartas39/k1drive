//! The SharePoint sites and the document libraries an account reaches (#70): those its person
//! follows, those a search finds, a site's libraries, and the library an address from the browser
//! is in. They need the consent to reach all files (`all_files_consent`), which asks for
//! `Sites.Read.All` too: before it is given, every one is refused, and says why, rather than
//! letting Graph answer with an empty list as if there were none.
//!
//! **State owned:** none.
//!
//! **Tested without the rest:**
// test: sites_are_found_only_with_the_consent_and_only_for_a_onedrive_account

use k1drive_onedrive::drive::sharepoint::{Found, Library, Site};
use k1drive_onedrive::drive::{DriveClient, DriveError};

use super::all_files_consent::AllFilesConsent;
use super::*;

/// What an account of a service with no libraries answers.
const NO_LIBRARIES_HERE: &str = "Only a OneDrive work or school account has SharePoint libraries";

/// What finding sites is refused with before the consent is given.
const NOT_ALLOWED: &str = "K1Drive may not reach this account's SharePoint libraries yet: allow access to all files first";

/// What it is refused with while the consent is not known: signed out, or the account's kind not read.
const NOT_KNOWN: &str = "it is not known yet whether K1Drive may reach this account's SharePoint libraries: sign in, or try again once the account's info is read";

impl AccountService {
    /// Whether the account reaches SharePoint libraries now: a OneDrive account with the consent
    /// to reach all files for the mode it runs in.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub fn reaches_libraries(&self) -> bool {
        self.connection().sharepoint().is_some() && self.state.get().all_files_consent == AllFilesConsent::Given
    }

    /// The SharePoint sites the account's person follows.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub async fn followed_sites(&self) -> Result<Found<Site>, AccountError> {
        self.sharepoint()?.followed_sites().await.map_err(not_listed)
    }

    /// The SharePoint sites `text` finds.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub async fn search_sites(&self, text: &str) -> Result<Found<Site>, AccountError> {
        self.sharepoint()?.search_sites(text).await.map_err(not_listed)
    }

    /// The document libraries of the SharePoint site with this id.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub async fn site_libraries(&self, site: &str) -> Result<Found<Library>, AccountError> {
        self.sharepoint()?.site_libraries(site).await.map_err(not_listed)
    }

    /// The library that `address`, as the browser shows it, is in, and its site; `None` when the
    /// account reaches none there.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub(crate) async fn library_at(&self, address: &str) -> Result<Option<(Site, Library)>, AccountError> {
        self.sharepoint()?.library_at(address).await.map_err(not_listed)
    }

    /// What finds sites and libraries, once the account may.
    fn sharepoint(&self) -> Result<DriveClient, AccountError> {
        let client = self.connection().sharepoint();
        if let Some(refusal) = find_sites_refusal(client.is_some(), self.state.get().all_files_consent) {
            return Err(AccountError::Failed(refusal.into()));
        }
        client.ok_or_else(|| AccountError::Failed(NO_LIBRARIES_HERE.into()))
    }
}

/// Why sites cannot be looked for, if they cannot, in an account whose service has libraries
/// (`has_sites`) and whose consent to reach all files stands as `consent`. Pure.
fn find_sites_refusal(has_sites: bool, consent: AllFilesConsent) -> Option<&'static str> {
    match (has_sites, consent) {
        (false, _) | (true, AllFilesConsent::NotNeeded) => Some(NO_LIBRARIES_HERE),
        (true, AllFilesConsent::NotGiven) => Some(NOT_ALLOWED),
        (true, AllFilesConsent::NotKnown) => Some(NOT_KNOWN),
        (true, AllFilesConsent::Given) => None,
    }
}

/// Why sites or libraries could not be listed.
fn not_listed(error: DriveError) -> AccountError {
    AccountError::Failed(format!("cannot list the SharePoint libraries: {error}"))
}

#[cfg(test)]
mod tests;
