//! Where an account's consent to find its organization's SharePoint libraries stands (#70): asked
//! when a library is added, and by nothing else. A library that was added needs the consent to
//! reach all files alone (`all_files_consent`), and goes on without this one.
//!
//! **State owned:** none: the account's state holds the case, worked out with the mode
//! (`AccountService::update_with_mode`) from the account's kind, its mode and its grant, as
//! `all_files_consent` is.
//!
//! **Tested without the rest:** the one rule, a test per case:
// test: the_libraries_consent_stands_by_the_service_the_kind_the_mode_and_the_grant

use k1drive_cloud::AccountKind;
use k1drive_oauth::access_scopes::AccessScopes;

use crate::config::Mode;

/// Where the account's consent to find libraries stands: `Account.LibrariesConsent`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LibrariesConsent {
    /// The account has no libraries: a Google Drive account, a personal Microsoft account.
    Unavailable,
    /// An organization's account whose grant does not have it for the mode it runs in.
    NotGiven,
    /// An organization's account whose grant has it for the mode it runs in, the consent to reach
    /// all files with it: every refresh asks for both.
    Given,
    /// A Microsoft account whose kind has not been read yet: it is read at every start and
    /// sign-in.
    #[default]
    NotKnown,
}

impl LibrariesConsent {
    /// The word the bus says: `unavailable`, `not-given`, `given`, empty while not known.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unavailable => "unavailable",
            Self::NotGiven => "not-given",
            Self::Given => "given",
            Self::NotKnown => "",
        }
    }
}

/// Where the consent of an account of the service of `scopes` stands, by the account's `kind`
/// (`None` while not read), the `mode` it runs in and what its last token was `granted`. Pure:
/// the one rule of it.
pub(crate) fn decide_libraries_consent(scopes: &AccessScopes, kind: Option<AccountKind>, mode: Mode, granted: &str) -> LibrariesConsent {
    let Some(libraries) = &scopes.libraries else { return LibrariesConsent::Unavailable };
    match kind {
        None => LibrariesConsent::NotKnown,
        Some(AccountKind::Personal) => LibrariesConsent::Unavailable,
        Some(AccountKind::Organization) if (libraries.is_granted)(granted, mode == Mode::ReadWrite) => LibrariesConsent::Given,
        Some(AccountKind::Organization) => LibrariesConsent::NotGiven,
    }
}

#[cfg(test)]
mod tests;
