//! What is said of an account's trouble (`crate::account::account_trouble`) and of why it
//! runs read-only against `config.toml` (`ModeNote`, `WritesRefusal`), in `LastError`, in the
//! browser and in the upload queue's note.

use std::fmt;

use k1drive_cloud::LibraryReadOnly;

use crate::account::account_trouble::{AccountTrouble, AppRegistrationFailure, GrantFailure, Refused, SignInFailure};
use crate::account::grant_request::GrantRequest;
use crate::account::state::{ModeNote, WritesRefusal};
use crate::account::{drive_not_known, drive_of};
use crate::cloud_service::{DriveKind, ForDrive};

/// What the browser's sign-in said that is not the user's own: the tail of a sentence that
/// says the account stays read-only.
const STAYS_READ_ONLY: &str = "the account stays read-only.";

impl ForDrive for SignInFailure {
    fn say(&self, f: &mut fmt::Formatter<'_>, drive: DriveKind) -> fmt::Result {
        let company = drive.company();
        match self {
            SignInFailure::Cancelled => Ok(()),
            SignInFailure::CannotListen { detail } => write!(f, "cannot listen on localhost: {detail}"),
            SignInFailure::BrowserTimedOut => match drive {
                DriveKind::OneDrive | DriveKind::SharePoint => write!(
                    f,
                    "Timed out waiting for the browser. If Microsoft showed an error page, check the app registration: \
                     its client ID, its tenant and the redirect URI http://localhost."
                ),
                DriveKind::GoogleDrive => write!(
                    f,
                    "Timed out waiting for the browser. If Google showed an error page, check the app registration: \
                     its client ID and secret, an OAuth client of type Desktop app made under this Google account."
                ),
            },
            SignInFailure::Browser { detail } => write!(f, "{detail}"),
            SignInFailure::AccessDenied => write!(f, "Access was denied in the browser."),
            SignInFailure::ServiceRefused { error, description } => write!(f, "{company} reported an error: {error}: {description}"),
            SignInFailure::CodeNotExchanged { detail } => write!(f, "Sign-in failed: {detail}"),
            SignInFailure::NoRefreshToken => write!(f, "{company} did not return a refresh token."),
            SignInFailure::Unidentified { detail } => write!(f, "Could not check which account this is ({detail}); try again."),
            SignInFailure::NoOwnDrive => write!(f, "This {company} account has no {} of its own.", DriveKind::from(drive.service()).name()),
            SignInFailure::NoLibraries => write!(f, "Only a work or school account has SharePoint libraries."),
            SignInFailure::LibrariesNotAllowed => write!(f, "{company} {LIBRARIES_NOT_GIVEN} {ADMIN_APPROVAL}"),
            SignInFailure::LibrariesTimedOut => write!(f, "Timed out waiting for the sign-in. {ADMIN_APPROVAL}"),
            SignInFailure::DeviceCodeNotIssued { detail } => write!(f, "{company} gave no sign-in code: {detail}"),
            SignInFailure::DeviceCodeDeclined => write!(f, "The sign-in was declined."),
            SignInFailure::DeviceCodeExpired => write!(f, "The code expired before the sign-in was finished."),
        }
    }
}

impl ForDrive for Refused {
    fn say(&self, f: &mut fmt::Formatter<'_>, drive: DriveKind) -> fmt::Result {
        let company = drive.company();
        match self {
            Refused::Failed(failure) => failure.say(f, drive),
            Refused::AlreadyConnected { label, .. } => write!(f, "This {} is already connected as '{label}'.", drive.told_apart_by()),
            Refused::NotToldApart => write!(f, "Could not check which account this is; try again."),
            Refused::Removed => write!(f, "This account was removed."),
            Refused::OtherAccount { who } => write!(
                f,
                "This account is {who}. You signed in as a different {company} account; to connect that one, add a new account."
            ),
            Refused::NotStored { detail } | Refused::NotSaved { detail } | Refused::NotMade { detail } => write!(f, "{detail}"),
            Refused::NotOnBus { detail } => write!(f, "cannot put the account on the bus: {detail}"),
        }
    }
}

/// What a refused consent to reach all files says, refused in the browser, on the device, or by
/// a token without it, and what a sign-in that timed out adds: an organization's administrator
/// may have to approve K1Drive first, and the sign-in page then says so and goes no further.
const ALL_FILES_NOT_GIVEN: &str = "did not give K1Drive access to files shared with you and your organization's libraries.";
/// The same of a sign-in that was to find a SharePoint library.
const LIBRARIES_NOT_GIVEN: &str = "did not give K1Drive access to your organization's SharePoint libraries.";
const ADMIN_APPROVAL: &str = "If it said \"Need admin approval\", your organization's administrator must approve K1Drive first.";

/// What a consent to reach all files that did not go through says last: the account is as it
/// was.
const SYNCS_AS_BEFORE: &str = "Nothing changed: the account syncs as before.";

