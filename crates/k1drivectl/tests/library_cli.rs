//! `k1drivectl library` against the daemon over a private bus, Microsoft played by wiremock: the
//! sign-in it begins with, in the browser or with none, what is found, and a refused folder.
//! Adding one for real mounts its folder: `sync_cli/library.rs`, in the VM.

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

/// `ann@outlook.com` of an organization on drive D1: the code `good-code` signs in and
/// `lib-code` finds libraries, as every refresh does, and the site Marketing has the library Documents.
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
    common::mock_person(server, "AT1", "P1").await;
    common::mock_refresh(server, "Files.Read.All Sites.Read.All User.Read offline_access").await;
    common::mock_identity(server, "good-code", "AT1", "ann@outlook.com", "D1").await;
    let sites = json!({"value": [{"id": "S1", "displayName": "Marketing", "webUrl": "https://h.example/sites/Marketing"}]});
    Mock::given(method("GET")).and(path("/me/followedSites")).respond_with(ResponseTemplate::new(200).set_body_json(&sites)).mount(server).await;
    Mock::given(method("GET")).and(path("/sites")).and(query_param("search", "mark")).respond_with(ResponseTemplate::new(200).set_body_json(&sites)).mount(server).await;
    Mock::given(method("GET")).and(path("/sites/h.example:/sites/Marketing")).respond_with(ResponseTemplate::new(200).set_body_json(&sites["value"][0])).mount(server).await;
    let libraries = json!({"value": [{"id": "b!L1", "name": "Documents", "driveType": "documentLibrary", "webUrl": ADDRESS}]});
    Mock::given(method("GET")).and(path("/sites/S1/drives")).respond_with(ResponseTemplate::new(200).set_body_json(&libraries)).mount(server).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_library_is_found_in_the_browser_and_by_an_account_that_may_with_none() {
    let bus = TestBus::start();
    let dir = tempfile::tempdir().unwrap();
    let server = MockServer::start().await;
    mock_sharepoint(&server).await;
    let _daemon = common::start_daemon_syncing(&bus, dir.path(), &server).await;
    let address = bus.address().to_owned();
    blocking(move || {
        let listed = |options: &str| {
            format!(
                "Marketing  https://h.example/sites/Marketing\n  Documents\n    {ADDRESS}\n\nAdd a library with `k1drivectl library add \
                 '<ADDRESS>' <FOLDER> --mode read-only{options}`, or --mode read-write to change its files.\n"
            )
        };
        // No account is here: the person signs in, and is none afterwards.
        let found = run_signing_in(&address, &["library", "find"], "code=lib-code");
        assert!(found.status.success() && out_text(&found).ends_with(&listed("")), "{found:?}");
        let refused = run_signing_in(&address, &["library", "find"], "error=access_denied");
        assert!(refused.status.code() == Some(1) && err_text(&refused).contains("Need admin approval"), "{refused:?}");
        assert!(out_text(&run(&address, &["account", "list"])).starts_with("No accounts yet"));

        let added = run_signing_in(&address, &["account", "add", "--mode", "read-only"], "code=good-code");
        assert!(added.status.success(), "{added:?}");
        assert_eq!(out_text(&run(&address, &["library", "find"])), listed(""));
        assert_eq!(out_text(&run(&address, &["library", "find", "mark"])), listed(""));
        let another = run_signing_in(&address, &["library", "find", "--another-account"], "code=lib-code");
        assert!(out_text(&another).contains("sign-in page to find your organization's SharePoint libraries") && out_text(&another).ends_with(&listed(" --another-account")), "{another:?}");
        let both = run(&address, &["--account", "ann@outlook.com", "library", "find", "--another-account"]);
        assert!(both.status.code() == Some(2) && err_text(&both).contains("leave out --account"), "{both:?}");

        let home = tempfile::tempdir().unwrap();
        std::fs::write(home.path().join("mine.txt"), "mine").unwrap();
        let folder = home.path().to_str().unwrap();
        let refused = run(&address, &["library", "add", ADDRESS, folder, "--mode", "read-only"]);
        assert_eq!(refused.status.code(), Some(1), "{refused:?}");
        let told = err_text(&refused);
        assert!(told.contains("the library was not added") && told.contains("not empty") && !told.contains(k1drive_dbus::ERROR_PREFIX), "{told}");
        let none = run(&address, &["library", "add", "https://h.example/sites/Marketing/Other", folder, "--mode", "read-only"]);
        assert!(err_text(&none).contains("in no SharePoint library"), "{none:?}");
        assert_eq!(out_text(&run(&address, &["account", "list"])).lines().count(), 2, "no account is left of it");
    })
    .await;
}

/// A OneDrive with a library of the same person beside it: a command that names none, or the email
/// they share, acts on the OneDrive, the library goes by its label, and both sign in and out
/// together.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_means_the_onedrive_beside_a_library_of_the_same_person() {
    let bus = TestBus::start();
    let dir = tempfile::tempdir().unwrap();
    let server = MockServer::start().await;
    mock_sharepoint(&server).await;
    let config = format!(
        r#"
[[accounts]]
id = "8c21d07a44e1"
label = "Marketing - Documents"
mode = "read-only"
person = "P1"
drive_id = "b!l1"
library = {{ name = "Documents", site = "Marketing", web_url = "{ADDRESS}" }}

[[accounts]]
id = "3f9a1c0e5b7d"
label = "Work"
mode = "read-only"
person = "P1"
drive_id = "d1"
"#
    );
    std::fs::write(dir.path().join("config.toml"), config).unwrap();
    let daemon = common::start_daemon_syncing(&bus, dir.path(), &server).await;
    assert_eq!(daemon.manager.accounts().len(), 2, "{}", out_text(&run(bus.address(), &["status"])));
    let address = bus.address().to_owned();
    let signed_in = move || daemon.manager.accounts().iter().all(|a| a.account.state().get().state == k1drived::account::state::SignInState::SignedIn);
    blocking(move || {
        let login = run_signing_in(&address, &["login"], "code=good-code");
        assert!(login.status.success() && out_text(&login).contains("Signed in to Work as ann@contoso.com."), "{login:?}");
        for _ in 0..250 {
            if signed_in() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(signed_in(), "the library signs in with the OneDrive");

        let list = out_text(&run(&address, &["account", "list"]));
        let lines: Vec<&str> = list.lines().collect();
        assert!(lines[1].contains("Marketing - Documents  SharePoint") && lines[2].contains("OneDrive"), "{list}");
        let shown = |name: &str| out_text(&run(&address, &["--account", name, "status"]));
        assert!(shown("ann@contoso.com").starts_with("Label:      Work\n"));
        let library = shown("marketing - documents");
        assert!(library.contains(&format!("Service:    SharePoint\nLibrary:    Documents, of the site Marketing\nAddress:    {ADDRESS}\n")), "{library}");
        let logout = out_text(&run(&address, &["logout"]));
        assert_eq!(logout, "Signed out of Work, and of what signs in with it: Marketing - Documents.\n");
    })
    .await;
}
