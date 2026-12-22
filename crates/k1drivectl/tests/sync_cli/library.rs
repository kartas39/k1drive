//! A SharePoint library from its adding to its removal, in an account whose own OneDrive is on no
//! folder.
//!
//! Ignored in an ordinary run, as `fuse` is: it mounts a filesystem.

use std::os::unix::fs::PermissionsExt;

use serde_json::json;
use wiremock::matchers::{body_string_contains, method, path, path_regex, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::common::{mock_identity, run_signing_in, start_daemon_syncing};
use super::*;

/// `account consent` lets the account reach its libraries, and `library add` registers the folder. Then its files are read as
/// they are downloaded, nothing can be made in it, the calls by path find it, and after the
/// removal what was downloaded stays, the user's own again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "mounts a filesystem: run in the VM (tests/fuse-probe/run.sh cli)"]
async fn a_library_is_added_read_and_removed() {
    const ADDRESS: &str = "https://h.example/sites/Marketing/Shared%20Documents";
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/me/drive"))
        .and(query_param("$select", "driveType"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"driveType": "business"})))
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path_regex(r"^/[^/]+/oauth2/v2\.0/token$"))
        .and(body_string_contains("code=lib-code"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "AT1", "expires_in": 3600, "refresh_token": "R-LIB",
            "scope": "Files.Read.All Sites.Read.All User.Read offline_access"
        })))
        .mount(&server)
        .await;
    mock_identity(&server, "good-code", "AT1", "ann@outlook.com", "D1").await;
    let file = json!({"id": "LF", "name": "plan.txt", "size": 4, "cTag": "c1", "eTag": "e1", "file": {}, "parentReference": {"id": "LR", "driveId": "b!L1"}});
    let later = json!({"id": "LG", "name": "later.txt", "size": 4, "cTag": "c2", "eTag": "e2", "file": {}, "parentReference": {"id": "LR", "driveId": "b!L1"}});
    let mut downloaded = file.clone();
    downloaded["@microsoft.graph.downloadUrl"] = json!(format!("{}/dl/LF", server.uri()));
    for (route, answer) in [
        ("/sites/h.example:/sites/Marketing", json!({"id": "S1", "displayName": "Marketing"})),
        ("/sites/S1/drives", json!({"value": [{"id": "b!L1", "name": "Documents", "driveType": "documentLibrary", "webUrl": ADDRESS}]})),
        ("/drives/b!L1", json!({"id": "b!L1"})),
        ("/drives/b!L1/items/LF", downloaded),
        ("/drives/b!L1/root/delta", json!({
            "value": [{"id": "LR", "root": {}, "folder": {}}, file, later],
            "@odata.deltaLink": format!("{}/drives/b!L1/root/delta?token=L1", server.uri())
        })),
    ] {
        Mock::given(method("GET")).and(path(route)).respond_with(ResponseTemplate::new(200).set_body_json(answer)).mount(&server).await;
    }
    Mock::given(method("GET")).and(path("/dl/LF")).respond_with(ResponseTemplate::new(200).set_body_bytes(b"plan".to_vec())).mount(&server).await;
    let (bus, config, home) = (TestBus::start(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let daemon = start_daemon_syncing(&bus, config.path(), &server).await;
    let folder = home.path().join("Marketing");
    std::fs::create_dir(&folder).unwrap();
    let address = bus.address().to_owned();
    let done = tokio::task::spawn_blocking(move || {
        let account = run_signing_in(&address, &["account", "add", "--mode", "read-only"], "code=good-code");
        assert!(account.status.success(), "{account:?}");
        let allowed = run_signing_in(&address, &["account", "consent"], "code=lib-code");
        assert!(allowed.status.success(), "{allowed:?}");
        let added = run(&address, &["library", "add", ADDRESS, folder.to_str().unwrap()]);
        assert!(added.status.success(), "{added:?}");
        assert!(out_text(&added).contains("Added the library Marketing - Documents"), "{added:?}");

        let plan = folder.join("plan.txt");
        for _ in 0..250 {
            if plan.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let listed = out_text(&run(&address, &["library", "list"]));
        assert!(listed.contains(&format!("Folder:  {} (ready)", folder.display())), "{listed}");
        assert_eq!(std::fs::read_to_string(&plan).unwrap(), "plan");
        assert!(std::fs::write(folder.join("mine.txt"), "mine").is_err(), "a library is read-only");
        let states = || ["plan.txt", "later.txt"].map(|name| out_text(&run(&address, &["sync", "state", folder.join(name).to_str().unwrap()])).trim().to_owned());
        // The last bytes can be read a moment before the download is recorded.
        for _ in 0..250 {
            if states()[0] != "hydrating" {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(states(), ["hydrated", "online-only"], "the calls by path find the library's folder");

        let removed = run(&address, &["library", "remove", "Documents"]);
        assert!(removed.status.success(), "{removed:?}");
        assert_eq!(std::fs::read_to_string(&plan).unwrap(), "plan", "what was downloaded stays");
        assert!(!folder.join("later.txt").exists(), "what was not is not there");
        assert_ne!(std::fs::metadata(&folder).unwrap().permissions().mode() & 0o200, 0, "the folder is the user's own again");
    });
    done.await.unwrap();
    assert_eq!(daemon.manager.registry().accounts().len(), 1, "the account goes on alone");
}
