use std::sync::Arc;

use serde_json::{json, Value};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::super::tests::{client_with_sites, SiteTokens};
use super::*;

fn settings(check_out: bool, approval: bool, minor_versions: bool, drafts: i64) -> ListSettings {
    ListSettings { force_checkout: check_out, enable_moderation: approval, enable_minor_versions: minor_versions, draft_version_visibility: drafts }
}

#[test]
fn each_setting_that_hides_what_is_sent_is_a_rule() {
    use LibraryReadOnly::{Approval, CheckOut, Drafts};
    for (settings, rule) in [
        (settings(false, false, false, 0), None),
        (settings(true, false, false, 0), Some(CheckOut)),
        (settings(false, true, false, 0), Some(Approval)),
        (settings(false, false, true, 1), Some(Drafts)),
        (settings(false, false, true, 2), Some(Drafts)),
        (settings(false, false, true, 0), None),
        // No minor versions: there is no draft, whatever the setting left says.
        (settings(false, false, false, 1), None),
        // Several at once: what a person would meet first.
        (settings(true, true, true, 2), Some(CheckOut)),
        (settings(false, true, true, 2), Some(Approval)),
    ] {
        assert_eq!(decide_library_rule(settings), rule, "{settings:?}");
    }
}

fn client(server: &MockServer) -> DriveClient {
    client_with_sites(server, &Arc::new(SiteTokens::default()))
}

fn ids(server: &MockServer) -> SharePointIds {
    SharePointIds { list_id: "4F".into(), site_url: Url::parse(&format!("{}/site/Marketing", server.uri())).unwrap(), list_item_id: None }
}

/// Every right of who may edit, as a test tenant gave them (2026-12-28).
const EVERY_RIGHT: &str = "1010539519";

/// The answer about a library that asks for nothing.
fn plain_settings() -> Value {
    json!({"ForceCheckout": false, "EnableModeration": false, "EnableMinorVersions": false, "DraftVersionVisibility": 0})
}

/// `body` with the rights `low`.
fn with_rights(mut body: Value, low: &str) -> Value {
    body["EffectiveBasePermissions"] = json!({"High": "66224", "Low": low});
    body
}

#[test]
fn who_may_not_add_or_not_change_files_may_only_view() {
    let rule = |low: &str, settings: ListSettings| read_writing_rights(&Rights { low: low.into() }, true).map(|writing| decide_rule_of_place(writing, settings));
    let plain = settings(false, false, false, 0);
    assert_eq!(rule(EVERY_RIGHT, plain), Some(None));
    // View, add, edit and delete are the bits 1, 2, 4 and 8.
    assert_eq!(rule("7", plain), Some(None), "who may not delete still adds and changes");
    for low in ["0", "1", "3", "5", "9"] {
        assert_eq!(rule(low, plain), Some(Some(LibraryReadOnly::ViewOnly)), "{low}");
    }
    assert_eq!(rule("1", settings(true, true, true, 2)), Some(Some(LibraryReadOnly::ViewOnly)), "the owner's rules are for who may edit");
    assert_eq!(rule("15", settings(true, false, false, 0)), Some(Some(LibraryReadOnly::CheckOut)));
    assert_eq!(rule("many", plain), None);
}

#[test]
fn rights_that_lack_writing_say_nothing_of_the_person_while_the_token_may_not_write() {
    let rule = |low: &str, settings: ListSettings| read_writing_rights(&Rights { low: low.into() }, false).map(|writing| decide_rule_of_place(writing, settings));
    let plain = settings(false, false, false, 0);
    for low in ["0", "1", "3", "5"] {
        assert_eq!(rule(low, plain), Some(Some(LibraryReadOnly::WritesNotGranted)), "{low}");
    }
    assert_eq!(rule("1", settings(false, true, false, 0)), Some(Some(LibraryReadOnly::Approval)), "the owner's rules do not hang on the token");
    assert_eq!(rule(EVERY_RIGHT, plain), Some(None), "SharePoint names the rights all the same");
    assert_eq!(rule("many", plain), None);
}

#[tokio::test]
async fn the_scope_of_the_sites_token_says_whether_its_rights_count() {
    let server = MockServer::start().await;
    Mock::given(method("GET")).and(path("/site/Marketing/_api/web/lists(guid'4F')"))
        .respond_with(ResponseTemplate::new(200).set_body_json(with_rights(plain_settings(), "1")))
        .mount(&server).await;
    let tokens = Arc::new(SiteTokens::default());
    let drive = client_with_sites(&server, &tokens);
    for (is_reading_alone, rule) in [(true, LibraryReadOnly::WritesNotGranted), (false, LibraryReadOnly::ViewOnly)] {
        tokens.is_reading_alone.store(is_reading_alone, std::sync::atomic::Ordering::SeqCst);
        let writing = WritingRights { can_add: false, can_edit: false, may_token_write: !is_reading_alone };
        assert_eq!(drive.library_rule(&ids(&server)).await, Ok(LibraryAnswer { rule: Some(rule), writing }));
    }
}

