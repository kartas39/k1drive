//! `k1drivectl library` against the daemon over a private bus, Microsoft played by wiremock: the
//! refusal before the account's consent to find libraries, what is found, a refused folder, and the
//! list and the removal of a library that was added. Adding one for real mounts its folder:
//! `sync_cli/library.rs`, in the VM.

mod common;

use common::{err_text, out_text, run, run_signing_in};
use k1drive_dbus::testing::TestBus;
use serde_json::json;
use wiremock::matchers::{body_string_contains, method, path, path_regex, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const ADDRESS: &str = "https://h.example/sites/Marketing/Shared%20Documents";

/// Runs `command` in a blocking task, as the daemon runs on this test's threads.
async fn blocking<T: Send + 'static>(command: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(command).await.unwrap()
}

/// `ann@outlook.com` of an organization on drive D1: the code `good-code` signs in, `lib-code`
/// gives the consent to find libraries, and the site Marketing has the library Documents.
async fn mock_sharepoint(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/me/drive"))
        .and(query_param("$select", "driveType"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"driveType": "business"})))
        .with_priority(1)
        .mount(server)
        .await;
    Mock::given(method("POST"))
        .and(path_regex(r"^/[^/]+/oauth2/v2\.0/token$"))
        .and(body_string_contains("code=lib-code"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "AT1", "expires_in": 3600, "refresh_token": "R-LIB",
            "scope": "Files.Read.All Sites.Read.All User.Read offline_access"
        })))
        .mount(server)
        .await;
    common::mock_identity(server, "good-code", "AT1", "ann@outlook.com", "D1").await;
    let sites = json!({"value": [{"id": "S1", "displayName": "Marketing", "webUrl": "https://h.example/sites/Marketing"}]});
    Mock::given(method("GET")).and(path("/me/followedSites")).respond_with(ResponseTemplate::new(200).set_body_json(&sites)).mount(server).await;
    Mock::given(method("GET")).and(path("/sites")).and(query_param("search", "mark")).respond_with(ResponseTemplate::new(200).set_body_json(&sites)).mount(server).await;
    Mock::given(method("GET")).and(path("/sites/h.example:/sites/Marketing")).respond_with(ResponseTemplate::new(200).set_body_json(&sites["value"][0])).mount(server).await;
    let libraries = json!({"value": [{"id": "b!L1", "name": "Documents", "driveType": "documentLibrary", "webUrl": ADDRESS}]});
    Mock::given(method("GET")).and(path("/sites/S1/drives")).respond_with(ResponseTemplate::new(200).set_body_json(&libraries)).mount(server).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn finding_a_library_needs_the_consent_and_shows_its_address() {
    let bus = TestBus::start();
    let dir = tempfile::tempdir().unwrap();
    let server = MockServer::start().await;
    mock_sharepoint(&server).await;
    let _daemon = common::start_daemon_syncing(&bus, dir.path(), &server).await;
    let address = bus.address().to_owned();
    blocking(move || {
        let added = run_signing_in(&address, &["account", "add", "--mode", "read-only"], "code=good-code");
        assert!(added.status.success(), "{added:?}");
        assert_eq!(out_text(&run(&address, &["library", "list"])), "No SharePoint libraries. `k1drivectl library find` lists those you can add.\n");

        for command in [&["library", "find"][..], &["library", "add", ADDRESS, "."]] {
            let refused = run(&address, command);
            assert_eq!(refused.status.code(), Some(1), "{refused:?}");
            assert!(err_text(&refused).contains("allow it with `k1drivectl account consent --libraries` first"), "{refused:?}");
        }

        let allowed = run_signing_in(&address, &["account", "consent", "--libraries"], "code=lib-code");
        assert!(allowed.status.success(), "{allowed:?}");
        let listed = format!("Marketing  https://h.example/sites/Marketing\n  Documents\n    {ADDRESS}\n\nAdd a library with `k1drivectl library add '<ADDRESS>' <FOLDER>`.\n");
        assert_eq!(out_text(&run(&address, &["library", "find"])), listed);
        assert_eq!(out_text(&run(&address, &["library", "find", "mark"])), listed);

        let home = tempfile::tempdir().unwrap();
        std::fs::write(home.path().join("mine.txt"), "mine").unwrap();
        let folder = home.path().to_str().unwrap();
        let refused = run(&address, &["library", "add", ADDRESS, folder]);
        assert_eq!(refused.status.code(), Some(1), "{refused:?}");
        let told = err_text(&refused);
        assert!(told.contains("the library was not added") && told.contains("not empty") && !told.contains(k1drive_dbus::ERROR_PREFIX), "{told}");
        let none = run(&address, &["library", "add", "https://h.example/sites/Marketing/Other", folder]);
        assert!(err_text(&none).contains("in no SharePoint library"), "{none:?}");
        assert!(out_text(&run(&address, &["library", "list"])).starts_with("No SharePoint libraries"));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_library_is_listed_and_removed_by_its_name() {
    let bus = TestBus::start();
    let dir = tempfile::tempdir().unwrap();
    let entry = format!(
        "[[accounts]]\nid = \"3f9a1c0e5b7d\"\nlabel = \"Work\"\nmode = \"read-only\"\nservice = \"onedrive\"\ndrive_id = \"D1\"\n\
         [[accounts.drives]]\nid = \"8c21d07a44e1\"\nname = \"Documents\"\nsite = \"Marketing\"\nweb_url = \"{ADDRESS}\"\ndrive_id = \"b!L1\"\n"
    );
    std::fs::write(k1drived::config::Paths::in_dir(dir.path()).config_file, entry).unwrap();
    let _daemon = common::start_daemon(&bus, dir.path()).await;
    let address = bus.address().to_owned();
    blocking(move || {
        let listed = out_text(&run(&address, &["library", "list"]));
        assert!(listed.starts_with(&format!("8c21d07a44e1  Marketing - Documents\n  Folder:  (no folder)\n  Address: {ADDRESS}\n")), "{listed}");
        assert!(listed.contains("This account is signed out") && !listed.contains("account consent"), "{listed}");
        assert_eq!(out_text(&run(&address, &["account", "list"])).lines().count(), 2, "a library is no account");
        let unknown = run(&address, &["library", "remove", "Plans"]);
        assert!(!unknown.status.success() && err_text(&unknown).contains("is no library of this account"), "{unknown:?}");
        let removed = run(&address, &["library", "remove", "marketing - documents", "--yes"]);
        assert!(removed.status.success(), "{removed:?}");
        assert!(out_text(&removed).starts_with("Removed the library Marketing - Documents"), "{removed:?}");
        assert!(out_text(&run(&address, &["library", "list"])).starts_with("No SharePoint libraries"));
    })
    .await;
}
