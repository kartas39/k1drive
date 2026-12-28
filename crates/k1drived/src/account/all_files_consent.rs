//! Where an account's consent to reach all files stands: the files shared with the person and their
//! organization's libraries, beside the account's own.
//!
//! **State owned:** none: the account's state holds the case, worked out with the mode
//! (`AccountService::update_with_mode`) from the account's kind, its mode and its grant.
//!
//! It is the grant, nothing else: never guessed from refused requests, which have other causes too,
//! and never kept as a wish of its own in `config.toml`. A grant that has it is it, however it
//! came: its own consent, or Microsoft answering a refresh with all it holds (limitations log
//! F66). Nothing takes it back from K1Drive's side: Microsoft keeps a consent until the person or
//! their administrator removes it on Microsoft's own page.
//!
//! **Tested without the rest:** the one rule, a test per case:
// test: the_consent_stands_by_the_service_the_kind_the_mode_and_the_grant

use k1drive_cloud::AccountKind;
use k1drive_oauth::access_scopes::AccessScopes;

use crate::config::Mode;

/// Where the account's consent to reach all files stands: `Account.AllFilesConsent`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AllFilesConsent {
    /// The account reaches every file it can open with the scopes it has: a Google Drive
    /// account, a personal Microsoft account.
    NotNeeded,
    /// An organization's account whose grant reaches nothing but its own files.
    NotGiven,
    /// An organization's read-write account whose grant reads every file and changes its own
    /// alone: the consent is asked for as where it is not given.
    GivenToRead,
    /// An organization's account whose grant has it for the mode it runs in: every refresh asks
    /// for it.
    Given,
    /// A Microsoft account whose kind has not been read yet: it is read at every start and
    /// sign-in.
    #[default]
    NotKnown,
}

impl AllFilesConsent {
    /// The word the bus says: `not-needed`, `not-given`, `given-to-read`, `given`, empty while not known.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotNeeded => "not-needed",
            Self::NotGiven => "not-given",
            Self::GivenToRead => "given-to-read",
            Self::Given => "given",
            Self::NotKnown => "",
        }
    }
}

/// Where the consent of an account of the service of `scopes` stands, by the account's `kind`
/// (`None` while not read), the `mode` it runs in and what its last token was `granted`. Pure:
/// the one rule of it. Every refresh asks for what is given. A read-only account granted
/// `Files.ReadWrite.All` alone has given it: it reads every file with that, and its mode keeps it
/// from writing.
pub(crate) fn decide_all_files_consent(scopes: &AccessScopes, kind: Option<AccountKind>, mode: Mode, granted: &str) -> AllFilesConsent {
    let Some(all_files) = &scopes.all_files else { return AllFilesConsent::NotNeeded };
    let [reads, changes] = [false, true].map(|read_write| (all_files.is_granted)(granted, read_write));
    match (kind, mode) {
        (None, _) => AllFilesConsent::NotKnown,
        (Some(AccountKind::Personal), _) => AllFilesConsent::NotNeeded,
        (Some(AccountKind::Organization), _) if changes => AllFilesConsent::Given,
        (Some(AccountKind::Organization), _) if !reads => AllFilesConsent::NotGiven,
        (Some(AccountKind::Organization), Mode::ReadOnly) => AllFilesConsent::Given,
        (Some(AccountKind::Organization), Mode::ReadWrite) => AllFilesConsent::GivenToRead,
    }
}

#[cfg(test)]
mod tests;