/// A folder in a library, as a shortcut to it names it: Graph says which row of the list it is, and
/// one request has the rights in the folder and the settings of the library. The library's root,
/// which a shortcut to a whole library names, is no row, and is asked as the library is.
#[tokio::test]
async fn a_folders_rights_are_its_own_and_the_settings_its_librarys() {
    let server = MockServer::start().await;
    let site = format!("{}/site/Marketing", server.uri());
    for (item, row) in [("F", json!({"listId": "4F", "siteUrl": site, "listItemId": "12"})), ("R", json!({"listId": "4F", "siteUrl": site}))] {
        Mock::given(method("GET")).and(path(format!("/me/drive/items/{item}"))).and(query_param("$select", "sharepointIds"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"sharepointIds": row})))
            .mount(&server).await;
    }
    let of_folder = with_rights(json!({"ParentList": {"ForceCheckout": true, "EnableModeration": false, "EnableMinorVersions": false, "DraftVersionVisibility": 0}}), EVERY_RIGHT);
    Mock::given(method("GET")).and(path("/site/Marketing/_api/web/lists(guid'4F')/items(12)")).and(query_param("$expand", "ParentList"))
        .respond_with(ResponseTemplate::new(200).set_body_json(of_folder))
        .mount(&server).await;
    Mock::given(method("GET")).and(path("/site/Marketing/_api/web/lists(guid'4F')"))
        .respond_with(ResponseTemplate::new(200).set_body_json(with_rights(plain_settings(), "1")))
        .mount(&server).await;
    let drive = client(&server);
    let folder = drive.share_point_ids(Some("F")).await.unwrap();
    assert_eq!(drive.library_rule(&folder).await.map(|answer| answer.rule), Ok(Some(LibraryReadOnly::CheckOut)));
    let root = drive.share_point_ids(Some("R")).await.unwrap();
    assert_eq!(drive.library_rule(&root).await.map(|answer| answer.rule), Ok(Some(LibraryReadOnly::ViewOnly)));
}

#[tokio::test]
async fn a_librarys_settings_are_asked_of_its_site_with_the_sites_token() {
    let server = MockServer::start().await;
    let site = format!("{}/site/Marketing", server.uri());
    Mock::given(method("GET")).and(path("/me/drive")).and(query_param("$select", "sharePointIds"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"sharePointIds": {"listId": "4F", "siteUrl": site, "siteId": "S"}})))
        .mount(&server).await;
    Mock::given(method("GET")).and(path("/site/Marketing/_api/web/lists(guid'4F')")).and(header("authorization", "Bearer SITE1")).and(header("accept", "application/json;odata=nometadata"))
        .respond_with(ResponseTemplate::new(200).set_body_json(with_rights(json!({"ForceCheckout": true, "EnableModeration": false, "EnableMinorVersions": false, "DraftVersionVisibility": 0}), EVERY_RIGHT)))
        .mount(&server).await;
    let drive = client(&server);
    let found = drive.share_point_ids(None).await.unwrap();
    assert_eq!(found, ids(&server));
    assert_eq!(drive.library_rule(&found).await.map(|answer| answer.rule), Ok(Some(LibraryReadOnly::CheckOut)));
}

/// An answer without the site is one that says nothing, as one of no settings, and not one that never came.
#[tokio::test]
async fn a_drive_that_names_no_site_is_no_failure_that_passes() {
    for body in [json!({}), json!({"sharePointIds": {"listId": "4F"}}), json!({"sharePointIds": {"listId": "4F", "siteUrl": "no address"}})] {
        let server = MockServer::start().await;
        Mock::given(method("GET")).respond_with(ResponseTemplate::new(200).set_body_json(&body)).mount(&server).await;
        let read = client(&server).share_point_ids(None).await;
        assert!(matches!(read, Err(DriveError::Failed(_))), "{body}: {read:?}");
    }
}

#[tokio::test]
async fn an_answer_with_no_settings_is_not_said_and_a_failure_is_no_answer() {
    let said = |status: u16, body: Value| ResponseTemplate::new(status).set_body_json(body);
    for (answer, is_said, words) in [
        (said(401, json!({})), true, "401"),
        (said(403, json!({})), true, "403"),
        (said(404, json!({})), true, "404"),
        (said(200, json!({"ForceCheckout": false})), true, "no settings"),
        (said(200, plain_settings()), true, "no rights"),
        (said(429, json!({})), false, "429"),
        (said(503, json!({})), false, "503"),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET")).respond_with(answer).mount(&server).await;
        let read = client(&server).library_rule(&ids(&server)).await;
        assert_eq!(matches!(read, Err(LibraryRuleUnread::NotSaid(_))), is_said, "{read:?}");
        let text = read.unwrap_err().to_string();
        assert!(text.contains(words) && !text.contains("Marketing") && !text.contains("127.0.0.1"), "{text}");
    }
}
