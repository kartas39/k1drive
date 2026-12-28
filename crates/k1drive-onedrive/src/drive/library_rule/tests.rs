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
    SharePointIds { list_id: "4F".into(), site_url: Url::parse(&format!("{}/site/Marketing", server.uri())).unwrap() }
}

#[tokio::test]
async fn a_librarys_settings_are_asked_of_its_site_with_the_sites_token() {
    let server = MockServer::start().await;
    let site = format!("{}/site/Marketing", server.uri());
    Mock::given(method("GET")).and(path("/me/drive")).and(query_param("$select", "sharePointIds"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"sharePointIds": {"listId": "4F", "siteUrl": site, "siteId": "S"}})))
        .mount(&server).await;
    Mock::given(method("GET")).and(path("/site/Marketing/_api/web/lists(guid'4F')")).and(header("authorization", "Bearer SITE1")).and(header("accept", "application/json;odata=nometadata"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"ForceCheckout": true, "EnableModeration": false, "EnableMinorVersions": false, "DraftVersionVisibility": 0})))
        .mount(&server).await;
    let drive = client(&server);
    let found = drive.share_point_ids().await.unwrap();
    assert_eq!(found, ids(&server));
    assert_eq!(drive.library_rule(&found).await, Ok(Some(LibraryReadOnly::CheckOut)));
}

/// An answer without the site is one that says nothing, as one of no settings, and not one that never came.
#[tokio::test]
async fn a_drive_that_names_no_site_is_no_failure_that_passes() {
    for body in [json!({}), json!({"sharePointIds": {"listId": "4F"}}), json!({"sharePointIds": {"listId": "4F", "siteUrl": "no address"}})] {
        let server = MockServer::start().await;
        Mock::given(method("GET")).respond_with(ResponseTemplate::new(200).set_body_json(&body)).mount(&server).await;
        let read = client(&server).share_point_ids().await;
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
