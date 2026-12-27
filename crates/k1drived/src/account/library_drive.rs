//! A SharePoint document library as the drive its folder shows ([`LibraryDrive`], #70): the folder
//! asks it as an account's own folder asks the account (`super::folder_drive`).
//!
//! The sign-in and the mode are the account's. A library is read while the account has the consent
//! to reach all files for the mode it runs in (`all_files_consent`): without it, as after
//! a sign-out and a sign-in, or a switch of mode, that the person did not allow it again, nothing
//! is sent to the library and none of its files downloaded by the plan. Its folder then waits, with
//! its files as they are, until it is given again; its listing is still asked for, and refused.
//! What is unsent in it counts with what is unsent in the account's own when the account is to
//! turn read-only. Its drive is the library's, and its quota is the one read of that drive.
//!
//! **State owned:** the library's quota, for the life of the daemon: it is read again at each start
//! of the folder's sync. Whether the library may be read and changed is worked out from the
//! account's state each time it is asked ([`decide_library_availability`]).
//!
//! **Tested without the rest**, a test per case:
// test: a_library_is_read_while_its_account_has_the_consent_to_reach_all_files
// test: a_library_has_its_accounts_mode_and_its_own_drive
// test: a_refusal_about_the_accounts_own_drive_is_not_said_of_a_library

use super::all_files_consent::AllFilesConsent;
use super::folder_drive::{decide_own_drive_availability, DriveAvailability, DriveAvailabilityWatch, FolderDrive, ReadRefusal};
use super::state::WritesRefusal;
use super::*;
use crate::config::LibraryConfig;

/// A library of an account, as its folder asks it.
pub(crate) struct LibraryDrive {
    /// The account that reaches it.
    account: Arc<AccountService>,
    /// The library's id, which its folder's counts are told under.
    id: AccountId,
    /// `None` only for a library of a file edited by hand, which is held back.
    drive: Option<DriveId>,
    quota: Quota,
    span: tracing::Span,
}

impl LibraryDrive {
    /// `library` of `account`.
    pub(crate) fn new(account: &Arc<AccountService>, library: &LibraryConfig) -> Arc<Self> {
        let span = k1drive_logging::account_span(&library.label());
        Arc::new(Self { account: Arc::clone(account), id: library.id.clone(), drive: library.drive_id.clone(), quota: Quota::of_its_own(), span })
    }
}

impl FolderDrive for LibraryDrive {
    fn availability(&self) -> DriveAvailability {
        decide_library_availability(&self.account.state().get(), self.drive.as_ref())
    }

    fn changes(&self) -> DriveAvailabilityWatch {
        self.account.changes()
    }

    fn quota(&self) -> Quota {
        self.quota.clone()
    }

    /// Said in the log alone: the client asks for the library's drive by its id, so another one
    /// that answers is nothing the account's sign-in can be at fault for. Told to the account, it
    /// would turn every folder of the account read-only.
    fn drive_seen(&self, drive: &str) {
        tracing::warn!(parent: &self.span, "SharePoint answered with the drive {drive}, which is not the library's");
    }

    fn tell_unsent_count(&self, unsent: u64) {
        self.account.tell_unsent_count_of(&self.id, unsent);
    }

    fn span(&self) -> tracing::Span {
        self.span.clone()
    }
}

/// What `account`'s state says of a library of its, whose drive is `drive`. Pure.
fn decide_library_availability(account: &AccountSnapshot, drive: Option<&DriveId>) -> DriveAvailability {
    let own = decide_own_drive_availability(account);
    DriveAvailability {
        read_refusal: own.read_refusal.or(match account.all_files_consent {
            AllFilesConsent::Given => None,
            AllFilesConsent::NotKnown => Some(ReadRefusal::ConsentNotKnown),
            // An account that needs none has no library: only a file edited by hand says so.
            AllFilesConsent::NotGiven | AllFilesConsent::NotNeeded => Some(ReadRefusal::ConsentMissing),
        }),
        writes_refusal: own.writes_refusal.filter(is_of_every_drive),
        live_drive: drive.cloned(),
        ..own
    }
}

/// Whether `refusal`, which the account worked out for its own drive, holds for its libraries as
/// well. One about which drive the sign-in reaches does not: a library is asked by its own id. The
/// account is read-only then all the same, and so is the library's folder, which says that.
fn is_of_every_drive(refusal: &WritesRefusal) -> bool {
    match refusal {
        WritesRefusal::ConfigUnreadable | WritesRefusal::SignInToWrite => true,
        WritesRefusal::NoDriveRecorded | WritesRefusal::DriveMismatch { .. } | WritesRefusal::DriveNotSeen => false,
    }
}

#[cfg(test)]
mod tests;
