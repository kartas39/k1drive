//! The settings of a SharePoint library that keep a file sent to it from the others: obligatory
//! check-out, content approval, and drafts its readers do not see (#70). Graph has none of them,
//! so SharePoint's own API is asked (`_api`), with a token for its host; Graph says which site and
//! which list the library is.
//!
//! **State owned:** none.
//!
//! **Answers for:** a throttle of the site is not waited out: the listing that asks goes on, and
//! asks again with its next cycle. No message names the site.
//!
//! **Tested without the rest** (wiremock):
// test: each_setting_that_hides_what_is_sent_is_a_rule
// test: a_librarys_settings_are_asked_of_its_site_with_the_sites_token
// test: a_drive_that_names_no_site_is_no_failure_that_passes
// test: an_answer_with_no_settings_is_not_said_and_a_failure_is_no_answer

use k1drive_cloud::{LibraryReadOnly, LibraryRuleUnread};
use k1drive_proxy::json_answer::read_json;
use reqwest::header;
use serde::Deserialize;
use url::Url;

use super::error::{classify, Kind};
use super::send::{Auth, Bound, Throttle};
use super::{DriveClient, DriveError, Status, API_TIMEOUT};

/// `DraftVersionVisibility` of a library whose drafts every reader sees; `1` is for who may edit, `2` for who may
/// approve.
const DRAFTS_FOR_READERS: i64 = 0;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LibraryBody {
    share_point_ids: Option<SharePointIdsBody>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SharePointIdsBody {
    list_id: Option<String>,
    site_url: Option<String>,
}

/// The site a library is in, and which of its lists it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharePointIds {
    list_id: String,
    site_url: Url,
}

/// A library's settings, as SharePoint names them. An answer that lacks one says nothing.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ListSettings {
    force_checkout: bool,
    enable_moderation: bool,
    enable_minor_versions: bool,
    draft_version_visibility: i64,
}

/// What `settings` ask of a change, if anything keeps it from the others. Without minor versions
/// there is no draft to hide.
fn decide_library_rule(settings: ListSettings) -> Option<LibraryReadOnly> {
    if settings.force_checkout {
        Some(LibraryReadOnly::CheckOut)
    } else if settings.enable_moderation {
        Some(LibraryReadOnly::Approval)
    } else {
        (settings.enable_minor_versions && settings.draft_version_visibility != DRAFTS_FOR_READERS).then_some(LibraryReadOnly::Drafts)
    }
}

/// The address of the settings of the list `ids` names.
fn settings_url(ids: &SharePointIds) -> Option<Url> {
    let mut url = ids.site_url.clone();
    url.path_segments_mut().ok()?.pop_if_empty().extend(["_api", "web", &format!("lists(guid'{}')", ids.list_id)]);
    url.set_query(Some("$select=ForceCheckout,EnableModeration,EnableMinorVersions,DraftVersionVisibility"));
    Some(url)
}

impl DriveClient {
    /// Which list of which site this client's drive is.
    pub async fn share_point_ids(&self) -> Result<SharePointIds, DriveError> {
        let body: LibraryBody = self.get_json(self.drive_url(&[], Some("$select=sharePointIds"))?).await?;
        let ids = body.share_point_ids.and_then(|ids| Some(SharePointIds { list_id: ids.list_id?, site_url: Url::parse(&ids.site_url?).ok()? }));
        ids.ok_or_else(|| DriveError::Failed("Graph names no site and list of the library".into()))
    }

    /// Why the library `ids` names is not to be written to; `None` when it takes changes.
    pub async fn library_rule(&self, ids: &SharePointIds) -> Result<Option<LibraryReadOnly>, LibraryRuleUnread> {
        // The site's name is for nobody's log.
        let (Some(url), Some(site)) = (settings_url(ids), ids.site_url.host_str()) else {
            return Err(LibraryRuleUnread::NotSaid("the site's address is no web address".into()));
        };
        let answer = self
            .send(&url, Auth::Link, Throttle::Return, Bound::Whole(API_TIMEOUT), |client| {
                client.get(url.clone()).header(header::ACCEPT, "application/json;odata=nometadata")
            })
            .await
            .map_err(|error| LibraryRuleUnread::Unanswered(error.to_string().replace(site, "the site's host")))?;
        let status = Status::of(&answer);
        if !status.is_success() {
            let said = format!("SharePoint answered {status}");
            let is_passing = status.is_server_error() || classify(status, "") == Kind::Throttled;
            return Err(if is_passing { LibraryRuleUnread::Unanswered(said) } else { LibraryRuleUnread::NotSaid(said) });
        }
        let settings = read_json(answer).await.map_err(|_| LibraryRuleUnread::NotSaid("SharePoint's answer has no settings of the library".into()))?;
        Ok(decide_library_rule(settings))
    }
}

#[cfg(test)]
mod tests;
