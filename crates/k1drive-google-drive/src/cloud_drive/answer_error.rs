//! What a Drive API request that failed is, by what the daemon does next:
//! [`to_cloud_error`]. A refusal of the change feed, a session's end and a create with
//! an id already made are their callers' to read first.
//!
//! **State owned:** none: a pure function.
//!
//! **Tested without the rest:**
// test: each_answer_of_google_is_its_cloud_error

use k1drive_cloud::CloudError;

use crate::drive_api::ApiError;

/// What the account's sign-in and every request is refused with while the Drive API is not
/// enabled in the Google Cloud project of the account's OAuth client (`accessNotConfigured`):
/// the person's own step, which Personal mode does not take for them.
pub(crate) const API_NOT_ENABLED: &str = "the Google Drive API is not enabled in the Google Cloud project of this app registration: \
     enable it in Google Cloud's console (APIs & Services, Library, Google Drive API), in the project the OAuth client is in";

/// What a restore of a revision Google gives out only marked Keep Forever is refused with
/// (`403 downloadRestrictedForRevision`): the person's step, which K1Drive does not take for
/// them (`drive_api::revisions`).
pub(crate) const REVISION_NOT_GIVEN: &str = "Google Drive gives out this version only when it is marked Keep forever. Mark it in Google Drive on the web, then restore it here.";

/// The cloud error of `error`. A `401` after the token's renewal says nothing for certain of
/// the token, as OneDrive's; Google refuses no name taken, so nothing is `NameTaken`. A create, a
/// rename or a move sent a moment before a listing brings another item of that name makes two in
/// Drive, which the listing's end shows apart (`k1drive-tree`'s `duplicate_numbers`). No read of
/// the directory is made before each write: it would narrow that moment, not close it.
pub(crate) fn to_cloud_error(error: ApiError) -> CloudError {
    let refusal = match error {
        ApiError::SignedOut => return CloudError::SignedOut,
        ApiError::Transient(message) => return CloudError::Transient(message),
        ApiError::PartNotRead(why) => return CloudError::UploadPartNotRead(why),
        ApiError::Answered(refusal) => refusal,
    };
    match (refusal.status, refusal.reason.as_str()) {
        _ if refusal.is_wait() => CloudError::Throttled { retry_after: refusal.retry_after },
        (403, "storageQuotaExceeded" | "quotaExceeded") => CloudError::NoSpace,
        (403, "accessNotConfigured") => CloudError::Failed(API_NOT_ENABLED.to_owned()),
        // The guide's heading spells the reason so, its sample answer the other way.
        (403, "downloadRestrictedForRevision" | "download_restricted_for_revision") => CloudError::Failed(REVISION_NOT_GIVEN.to_owned()),
        (403, _) => CloudError::Forbidden,
        (404, _) => CloudError::NotFound,
        (400, _) => CloudError::Refused(refusal.message),
        (401, _) | (408, _) | (500..=599, _) => CloudError::Transient(format!("Google Drive answered {}: {}", refusal.status, refusal.message)),
        _ => CloudError::Failed(format!("Google Drive answered {}: {}", refusal.status, refusal.message)),
    }
}

#[cfg(test)]
mod tests;
