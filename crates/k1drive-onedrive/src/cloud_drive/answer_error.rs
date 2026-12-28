//! Graph's answers as the cloud's errors: what a failed read ([`read_error`]) and a failed
//! write ([`write_error`]) leave the daemon to do.
//!
//! **State owned:** none: pure functions.
//!
//! **Answers for:** which answer says nothing of whether a request reached OneDrive
//! (`CloudError::Transient`: no answer, one that cannot be read, a `408`, a `5xx`; for a
//! read also a `429` or `503` that kept coming, and a token Graph rejects again after a
//! renewal, which passes and says nothing of the item) and which says for certain that it
//! changed nothing (`CloudError::Failed`: any other `4xx`; for a write also a `401`; for a
//! read a link or an answer that cannot be followed, which asked again fails the same).
//!
//! A read of a shared folder says two answers more ([`folder_read_error`]): a `403` is the person's
//! right to it (`CloudError::Forbidden`), and Graph's `notSupported` or a `501` is a drive that
//! lists no folder's changes (`CloudError::Unsupported`). A read of a library as a whole says the
//! first of them too ([`drive_read_error`]).
//!
//! **Tested without the rest**, a table each:
// test: a_failed_read_is_the_cloud_error_of_its_answer
// test: a_failed_read_of_a_shared_folder_says_its_right_and_a_feed_the_drive_has_not
// test: a_library_that_is_refused_as_a_whole_is_the_persons_right_to_it
// test: a_failed_write_is_the_cloud_error_of_its_answer

use k1drive_cloud::CloudError;

use super::DriveKind;
use crate::drive::{Detail, DriveError, WriteError};

/// What a read that failed with `error` leaves.
pub(crate) fn read_error(error: DriveError) -> CloudError {
    match error {
        DriveError::SignedOut => CloudError::SignedOut,
        DriveError::NotFound => CloudError::NotFound,
        DriveError::ResyncRequired | DriveError::ResyncUpload => CloudError::ChangeFeedExpired,
        DriveError::UrlExpired => CloudError::Transient(error.to_string()),
        DriveError::Transient(detail) => CloudError::Transient(detail.message),
        DriveError::PartNotRead(why) => CloudError::UploadPartNotRead(why),
        DriveError::Failed(detail) => match detail.status.map(|status| status.code()) {
            Some(401 | 408 | 429) => CloudError::Transient(detail.message),
            Some(code) if (500..600).contains(&code) => CloudError::Transient(detail.message),
            _ => CloudError::Failed(detail.message),
        },
    }
}

/// What a read of a shared folder, its changes or its rights, that failed with `error` leaves:
/// as [`read_error`], but for a `403`, which is the person's right to it, and Graph's
/// `notSupported` or a `501`, a drive that does not list a folder's changes.
///
/// A share that ended answers `404`, `CloudError::NotFound`, not `403` (measured on a personal test
/// account, 2026-12-18): the owner removed the link the folder was shared by, the shortcut stayed
/// with its target, and the account's delta said nothing. Shared again, by another link, the
/// folder read again through the same shortcut.
pub(crate) fn folder_read_error(error: DriveError) -> CloudError {
    let status = error.status().map(|status| status.code());
    match (status, error.code()) {
        (Some(403), _) => CloudError::Forbidden,
        (Some(501), _) | (_, Some("notSupported")) => CloudError::Unsupported,
        _ => read_error(error),
    }
}

/// What a read of the drive as a whole, which drive it is or its changes, that failed with `error`
/// leaves: as [`read_error`], but for a `403` of a SharePoint library, which is the person's right
/// to it. Nobody is refused a OneDrive of their own.
pub(crate) fn drive_read_error(error: DriveError, kind: DriveKind) -> CloudError {
    match (error.status().map(|status| status.code()), kind) {
        (Some(403), DriveKind::Library) => CloudError::Forbidden,
        _ => read_error(error),
    }
}

/// What a write that failed with `error` leaves.
pub(crate) fn write_error(error: WriteError) -> CloudError {
    match error {
        WriteError::Changed => CloudError::ItemChanged,
        WriteError::NameExists => CloudError::NameTaken,
        WriteError::NotFound => CloudError::NotFound,
        WriteError::SessionGone => CloudError::UploadSessionEnded,
        WriteError::QuotaExceeded => CloudError::NoSpace,
        WriteError::Throttled { retry_after } => CloudError::Throttled { retry_after },
        WriteError::Locked => CloudError::Locked,
        WriteError::Forbidden => CloudError::Forbidden,
        WriteError::TooLarge => CloudError::TooLarge,
        WriteError::Refused(detail) => CloudError::Refused(detail.message),
        WriteError::SignedOut => CloudError::SignedOut,
        WriteError::PartNotRead(why) => CloudError::UploadPartNotRead(why),
        WriteError::Transient(detail) | WriteError::Failed(detail) => answered_write(detail),
    }
}

/// A write's answer of no case of its own: certain when Graph answered a `4xx` other than a
/// `408`, lost otherwise.
fn answered_write(detail: Detail) -> CloudError {
    match detail.status {
        Some(status) if status.is_client_error() && status.code() != 408 => CloudError::Failed(detail.message),
        _ => CloudError::Transient(detail.message),
    }
}

#[cfg(test)]
mod tests;