/// Why a sign-in that asked a wider grant did not go through, for `request`: a switch to
/// read-write says that the account stays read-only, a consent to reach all files that the
/// account syncs as before, and what Microsoft's "Need admin approval" means.
fn say_grant_failure(f: &mut fmt::Formatter<'_>, request: GrantRequest, failure: &GrantFailure, drive: DriveKind) -> fmt::Result {
    let (company, name) = (drive.company(), drive.name());
    let (tail, what) = match request {
        GrantRequest::Writes => (STAYS_READ_ONLY, "the switch to read-write"),
        GrantRequest::AllFiles => ("nothing changed: the account syncs as before.", "the access to all files"),
    };
    match (request, failure) {
        (GrantRequest::AllFiles, GrantFailure::Failed(SignInFailure::AccessDenied | SignInFailure::DeviceCodeDeclined) | GrantFailure::NotGranted { .. }) => {
            write!(f, "{company} {ALL_FILES_NOT_GIVEN} {ADMIN_APPROVAL} {SYNCS_AS_BEFORE}")
        }
        (GrantRequest::AllFiles, GrantFailure::Failed(SignInFailure::BrowserTimedOut | SignInFailure::DeviceCodeExpired)) => {
            write!(f, "Timed out waiting for the sign-in. {ADMIN_APPROVAL} {SYNCS_AS_BEFORE}")
        }
        (_, GrantFailure::Failed(failure)) => failure.say(f, drive),
        (_, GrantFailure::NotGranted { granted }) => write!(
            f,
            "{company} did not allow K1Drive to change files in {name} (the sign-in granted {granted:?}); {tail}"
        ),
        (_, GrantFailure::NoRefreshToken) => write!(f, "{company} did not return a refresh token; {tail}"),
        (_, GrantFailure::Unidentified { detail }) => write!(f, "Could not check which account this is ({detail}); {tail}"),
        (_, GrantFailure::Removed) => write!(f, "This account was removed."),
        (_, GrantFailure::DriveNotKnown) => write!(f, "{}; {tail}", drive_not_known(drive)),
        (_, GrantFailure::OtherAccount { who }) => {
            write!(f, "This account is {who}, and the browser signed in as a different {company} account; {tail}")
        }
        (_, GrantFailure::ConfigUnreadable) => write!(f, "config.toml cannot be read now, so {what} was not saved; {tail}"),
        (_, GrantFailure::NotStored { detail }) => write!(f, "{detail}; {tail}"),
        (_, GrantFailure::NotSaved { detail }) => write!(f, "{detail}"),
    }
}

/// What every change of app registration that did not go through says last, but the one that
/// reached another cloud, which says why in its own words.
const NOT_CHANGED: &str = "The app registration was not changed.";

/// `said`, as one sentence or more, followed by [`NOT_CHANGED`].
fn not_changed(f: &mut fmt::Formatter<'_>, said: &dyn fmt::Display) -> fmt::Result {
    let said = said.to_string();
    let stop = if said.ends_with('.') { "" } else { "." };
    write!(f, "{said}{stop} {NOT_CHANGED}")
}

impl ForDrive for AppRegistrationFailure {
    fn say(&self, f: &mut fmt::Formatter<'_>, drive: DriveKind) -> fmt::Result {
        let name = drive.name();
        match self {
            AppRegistrationFailure::Failed(failure) => not_changed(f, &failure.said(drive)),
            AppRegistrationFailure::Removed => write!(f, "This account was removed."),
            AppRegistrationFailure::DriveNotKnown => not_changed(f, &format!("config.toml records no {} for this account", drive_of(drive))),
            AppRegistrationFailure::OtherCloud { who } => {
                let other = match drive {
                    DriveKind::OneDrive => "Another organization or another Microsoft account is a different OneDrive",
                    DriveKind::GoogleDrive => "Another Google account is a different Google Drive",
                    // The drive would be the same one: it is the person who is not.
                    DriveKind::SharePoint => {
                        return write!(
                            f,
                            "The browser signed in as a different Microsoft account than {who}, so the app registration was not changed. \
                             Sign in as {who}, or remove this library and add it again with the other account."
                        )
                    }
                };
                write!(
                    f,
                    "The browser signed in to a different {name} than {who}, so the app registration was not changed. {other}: \
                     add it as one more, or remove this one and add that one."
                )
            }
            AppRegistrationFailure::ConfigUnreadable => not_changed(f, &"config.toml cannot be read now"),
            AppRegistrationFailure::NotStored { detail } | AppRegistrationFailure::NotSaved { detail } => not_changed(f, detail),
        }
    }
}

