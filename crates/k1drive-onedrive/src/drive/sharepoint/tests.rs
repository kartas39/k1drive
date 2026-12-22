use std::sync::Arc;

use k1drive_oauth::token::StaticToken;
use k1drive_proxy::http_client::HttpClient;
use serde_json::json;
use wiremock::matchers::{header, method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;

fn client(server: &MockServer) -> DriveClient {
    DriveClient::new(Url::parse(&format!("{}/", server.uri())).unwrap(), Arc::new(StaticToken::new("T")), &HttpClient::direct())
}

#[tokio::test]
async fn the_sites_followed_are_read_page_after_page() {
    let server = MockServer::start().await;
    let next = format!("{}/me/followedSites?page=2", server.uri());
    Mock::given(method("GET")).and(path("/me/followedSites")).and(query_param_is_missing("page")).and(header("authorization", "Bearer T"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "value": [{"id": "h,1,2", "displayName": "Marketing", "name": "mkt", "webUrl": "https://h/sites/mkt"}],
            "@odata.nextLink": next
        })))
        .mount(&server).await;
    Mock::given(method("GET")).and(path("/me/followedSites")).and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"value": [
            {"id": "h,3,4", "displayName": "", "name": "ops", "webUrl": "https://h/sites/ops"},
            {"id": "h,5,6", "webUrl": "https://h/sites/x"}
        ]})))
        .mount(&server).await;
    let found = client(&server).followed_sites().await.unwrap();
    let names: Vec<&str> = found.entries.iter().map(|site| site.name.as_str()).collect();
    assert_eq!(names, ["Marketing", "ops", "https://h/sites/x"], "a site with no name is called by its address");
    assert_eq!(found.entries[0], Site { id: "h,1,2".into(), name: "Marketing".into(), web_url: "https://h/sites/mkt".into() });
    assert!(!found.is_cut);
}

#[tokio::test]
async fn a_search_for_sites_sends_what_was_typed_as_one_value() {
    let server = MockServer::start().await;
    Mock::given(method("GET")).and(path("/sites")).and(query_param("search", "R&D =x #1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"value": [{"id": "S", "displayName": "R&D"}]})))
        .mount(&server).await;
    assert_eq!(client(&server).search_sites("R&D =x #1").await.unwrap().entries[0].name, "R&D");
}

/// A client for a library lists the sites all the same: they are no drive's.
#[tokio::test]
async fn a_sites_libraries_are_its_drives_that_are_document_libraries() {
    let server = MockServer::start().await;
    Mock::given(method("GET")).and(path("/sites/h.example,1,2/drives"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"value": [
            {"id": "b!Docs", "name": "Documents", "webUrl": "https://h/Docs", "driveType": "documentLibrary"},
            {"id": "b!Own", "name": "OneDrive", "driveType": "business"},
            {"id": "", "name": "no id", "driveType": "documentLibrary"}
        ]})))
        .mount(&server).await;
    let library = client(&server).with_drive(DriveId::new("b!Other").unwrap());
    let found = library.site_libraries("h.example,1,2").await.unwrap();
    assert_eq!(found.entries, [Library { drive: DriveId::new("b!Docs").unwrap(), name: "Documents".into(), web_url: "https://h/Docs".into() }]);
}

#[tokio::test]
async fn a_list_that_goes_on_is_cut_and_says_so() {
    let server = MockServer::start().await;
    let next = format!("{}/me/followedSites?more", server.uri());
    Mock::given(method("GET")).and(path("/me/followedSites"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"value": [{"id": "S"}], "@odata.nextLink": next})))
        .expect(PAGES as u64)
        .mount(&server).await;
    let found = client(&server).followed_sites().await.unwrap();
    assert_eq!((found.entries.len(), found.is_cut), (PAGES, true));
}

#[tokio::test]
async fn a_refusal_to_list_sites_is_told_with_its_status() {
    let server = MockServer::start().await;
    Mock::given(method("GET")).and(path("/me/followedSites"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({"error": {"code": "accessDenied"}})))
        .mount(&server).await;
    let refused = client(&server).followed_sites().await.unwrap_err();
    assert_eq!(refused.status().map(|status| status.code()), Some(403), "{refused:?}");
}

/// Microsoft with the site `Marketing` and its subsite `Events`, each with one library.
async fn marketing() -> MockServer {
    let server = MockServer::start().await;
    for (at, id, name) in [("/sites/h.example:/sites/Marketing", "S1", "Marketing"), ("/sites/h.example:/sites/Marketing/Events", "S2", "Events"), ("/sites/h.example", "S0", "Home")] {
        Mock::given(method("GET")).and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": id, "displayName": name})))
            .mount(&server).await;
    }
    let library = |id: &str, at: &str| json!({"value": [{"id": id, "name": "Documents", "driveType": "documentLibrary", "webUrl": format!("https://h.example{at}/Shared%20Documents")}]});
    for (site, body) in [("S1", library("b!L1", "/sites/Marketing")), ("S2", library("b!L2", "/sites/Marketing/Events")), ("S0", library("b!L0", ""))] {
        Mock::given(method("GET")).and(path(format!("/sites/{site}/drives"))).respond_with(ResponseTemplate::new(200).set_body_json(body)).mount(&server).await;
    }
    server
}

#[tokio::test]
async fn the_library_of_an_address_is_found_in_its_site_or_a_subsite() {
    let server = marketing().await;
    for (address, site, drive) in [
        ("https://h.example/sites/Marketing/Shared%20Documents", "Marketing", "b!L1"),
        ("https://H.example/sites/marketing/shared documents/Forms/AllItems.aspx?id=%2Fsites", "Marketing", "b!L1"),
        ("https://h.example/sites/Marketing/Events/Shared%20Documents/2026", "Events", "b!L2"),
        ("https://h.example/Shared%20Documents", "Home", "b!L0"),
    ] {
        // The mock matches a path letter for letter; Graph does not.
        let address = address.replace("marketing", "Marketing");
        let (found, library) = client(&server).library_at(&address).await.unwrap().unwrap_or_else(|| panic!("{address}"));
        assert_eq!((found.name.as_str(), library.drive.as_str()), (site, drive), "{address}");
    }
}

#[tokio::test]
async fn an_address_in_no_library_names_none() {
    let server = marketing().await;
    for address in ["https://h.example/sites/Marketing", "https://h.example/sites/Marketing/Other", "https://h.example/sites/None/Shared%20Documents", "Marketing", "file:///sites/Marketing/d"] {
        assert_eq!(client(&server).library_at(address).await.unwrap(), None, "{address}");
    }
}

#[test]
fn an_address_is_read_as_its_host_and_its_folders() {
    let page = |address: &str| PageAddress::parse(address);
    let library = page("https://H.example/sites/Mkt/Shared%20Documents/").unwrap();
    assert_eq!(library, PageAddress { host: "h.example".into(), folders: ["sites", "Mkt", "Shared Documents"].map(str::to_owned).to_vec() });
    assert!(library.holds(&page("https://h.example/sites/mkt/shared documents/a.txt").unwrap()));
    assert!(!library.holds(&page("https://h.example/sites/mkt/Shared Documents 2").unwrap()));
    assert_eq!(page("https://h/R%26D%20=x+1%25&2").unwrap().folders, ["R&D =x+1%&2"]);
    assert!(!library.holds(&page("https://i.example/sites/mkt/Shared Documents").unwrap()));
}
