//! The Drive API's revisions of a file's content: every one Google lists
//! ([`DriveApiClient::list_revisions`]), one of them ([`DriveApiClient::get_revision`]), and its
//! bytes from an offset ([`DriveApiClient::download_revision`]). Reads all, so they wait out
//! Google's asking to wait ([`Throttle::Wait`](super::Throttle::Wait)), and work with `drive.readonly`.
//!
//! Google says it gives out only a revision marked Keep Forever
//! (<https://developers.google.com/workspace/drive/api/guides/manage-revisions>), and otherwise
//! answers `403 downloadRestrictedForRevision`. On 2026-12-20 a revision seconds old was given out
//! with no mark, whole and by a `Range` (`206`); an old one was not measured. K1Drive marks none:
//! the mark cannot be taken off, and it takes the person's storage. The refusal is said as the
//! person's step (`cloud_drive::answer_error`).
//!
//! **State owned:** none.
//!
//! **Tested without the rest:** through `GoogleDrive`'s tests of the restore.

use super::file_resource::{RevisionList, RevisionResource, REVISION_FIELDS};
use super::reads::{Download, PAGE_SIZE};
use super::{ApiError, DriveApiClient};

impl DriveApiClient {
    /// Every revision Google lists of the file `id`, every page, in the order it gives. Google
    /// documents no order; on 2026-12-20 it was that of `modifiedTime`, oldest first. It may
    /// leave out older revisions of a file with a long history.
    pub async fn list_revisions(&self, id: &str) -> Result<Vec<RevisionResource>, ApiError> {
        let (mut revisions, mut token) = (Vec::new(), None::<String>);
        loop {
            let mut url = self.api_url(&["files", id, "revisions"]);
            {
                let mut pairs = url.query_pairs_mut();
                pairs.append_pair("pageSize", &PAGE_SIZE.to_string()).append_pair("fields", &format!("nextPageToken,revisions({REVISION_FIELDS})"));
                if let Some(token) = token.as_deref() {
                    pairs.append_pair("pageToken", token);
                }
            }
            let page: RevisionList = self.get_json(&url).await?;
            revisions.extend(page.revisions);
            match page.next_page_token {
                Some(next) => token = Some(next),
                None => return Ok(revisions),
            }
        }
    }

    /// The revision `revision` of the file `id`, with [`REVISION_FIELDS`].
    pub async fn get_revision(&self, id: &str, revision: &str) -> Result<RevisionResource, ApiError> {
        let mut url = self.api_url(&["files", id, "revisions", revision]);
        url.query_pairs_mut().append_pair("fields", REVISION_FIELDS);
        self.get_json(&url).await
    }

    /// The bytes of the revision `revision` of the file `id`, from `from` up to `end` (not
    /// included).
    pub async fn download_revision(&self, id: &str, revision: &str, from: u64, end: u64) -> Result<Download, ApiError> {
        let mut url = self.api_url(&["files", id, "revisions", revision]);
        url.query_pairs_mut().append_pair("alt", "media");
        self.download_from(url, from, Some(end)).await
    }
}
