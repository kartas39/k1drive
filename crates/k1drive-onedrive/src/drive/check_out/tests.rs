use std::sync::Arc;

use k1drive_cloud::DriveId;
use k1drive_oauth::token::StaticToken;
use k1drive_proxy::http_client::HttpClient;
use url::Url;
use wiremock::matchers::{body_json, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;

fn library(server: &MockServer) -> DriveClient {
    let base = Url::parse(&format!("{}/", server.uri())).unwrap();
    DriveClient::new(base, Arc::new(StaticToken::new("T")), &HttpClient::direct()).with_drive(DriveId::new("L1").unwrap())
}

#[tokio::test]
async fn a_file_is_checked_out_only_at_that_level() {
    let server = MockServer::start().await;
    for (id, answer) in [
        ("OUT", json!({ "id": "OUT", "publication": { "level": "checkout", "versionId": "0.1" } })),
        ("DRAFT", json!({ "id": "DRAFT", "publication": { "level": "draft" } })),
        ("IN", json!({ "id": "IN", "publication": { "level": "published" } })),
        ("SILENT", json!({ "id": "SILENT" })),
    ] {
        Mock::given(method("GET")).and(path(format!("/drives/L1/items/{id}"))).and(query_param("$select", "id,publication"))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer)).mount(&server).await;
    }
    let library = library(&server);
    for (id, is_out) in [("OUT", true), ("DRAFT", false), ("IN", false), ("SILENT", false)] {
        assert_eq!(library.is_checked_out(id).await.unwrap(), is_out, "{id}");
    }
}

#[tokio::test]
async fn a_check_in_publishes_the_file_and_answers_what_sharepoint_said() {
    let server = MockServer::start().await;
    Mock::given(method("POST")).and(path("/drives/L1/items/A/checkin")).and(body_json(json!({ "checkInAs": "published" })))
        .respond_with(ResponseTemplate::new(204)).mount(&server).await;
    Mock::given(method("POST")).and(path("/drives/L1/items/B/checkin")).respond_with(ResponseTemplate::new(423)).mount(&server).await;
    let library = library(&server);
    library.check_in("A").await.unwrap();
    assert!(matches!(library.check_in("B").await, Err(WriteError::Locked)));
}
