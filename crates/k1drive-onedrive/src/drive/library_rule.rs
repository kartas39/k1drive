//! What the person may do in a SharePoint library, or in a folder of one, and the settings of the
//! library that keep a file sent to it from the others: obligatory check-out, content approval, and
//! drafts its readers do not see (#70). Graph has none of these, so SharePoint's own API is asked
//! (`_api`), with a token for its host, for all in one request; Graph says which site and which
//! list the library is, and which row of the list a folder is.
//!
//! The rights are the effective ones, whoever they were given to, the person or a group
//! (`EffectiveBasePermissions`). A folder may have others than its library.
//!
//! **State owned:** none.
//!
//! **Answers for:** a throttle of the site is not waited out: the listing that asks goes on, and
//! asks again with its next cycle. No message names the site.
//!
//! **Tested without the rest** (wiremock):
// test: each_setting_that_hides_what_is_sent_is_a_rule
// test: who_may_not_add_or_not_change_files_may_only_view
// test: a_folders_rights_are_its_own_and_the_settings_its_librarys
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

/// The rights to add an item to a list and to change one, in the low half of SharePoint's mask
/// (MS-WSSFO3, "WSS Rights Mask"). Who has both and may not delete syncs both ways, and each removal
/// is refused by itself.
const ADD_ITEMS: u64 = 0x2;
const EDIT_ITEMS: u64 = 0x4;

/// What is asked of a library beside the rights.
const SETTINGS: [&str; 4] = ["ForceCheckout", "EnableModeration", "EnableMinorVersions", "DraftVersionVisibility"];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LibraryBody {
    /// A drive's are `sharePointIds` and an item's `sharepointIds`.
    #[serde(alias = "sharepointIds")]
    share_point_ids: Option<SharePointIdsBody>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SharePointIdsBody {
    list_id: Option<String>,
    site_url: Option<String>,
    list_item_id: Option<String>,
}

/// The site a library is in, which of its lists it is, and the row of it that a folder in the
/// library is: none for the library itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharePointIds {
    list_id: String,
    site_url: Url,
    list_item_id: Option<String>,
}

/// The person's effective rights, as SharePoint gives them: two halves of a mask, each a number in
/// text.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Rights {
    low: String,
}

/// The answer about a library: its settings and the rights in it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ListBody {
    effective_base_permissions: Rights,
    #[serde(flatten)]
    settings: ListSettings,
}

/// The answer about a folder in a library: the rights in it, and the library's settings.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ListItemBody {
    effective_base_permissions: Rights,
    parent_list: ListSettings,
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

/// Whether who has `rights` may not add files, or not change them; `None` for rights that are no
/// number.
fn may_only_view(rights: &Rights) -> Option<bool> {
    let mask: u64 = rights.low.parse().ok()?;
    Some(mask & ADD_ITEMS == 0 || mask & EDIT_ITEMS == 0)
}

/// The rule of a place with `rights` in a library of `settings`: to who may only view it nothing
/// else matters. `None` for rights that cannot be read.
fn decide_rule_of_place(rights: &Rights, settings: ListSettings) -> Option<Option<LibraryReadOnly>> {
    Some(if may_only_view(rights)? { Some(LibraryReadOnly::ViewOnly) } else { decide_library_rule(settings) })
}

/// The address of the settings of the list `ids` names and of the rights in it, or in the folder of
/// it that `ids` names.
fn rule_url(ids: &SharePointIds) -> Option<Url> {
    let mut url = ids.site_url.clone();
    url.path_segments_mut().ok()?.pop_if_empty().extend(["_api", "web", &format!("lists(guid'{}')", ids.list_id)]);
    let query = match &ids.list_item_id {
        None => format!("$select={},EffectiveBasePermissions", SETTINGS.join(",")),
        Some(item) => {
            url.path_segments_mut().ok()?.push(&format!("items({item})"));
            format!("$select=EffectiveBasePermissions,{}&$expand=ParentList", SETTINGS.map(|setting| format!("ParentList/{setting}")).join(","))
        }
    };
    url.set_query(Some(&query));
    Some(url)
}

impl DriveClient {
    /// Which list of which site this client's drive is; with `folder`, which row of the list that
    /// is too. A library's root is no row of it.
    pub async fn share_point_ids(&self, folder: Option<&str>) -> Result<SharePointIds, DriveError> {
        let url = match folder {
            None => self.drive_url(&[], Some("$select=sharePointIds"))?,
            Some(folder) => self.drive_url(&["items", folder], Some("$select=sharepointIds"))?,
        };
        let body: LibraryBody = self.get_json(url).await?;
        let ids = body.share_point_ids.and_then(|ids| Some(SharePointIds { list_id: ids.list_id?, site_url: Url::parse(&ids.site_url?).ok()?, list_item_id: ids.list_item_id }));
        ids.ok_or_else(|| DriveError::Failed("Graph names no site and list of the library".into()))
    }

    /// Why the library `ids` names, or the folder in it, is not to be written to; `None` when it
    /// takes changes.
    pub async fn library_rule(&self, ids: &SharePointIds) -> Result<Option<LibraryReadOnly>, LibraryRuleUnread> {
        // The site's name is for nobody's log.
        let (Some(url), Some(site)) = (rule_url(ids), ids.site_url.host_str()) else {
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
        let not_said = || LibraryRuleUnread::NotSaid("SharePoint's answer has no settings of the library, or no rights in it".into());
        let (rights, settings) = match ids.list_item_id {
            None => read_json(answer).await.map(|body: ListBody| (body.effective_base_permissions, body.settings)),
            Some(_) => read_json(answer).await.map(|body: ListItemBody| (body.effective_base_permissions, body.parent_list)),
        }
        .map_err(|_| not_said())?;
        decide_rule_of_place(&rights, settings).ok_or_else(not_said)
    }
}

#[cfg(test)]
mod tests;
