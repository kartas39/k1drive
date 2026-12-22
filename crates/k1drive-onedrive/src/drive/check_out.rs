//! Microsoft Graph's drive API, a file checked out of a SharePoint library: whether a file is,
//! and checking it in. A library that requires check-out leaves a file sent to it checked out,
//! with no sign of it in the upload's answer, and other people do not see the new content until
//! it is checked in (measured 2026-12-18, #70).
//!
//! Whether a file is checked out (`publication.level`) is told only when it is asked for by
//! name. That is a read, and waits out a throttle ([`Throttle::Wait`]). The check-in is a write;
//! Graph documents no guard for it.
//!
//! **Tested without the rest** (wiremock):
// test: a_file_is_checked_out_only_at_that_level
// test: a_check_in_publishes_the_file_and_answers_what_sharepoint_said

use serde::Deserialize;
use serde_json::json;

use super::send::{Auth, Bound, Throttle};
use super::write::{done, WriteError};
use super::{DriveClient, DriveError, API_TIMEOUT};

/// The level of a file that is checked out; the others are `draft` and `published`.
const CHECKED_OUT: &str = "checkout";

#[derive(Deserialize)]
struct PublicationBody {
    #[serde(default)]
    publication: Option<Publication>,
}

#[derive(Deserialize)]
struct Publication {
    #[serde(default)]
    level: Option<String>,
}

impl DriveClient {
    /// Whether the file `id` is checked out, by this account or another. An answer that does
    /// not say is no.
    pub async fn is_checked_out(&self, id: &str) -> Result<bool, DriveError> {
        let body: PublicationBody = self.get_json(self.drive_url(&["items", id], Some("$select=id,publication"))?).await?;
        Ok(body.publication.and_then(|publication| publication.level).as_deref() == Some(CHECKED_OUT))
    }

    /// Checks the file `id` in, as its published version. The answer says nothing of the file,
    /// whose tags may be others now.
    pub async fn check_in(&self, id: &str) -> Result<(), WriteError> {
        let url = self.item_url(id, Some("checkin"))?;
        let body = json!({ "checkInAs": "published" });
        let response = self.send(&url, Auth::Account, Throttle::Return, Bound::Whole(API_TIMEOUT), |client| client.post(url.clone()).json(&body)).await?;
        done(response).await
    }
}

#[cfg(test)]
mod tests;