impl ForDrive for AccountTrouble {
    fn say(&self, f: &mut fmt::Formatter<'_>, drive: DriveKind) -> fmt::Result {
        match self {
            AccountTrouble::SignIn(refused) => refused.say(f, drive),
            AccountTrouble::Grant { request, failure } => say_grant_failure(f, *request, failure, drive),
            AccountTrouble::AppRegistration(failure) => failure.say(f, drive),
            AccountTrouble::ProfileNotRead { detail } => write!(f, "Could not load account info: {detail}"),
            AccountTrouble::NotSignedOut { detail } => write!(f, "This drive is still signed in: its sign-in could not be deleted ({detail}). Sign out again."),
            AccountTrouble::StoredSignInLost => write!(f, "The stored sign-in was lost. Sign in again."),
            AccountTrouble::Token { detail } => write!(f, "{detail}"),
        }
    }
}

/// `LastError` of an account that runs read-only against what `config.toml` says.
impl ForDrive for ModeNote {
    fn say(&self, f: &mut fmt::Formatter<'_>, drive: DriveKind) -> fmt::Result {
        match self {
            ModeNote::WiderGrant(granted) => match drive {
                DriveKind::OneDrive => write!(
                    f,
                    "Microsoft answered a request for read-only access with a token that can also change files ({granted}); \
                     K1Drive uses it to read only. The consent stays with Microsoft until it is revoked at \
                     https://account.live.com/consent/Manage"
                ),
                // A library is an organization's, whose administrator may have given the consent.
                DriveKind::SharePoint => write!(
                    f,
                    "Microsoft answered a request for read-only access with a token that can also change files ({granted}); \
                     K1Drive uses it to read only. The consent stays with Microsoft until you or your organization's \
                     administrator revokes it"
                ),
                // Google keeps a grant whole at a refresh (limitations log F311).
                DriveKind::GoogleDrive => write!(
                    f,
                    "Google keeps this account's permission to change files ({granted}) after the switch to read-only; \
                     K1Drive uses it to read only. The access stays with Google until it is removed at \
                     https://myaccount.google.com/connections"
                ),
            },
            ModeNote::WritesRefused(refusal) => refusal.say(f, drive),
        }
    }
}

/// Why the account may not write, as `LastError` says it ([`ModeNote::WritesRefused`]).
impl ForDrive for WritesRefusal {
    fn say(&self, f: &mut fmt::Formatter<'_>, drive: DriveKind) -> fmt::Result {
        let (name, drive) = (drive.name(), drive_of(drive));
        match self {
            WritesRefusal::ConfigUnreadable => write!(f, "config.toml cannot be read now, so this account runs read-only until it can"),
            WritesRefusal::NoDriveRecorded => write!(
                f,
                "config.toml sets this account to read-write, but records no {drive} for it; it runs read-only until \
                 a sign-in records one"
            ),
            WritesRefusal::DriveMismatch { live, recorded } => write!(
                f,
                "this account's sign-in reaches the {drive} {live}, but config.toml records drive {recorded} for it; \
                 it runs read-only until the two agree"
            ),
            WritesRefusal::SignInToWrite => write!(
                f,
                "Changes made here are not uploaded: this account's sign-in does not allow K1Drive to change files in \
                 {name}. Switch it to read-write again to sign in with that permission."
            ),
            WritesRefusal::DriveNotSeen => write!(
                f,
                "config.toml sets this account to read-write, but which {name} its sign-in reaches has not been checked \
                 yet; it runs read-only until it is"
            ),
            WritesRefusal::Library(reason) => f.write_str(library_text(*reason)),
        }
    }
}

/// Why the account whose drive is `drive` may not write, as the upload queue's note says it after
/// "nothing is uploaded: ".
pub(crate) fn say_writes_refusal(refusal: &WritesRefusal, drive: DriveKind) -> String {
    match refusal {
        WritesRefusal::ConfigUnreadable => "config.toml cannot be read".to_owned(),
        WritesRefusal::NoDriveRecorded => "config.toml records no drive for the account".to_owned(),
        WritesRefusal::DriveNotSeen => format!("which {} the account's sign-in reaches has not been seen yet", drive_of(drive)),
        WritesRefusal::DriveMismatch { live, recorded } => {
            format!("the account's token was last seen to reach drive {live:?}, not drive {recorded:?}, which config.toml records")
        }
        WritesRefusal::SignInToWrite => "the account's sign-in does not allow changes".to_owned(),
        WritesRefusal::Library(reason) => library_text(*reason).to_owned(),
    }
}

/// Why a SharePoint library takes no changes.
fn library_text(reason: LibraryReadOnly) -> &'static str {
    match reason {
        LibraryReadOnly::ViewOnly => "you can only view the library",
        LibraryReadOnly::CheckOut => "the library requires check-out",
        LibraryReadOnly::Approval => "the library requires approval of every change",
        LibraryReadOnly::Drafts => "the library hides drafts from its readers",
        LibraryReadOnly::WritesNotGranted => "K1Drive is not allowed to change the library yet",
        LibraryReadOnly::NotChecked => "whether the library takes changes has not been checked yet",
        LibraryReadOnly::NotSaid => "SharePoint does not say whether the library takes changes",
    }
}

#[cfg(test)]
mod tests;
