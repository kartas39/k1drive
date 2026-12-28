//! The SharePoint document libraries over a private bus, against a fake Microsoft (wiremock): found
//! with a sign-in for them, which needs no browser where an account may look for them already, added
//! as an account, refused with nothing left behind; and an account whose drive is a library: signed in by its person, who may have no
//! OneDrive, with a key of its own, signed out with the person's other drives, and removed alone.
//!
//! No library here has a folder that is mounted: that one is added, read and removed in
//! `k1drivectl`'s `tests/sync_cli/library.rs`, in the VM.

mod common;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use common::*;
use k1drive_dbus::accounts::{AccountProxy, AccountsProxy, FilesProxy, FolderProxy};
use k1drive_dbus::rows::{SharePointLibrary, SharePointSite};
use k1drive_cloud::LibraryReadOnly;
use k1drive_dbus::testing::TestBus;
use k1drive_dbus::account_path;
use k1drived::account::secret::SecretId;
use k1drived::account::state::{SignInState, WritesRefusal};
use k1drived::account::testing::SecretMemoryStore;
use k1drived::account::AccountService;
use k1drived::account::folder_drive::FolderDrive;
use k1drived::config::{AccountId, Mode, Paths};
use k1drived::daemon::startup::Daemon;
use serde_json::json;
use wiremock::matchers::{body_string_contains, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};
use zbus::OwnedObjectPath;

const WIDE: &str = "Files.Read.All Sites.Read.All User.Read offline_access";
const WRITES: &str = "Files.ReadWrite.All Sites.Read.All User.Read offline_access";
/// The person's own OneDrive, D1.
const OWN: &str = "3f9a1c0e5b7d";
/// The library b!L1, and another, b!L2.
const MARKETING: &str = "8c21d07a44e1";
const SALES: &str = "5d4f3a2b1c0e";
const ADDRESS: &str = "https://h.example/sites/Marketing/Shared%20Documents";
const INVALID_ARGS: &str = "org.freedesktop.DBus.Error.InvalidArgs";
const FAILED: &str = "org.freedesktop.DBus.Error.Failed";

/// Whether the person of [`mock_sharepoint`] has a OneDrive of their own.
#[derive(Clone, Copy, PartialEq)]
enum OwnDrive {
    D1,
    /// No licence for one: Microsoft answers 404.
    None,
}

/// Answers the token requests whose body has `asked` with the token `AT-<who>`, the refresh token
/// `RT-<who>` and `scope`.
async fn mock_tokens(server: &MockServer, asked: &str, who: &str, scope: &str) {
    let tokens = json!({"access_token": format!("AT-{who}"), "expires_in": 3600, "refresh_token": format!("RT-{who}"), "scope": scope});
    Mock::given(method("POST"))
        .and(path(TOKEN_PATH))
        .and(body_string_contains(asked))
        .respond_with(ResponseTemplate::new(200).set_body_json(tokens))
        .mount(server)
        .await;
}

/// A fake Microsoft of an organization. The person P1 signs in with the code `lib-code` (AT-1, RT-1),
/// which grants [`WIDE`], `old-code`, the same with an access token whose time is over, or `write-code` (AT-W, RT-W), which grants [`WRITES`]; a refresh with RT-1 gives
/// AT-2 and RT-2, one with RT-2 the same again. `other-code` is the person P2, `home-code` a personal account. The site `Marketing` has the
/// library `Documents`, the drive b!L1; b!L2 is another site's.
async fn mock_sharepoint(server: &MockServer, own_drive: OwnDrive) {
    for (asked, who, scope) in [
        ("code=lib-code", "1", WIDE),
        ("code=write-code", "W", WRITES),
        ("code=other-code", "OTHER", WRITES),
        ("code=home-code", "HOME", WIDE),
        ("code=own-code", "OWN", "Files.Read User.Read offline_access"),
        ("refresh_token=RT-OWN", "OWN2", "Files.Read User.Read offline_access"),
        ("refresh_token=RT-1", "2", WIDE),
        ("refresh_token=RT-2", "2", WIDE),
        ("refresh_token=RT-W", "W", WRITES),
    ] {
        mock_tokens(server, asked, who, scope).await;
    }
    for (token, person) in [("AT-1", "P1"), ("AT-2", "P1"), ("AT-W", "P1"), ("AT-OWN", "P1"), ("AT-OWN2", "P1"), ("AT-OLD", "P1"), ("AT-OTHER", "P2"), ("AT-HOME", "P3")] {
        let me = json!({"id": person, "displayName": "Ann", "mail": format!("{person}@contoso.com")});
        Mock::given(method("GET"))
            .and(path("/me"))
            .and(header("authorization", format!("Bearer {token}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(me))
            .mount(server)
            .await;
    }
    let old = json!({"access_token": "AT-OLD", "expires_in": 0, "refresh_token": "RT-OLD", "scope": WIDE});
    Mock::given(method("POST")).and(body_string_contains("code=old-code")).respond_with(ResponseTemplate::new(200).set_body_json(old)).mount(server).await;
    let of_home = ResponseTemplate::new(200).set_body_json(json!({"id": "D3", "driveType": "personal"}));
    Mock::given(method("GET")).and(path("/me/drive")).and(header("authorization", "Bearer AT-HOME")).respond_with(of_home).with_priority(1).mount(server).await;
    let of_own_drive = match own_drive {
        OwnDrive::D1 => ResponseTemplate::new(200).set_body_json(json!({"id": "D1", "driveType": "business", "quota": {"used": 1, "total": 2}})),
        OwnDrive::None => ResponseTemplate::new(404).set_body_json(json!({"error": {"code": "itemNotFound", "message": "no OneDrive"}})),
    };
    Mock::given(method("GET")).and(path("/me/drive")).respond_with(of_own_drive).mount(server).await;
    let site = json!({"id": "S1", "displayName": "Marketing", "webUrl": "https://h.example/sites/Marketing"});
    let library = json!({"id": "b!L1", "name": "Documents", "driveType": "documentLibrary", "webUrl": ADDRESS});
    for (route, answer) in [
        ("/me/followedSites", json!({"value": [site]})),
        ("/sites/h.example:/sites/Marketing", site.clone()),
        ("/sites/S1/drives", json!({"value": [library]})),
        ("/drives/b!L1", json!({"id": "b!L1", "quota": {"used": 7, "total": 70}})),
        ("/drives/b!L2", json!({"id": "b!L2", "quota": {"used": 8, "total": 80}})),
    ] {
        Mock::given(method("GET")).and(path(route)).respond_with(ResponseTemplate::new(200).set_body_json(answer)).mount(server).await;
    }
}

/// One `[[accounts]]` of `config.toml`, signed in as P1 once it is, with `rest` after its drive.
fn entry(id: &str, label: &str, drive: &str, rest: &str) -> String {
    format!("[[accounts]]\nid = \"{id}\"\nlabel = \"{label}\"\nmode = \"read-only\"\nservice = \"onedrive\"\nperson = \"P1\"\ndrive_id = \"{drive}\"\n{rest}\n")
}

fn own_entry() -> String {
    entry(OWN, "Work", "D1", "")
}

/// The library `Documents` of `site`, the drive `drive`.
fn library_entry(id: &str, site: &str, drive: &str) -> String {
    entry(id, &format!("{site} - Documents"), drive, &format!("[accounts.library]\nname = \"Documents\"\nsite = \"{site}\"\nweb_url = \"{ADDRESS}\"\n"))
}

struct Setup {
    daemon: Daemon,
    client: zbus::Connection,
    manager: AccountsProxy<'static>,
    secrets: Arc<SecretMemoryStore>,
    server: MockServer,
    dir: tempfile::TempDir,
    _bus: TestBus,
}

impl Setup {
    /// The daemon on a `config.toml` of `entries`, every account signed out.
    async fn with(entries: &[String], own_drive: OwnDrive) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(Paths::in_dir(dir.path()).config_file, entries.concat()).unwrap();
        let server = MockServer::start().await;
        mock_sharepoint(&server, own_drive).await;
        let bus = TestBus::start();
        let secrets = Arc::new(SecretMemoryStore::default());
        let options = k1drived::daemon::manager::Options {
            endpoints: endpoints(&server),
            secret_stores: secrets.as_secret_service(),
            sign_in_timeout: Duration::from_secs(10),
            baloo: k1drived::desktop::baloo::Baloo::disabled,
            thumbnails: None,
            drive: k1drived::daemon::manager::own_drive(),
            bus: Arc::new(k1drived::dbus::export::OnBus),
            proxy_environment: Default::default(),
            latest_release: None,
        };
        let daemon = start_daemon_with(&bus, dir.path(), options).await;
        let client = bus.connect().await;
        let manager = AccountsProxy::builder(&client).cache_properties(zbus::proxy::CacheProperties::No).build().await.unwrap();
        Self { daemon, client, manager, secrets, server, dir, _bus: bus }
    }

    async fn account(&self, id: &str) -> AccountProxy<'static> {
        AccountProxy::builder(&self.client).path(account_path(id).unwrap()).cache_properties(zbus::proxy::CacheProperties::No).build().await.unwrap()
    }

    /// A sign-in for a library of the person of the account `id`, which needs no browser: its number.
    async fn library_sign_in(&self, id: &str) -> u32 {
        let (number, url) = self.manager.sign_in_for_library(&account_path(id).unwrap(), "", "", "read-only").await.unwrap();
        assert_eq!(url, "", "no browser is needed");
        number
    }

    /// Whoever signs in for a library, with the browser answering `query`: the sign-in's number,
    /// its outcome, and the message.
    async fn library_sign_in_of_anyone(&self, mode: &str, query: &str) -> (u32, String, String) {
        let mut ended = self.manager.receive_sign_in_finished().await.unwrap();
        let (number, url) = self.manager.sign_in_for_library(&anyone(), "", "", mode).await.unwrap();
        assert!(url.contains("prompt=select_account") && url.contains("Sites.Read.All"), "{url}");
        simulate_browser(&url, query).await;
        let (of, outcome, message) = next_end(&mut ended).await;
        assert_eq!(of, number);
        (number, outcome, message)
    }

    /// The daemon's side of the account `id`.
    fn service(&self, id: &str) -> Arc<AccountService> {
        Arc::clone(&self.daemon.manager.accounts().iter().find(|account| account.id.as_str() == id).unwrap().account)
    }

    /// The account `id` signs in with the browser answering `code`.
    async fn sign_in(&self, id: &str, code: &str) {
        let url = self.account(id).await.begin_sign_in().await.unwrap();
        simulate_browser(&url, &format!("code={code}")).await;
    }

    /// `id` is signed in, and its info read.
    async fn signed_in(&self, id: &str) {
        wait_for(self.service(id).state(), |s| s.state == SignInState::SignedIn && s.quota.total != 0).await;
    }

    fn states(&self, ids: &[&str]) -> Vec<SignInState> {
        ids.iter().map(|id| self.service(id).state().get().state).collect()
    }

    /// The refresh token of the account `id`.
    fn key(&self, id: &str) -> Option<String> {
        self.secrets.current(&SecretId::AccountToken(AccountId::new(id)))
    }

    fn config(&self) -> String {
        std::fs::read_to_string(Paths::in_dir(self.dir.path()).config_file).unwrap()
    }

    /// The accounts' directories of the daemon.
    fn account_dirs(&self) -> Vec<String> {
        let dirs = std::fs::read_dir(Paths::in_dir(self.dir.path()).state_dir.join("accounts"));
        dirs.map(|dirs| dirs.flatten().map(|dir| dir.file_name().into_string().unwrap()).collect()).unwrap_or_default()
    }
}

/// No account: whoever signs in.
fn anyone() -> OwnedObjectPath {
    OwnedObjectPath::try_from("/").unwrap()
}

/// The next `SignInFinished`: its number, its outcome and its message.
async fn next_end(ended: &mut k1drive_dbus::accounts::SignInFinishedStream) -> (u32, String, String) {
    let ended = tokio::time::timeout(Duration::from_secs(10), futures_util::StreamExt::next(ended)).await.unwrap().unwrap();
    let ended = ended.args().unwrap();
    (ended.sign_in, ended.outcome.to_owned(), ended.message.to_owned())
}

/// The name and the message of a refused call.
fn refusal<T: std::fmt::Debug>(result: zbus::Result<T>) -> (String, String) {
    match result.expect_err("this call was supposed to be refused") {
        zbus::Error::MethodError(name, message, _) => (name.to_string(), message.unwrap_or_default()),
        zbus::Error::FDO(error) => {
            use zbus::DBusError;
            (error.name().to_string(), error.description().unwrap_or_default().to_owned())
        }
        other => panic!("{other:?}"),
    }
}

/// An account that may look for libraries gives a sign-in for one with no browser, and the person is
/// recorded on an entry of before they were. The next sign-in ends it, and so does a cancel, with
/// nothing said; a call with its number is refused then.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_account_that_may_look_for_libraries_needs_no_browser() {
    let s = Setup::with(&[own_entry()], OwnDrive::D1).await;
    let of_own = async || s.manager.sign_in_for_library(&account_path(OWN).unwrap(), "", "", "read-only").await;
    let (name, message) = refusal(of_own().await);
    assert!(name == FAILED && message.contains("signed out"), "{name}: {message}");
    s.sign_in(OWN, "lib-code").await;
    s.signed_in(OWN).await;
    s.daemon.manager.config().record_person(&AccountId::new(OWN), "").unwrap();

    let first = s.library_sign_in(OWN).await;
    assert!(s.config().contains("person = \"P1\""), "{}", s.config());
    let marketing = SharePointSite { id: "S1".into(), name: "Marketing".into(), web_url: "https://h.example/sites/Marketing".into() };
    assert_eq!(s.manager.followed_sites(first).await.unwrap(), (vec![marketing], false));
    let documents = SharePointLibrary { name: "Documents".into(), web_url: ADDRESS.into() };
    assert_eq!(s.manager.site_libraries(first, "S1").await.unwrap(), (vec![documents], false));

    let second = s.library_sign_in(OWN).await;
    assert!(refusal(s.manager.followed_sites(first).await).1.contains("start adding the library again"));
    s.manager.followed_sites(second).await.unwrap();
    assert!(s.manager.cancel_sign_in(second).await.unwrap() && !s.manager.cancel_sign_in(second).await.unwrap());
    assert_eq!(refusal(s.manager.add_library(second, ADDRESS, "/nowhere").await).0, FAILED);
    assert_eq!((s.key(OWN).as_deref(), s.secrets.count()), (Some("RT-1"), 1), "nothing of it was stored");

    let (name, _) = refusal(s.manager.sign_in_for_library(&account_path(OWN).unwrap(), "11111111-2222-3333-4444-555555555555", "", "read-only").await);
    assert_eq!(name, INVALID_ARGS, "an account has its own app registration");
}

/// An account that may not look for libraries yet, or not sync one both ways, asks its person in the
/// browser, who may be another one there; the account itself stays as it is.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_account_that_may_not_look_for_libraries_asks_in_the_browser() {
    let s = Setup::with(&[own_entry()], OwnDrive::D1).await;
    let mut ended = s.manager.receive_sign_in_finished().await.unwrap();
    for (own, mode, code, email) in [("own-code", "read-only", "lib-code", "P1@contoso.com"), ("lib-code", "read-write", "other-code", "P2@contoso.com")] {
        s.sign_in(OWN, own).await;
        s.signed_in(OWN).await;
        let key = s.key(OWN);
        let (number, url) = s.manager.sign_in_for_library(&account_path(OWN).unwrap(), "", "", mode).await.unwrap();
        assert!(url.contains("login_hint=P1%40contoso.com") && url.contains("Sites.Read.All"), "{url}");
        simulate_browser(&url, &format!("code={code}")).await;
        assert_eq!(next_end(&mut ended).await, (number, "ready".to_owned(), email.to_owned()));
        s.manager.followed_sites(number).await.unwrap();
        assert_eq!((s.key(OWN), s.manager.list().await.unwrap().len()), (key, 1));
        s.account(OWN).await.sign_out().await.unwrap();
    }
}

/// With no account here, whoever signs in finds libraries; one who may not, a personal account, and
/// one whose token's time is over are told so. No account is made, and nothing stored.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn whoever_signs_in_finds_the_libraries_they_were_allowed() {
    let s = Setup::with(&[], OwnDrive::None).await;
    let (number, outcome, email) = s.library_sign_in_of_anyone("read-only", "code=lib-code").await;
    assert_eq!((outcome.as_str(), email.as_str()), ("ready", "P1@contoso.com"));
    s.manager.search_sites(number, "x").await.expect_err("nothing answers the search here");
    s.manager.followed_sites(number).await.unwrap();

    for (mode, query, said) in [
        ("read-only", "error=access_denied&error_description=AADSTS90094", "Need admin approval"),
        ("read-only", "code=own-code", "did not give K1Drive access to your organization's SharePoint libraries"),
        ("read-write", "code=lib-code", "did not give K1Drive access to your organization's SharePoint libraries"),
        ("read-only", "code=home-code", "Only a work or school account has SharePoint libraries."),
    ] {
        let (number, outcome, message) = s.library_sign_in_of_anyone(mode, query).await;
        assert!(outcome == "failed" && message.contains(said), "{query}: {outcome}: {message}");
        assert_eq!(refusal(s.manager.followed_sites(number).await).0, FAILED);
    }
    let (number, outcome, _) = s.library_sign_in_of_anyone("read-only", "code=old-code").await;
    assert_eq!(outcome, "ready");
    assert!(refusal(s.manager.followed_sites(number).await).1.contains("start adding the library again"));
    assert!(s.manager.list().await.unwrap().is_empty() && s.secrets.count() == 0 && !s.config().contains("accounts"));
}

/// Each refusal of `AddLibrary` leaves no library: not in `config.toml`, on the bus or on disk, and no key
/// of one. The folder's refusals are the folder's own, and come once the library was made.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_library_that_is_refused_leaves_nothing_behind() {
    let home = tempfile::tempdir().unwrap();
    let (own, full) = (home.path().join("OneDrive"), home.path().join("Full"));
    std::fs::create_dir_all(own.join("Marketing")).unwrap();
    std::fs::create_dir(&full).unwrap();
    std::fs::write(full.join("mine.txt"), "mine").unwrap();
    // Recorded, and not the folder that is there, so nothing is mounted over it.
    let root = format!("[accounts.root]\npath = {:?}\nid = \"0b6a1c9e-3f2d-4a8b-9c7e-5d4f3a2b1c0e\"\nsource = \"onedrive\"\nbaloo_excluded = false\n", own.display().to_string());
    let s = Setup::with(&[entry(OWN, "Work", "D1", &root)], OwnDrive::D1).await;
    s.sign_in(OWN, "lib-code").await;
    s.signed_in(OWN).await;
    // One sign-in for every try: a refusal keeps it.
    let number = s.library_sign_in(OWN).await;
    let add = async |address: &str, folder: &Path| refusal(s.manager.add_library(number, address, folder.to_str().unwrap()).await);
    let before = s.config();
    let (name, message) = add("https://h.example/sites/Marketing/Other", &full).await;
    assert!(name == INVALID_ARGS && message.contains("in no SharePoint library"), "{name}: {message}");
    for (folder, refused) in [(full.clone(), "NotEmpty"), (own.join("Marketing"), "Overlaps"), (home.path().to_owned(), "Overlaps")] {
        assert_eq!(add(ADDRESS, &folder).await.0, format!("io.github.kartas39.K1Drive.Error.{refused}"));
        assert_eq!(s.config(), before);
    }
    assert_eq!(s.manager.list().await.unwrap(), [account_path(OWN).unwrap()]);
    assert_eq!(s.account_dirs(), [OWN]);
    assert!(s.key(OWN).is_some() && s.secrets.count() == 1, "the account keeps its key, and there is no other");
    assert_eq!(introspect(&s.client, k1drive_dbus::ACCOUNTS_PATH).await.matches("<node name=").count(), 1, "no object is left");
    assert_eq!(std::fs::read_to_string(full.join("mine.txt")).unwrap(), "mine");
    assert_eq!(FilesProxy::new(&s.client).await.unwrap().item_state(own.join("Marketing/a").to_str().unwrap()).await.unwrap(), "not-managed");
}

/// A library of `config.toml` is an account that says which library it is; it is added once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_library_is_an_account_and_is_added_once() {
    let s = Setup::with(&[own_entry(), library_entry(MARKETING, "Marketing", "b!L1")], OwnDrive::D1).await;
    let paths: Vec<OwnedObjectPath> = [OWN, MARKETING].map(|id| account_path(id).unwrap()).into();
    assert_eq!(s.manager.list().await.unwrap(), paths);
    let texts = |name: &str, site: &str, web_url: &str| (name.to_owned(), site.to_owned(), web_url.to_owned());
    assert_eq!(s.account(MARKETING).await.library().await.unwrap(), texts("Documents", "Marketing", ADDRESS));
    assert_eq!(s.account(OWN).await.library().await.unwrap(), texts("", "", ""));

    s.sign_in(OWN, "lib-code").await;
    s.signed_in(MARKETING).await;
    let home = tempfile::tempdir().unwrap();
    let (name, message) = refusal(s.manager.add_library(s.library_sign_in(MARKETING).await, ADDRESS, home.path().to_str().unwrap()).await);
    assert!(name == FAILED && message == "this library is already added as 'Marketing - Documents'", "{name}: {message}");
}

/// The own OneDrive's sign-in signs the library in with a key of its own, on the library's drive.
/// Removing the library leaves the own OneDrive signed in; `SignOut` of the library signs both out.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_library_is_signed_in_and_out_with_the_own_onedrive_and_removed_alone() {
    let entries = [own_entry(), library_entry(MARKETING, "Marketing", "b!L1")];
    let s = Setup::with(&entries, OwnDrive::D1).await;
    s.sign_in(OWN, "lib-code").await;
    s.signed_in(MARKETING).await;
    s.signed_in(OWN).await;
    assert_eq!((s.key(OWN).as_deref(), s.key(MARKETING).as_deref()), (Some("RT-1"), Some("RT-2")));
    let library = s.service(MARKETING).state().get();
    assert_eq!((library.quota.total, library.email.as_str(), library.published_error()), (70, "P1@contoso.com", String::new()));
    let shown = s.account(MARKETING).await;
    assert_eq!(shown.all_files_consent().await.unwrap(), "not-needed");

    s.account(MARKETING).await.sign_out().await.unwrap();
    assert_eq!(s.states(&[OWN, MARKETING]), [SignInState::SignedOut; 2]);
    assert_eq!((s.key(OWN), s.key(MARKETING)), (None, None));

    let s = Setup::with(&entries, OwnDrive::D1).await;
    s.sign_in(OWN, "lib-code").await;
    s.signed_in(MARKETING).await;
    s.manager.remove(&account_path(MARKETING).unwrap().as_ref()).await.unwrap();
    assert_eq!((s.states(&[OWN]), s.key(OWN).as_deref()), (vec![SignInState::SignedIn], Some("RT-1")));
    assert_eq!((s.key(MARKETING), s.account_dirs()), (None, vec![OWN.to_owned()]));
    assert!(!s.config().contains("library") && s.config().contains("Work"), "{}", s.config());
}

/// A sign-in that allowed the person's own files alone is of no use to a library: it is given no key,
/// and stays signed out.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_library_gets_no_key_from_a_sign_in_that_does_not_reach_it() {
    let s = Setup::with(&[own_entry(), library_entry(MARKETING, "Marketing", "b!L1")], OwnDrive::D1).await;
    s.sign_in(OWN, "own-code").await;
    s.signed_in(OWN).await;
    eventually("the library was thought of", || async {
        s.server.received_requests().await.unwrap().iter().any(|request| String::from_utf8_lossy(&request.body).contains("refresh_token=RT-OWN"))
    })
    .await;
    // Over once a sign-out, which waits for the sharing, has gone through: the library had no key by then.
    let library = s.service(MARKETING);
    let mut states = library.state().subscribe();
    s.account(OWN).await.sign_out().await.unwrap();
    assert_eq!((states.borrow_and_update().state, s.key(MARKETING)), (SignInState::SignedOut, None));
    let asked = s.server.received_requests().await.unwrap();
    assert!(!asked.iter().any(|request| request.headers.get("authorization").is_some_and(|value| value == "Bearer AT-OWN2")), "its token was used for nothing");
}

/// A person with no OneDrive of their own signs in to a library, and another of theirs gets a key
/// from it. Signing in to a OneDrive says there is none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_person_with_no_onedrive_has_libraries() {
    let s = Setup::with(&[library_entry(MARKETING, "Marketing", "b!L1"), library_entry(SALES, "Sales", "b!L2")], OwnDrive::None).await;
    s.sign_in(MARKETING, "lib-code").await;
    s.signed_in(MARKETING).await;
    s.signed_in(SALES).await;
    assert_eq!((s.key(MARKETING).as_deref(), s.key(SALES).as_deref()), (Some("RT-1"), Some("RT-2")));
    assert_eq!([MARKETING, SALES].map(|id| s.service(id).state().get().quota.total), [70, 80]);

    let mut ended = s.manager.receive_sign_in_finished().await.unwrap();
    let (_, url) = s.manager.sign_in("", "", "read-only").await.unwrap();
    simulate_browser(&url, "code=lib-code").await;
    assert_eq!(next_end(&mut ended).await.2, "This Microsoft account has no OneDrive of its own.");
}

/// A library's sign-in is its person's: another person's is refused, whatever they reach, and so
/// is another person's for a switch to read-write; the person's own switches it, with the
/// permission for all files.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_librarys_sign_in_is_known_by_its_person() {
    let s = Setup::with(&[library_entry(MARKETING, "Marketing", "b!L1")], OwnDrive::D1).await;
    let library = s.service(MARKETING);
    s.sign_in(MARKETING, "other-code").await;
    let refused = wait_for(library.state(), |s| !s.published_error().is_empty()).await;
    assert!(refused.published_error().contains("You signed in as a different Microsoft account"), "{}", refused.published_error());
    assert_eq!((refused.state, s.key(MARKETING)), (SignInState::SignedOut, None));

    s.sign_in(MARKETING, "lib-code").await;
    s.signed_in(MARKETING).await;
    let asked_to_write = async |code: &str| {
        let url = s.account(MARKETING).await.set_mode("read-write", false).await.unwrap();
        assert!(url.contains("Files.ReadWrite.All"), "{url}");
        simulate_browser(&url, &format!("code={code}")).await;
    };
    asked_to_write("other-code").await;
    let refused = wait_for(library.state(), |s| !s.published_error().is_empty()).await;
    assert!(refused.published_error().contains("as a different Microsoft account"), "{}", refused.published_error());
    assert_eq!((library.mode(), s.key(MARKETING).as_deref()), (Mode::ReadOnly, Some("RT-1")));
    asked_to_write("write-code").await;
    // Allowed; with no folder nobody has asked SharePoint for the library's rules yet.
    wait_for(library.state(), |s| s.writes_refusal == Some(WritesRefusal::Library(LibraryReadOnly::NotChecked)) && s.published_error().is_empty()).await;
    assert_eq!(s.key(MARKETING).as_deref(), Some("RT-W"));
    let account = s.account(MARKETING).await;
    assert_eq!(account.library_read_only().await.unwrap(), "not-checked");
    assert_eq!(account.set_mode("read-write", false).await.unwrap(), "", "no other sign-in");

    // Read-only and back: allowed before, so with no page. The library's rules are asked for anew.
    account.set_mode("read-only", false).await.unwrap();
    assert_eq!((library.configured_mode(), account.library_read_only().await.unwrap().as_str()), (Mode::ReadOnly, ""));
    assert_eq!(account.set_mode("read-write", false).await.unwrap(), "", "allowed before");
    assert_eq!((library.configured_mode(), account.library_read_only().await.unwrap().as_str()), (Mode::ReadWrite, "not-checked"));
}

/// A library signed in to read alone: SharePoint counts the person's rights within what K1Drive was
/// allowed, so "view-only", kept by a build that took it for the person's, gives way to that K1Drive
/// may not write. Nothing is said while the library is read-only by choice, and two-way sync asks
/// Microsoft's page for the permission.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_library_added_to_read_alone_can_be_turned_two_way() {
    let s = Setup::with(&[library_entry(MARKETING, "Marketing", "b!L1")], OwnDrive::D1).await;
    s.sign_in(MARKETING, "lib-code").await;
    s.signed_in(MARKETING).await;
    let (library, account) = (s.service(MARKETING), s.account(MARKETING).await);
    FolderDrive::library_rule_read(&*library, &Ok(Some(LibraryReadOnly::ViewOnly)));
    assert_eq!(account.two_way_sync_ruled_out_by().await.unwrap(), "view-only");
    let refused = account.set_mode("read-write", false).await.unwrap_err();
    assert!(refused.to_string().contains("you can only view the library"), "{refused}");

    FolderDrive::library_rule_read(&*library, &Ok(Some(LibraryReadOnly::WritesNotGranted)));
    assert_eq!((account.two_way_sync_ruled_out_by().await.unwrap(), account.library_read_only().await.unwrap()), Default::default());
    let url = account.set_mode("read-write", false).await.unwrap();
    assert!(url.contains("Files.ReadWrite.All"), "{url}");
    simulate_browser(&url, "code=write-code").await;
    wait_for(library.state(), |s| s.writes_refusal == Some(WritesRefusal::Library(LibraryReadOnly::NotChecked))).await;
    FolderDrive::library_rule_read(&*library, &Ok(None));
    assert_eq!((library.mode(), account.library_read_only().await.unwrap().as_str()), (Mode::ReadWrite, ""));
}

/// An account that repeats another's library is held back, saying why. The others go on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_library_that_repeats_another_is_held_back() {
    let s = Setup::with(&[library_entry(MARKETING, "Marketing", "b!L1"), library_entry(SALES, "Copy", "b!L1")], OwnDrive::D1).await;
    let home = tempfile::tempdir().unwrap();
    let copy = FolderProxy::builder(&s.client).path(account_path(SALES).unwrap()).build().await.unwrap();
    let (_, message) = refusal(copy.register(home.path().to_str().unwrap()).await);
    assert!(message.contains("it is the same library as \"Marketing - Documents\""), "{message}");
}

/// The OneDrive of a library's person is added from the library's sign-in: with no browser where they
/// allowed enough, and as that person in the browser for two-way sync they never allowed. It is
/// added once, and `Person` says the two are one sign-in.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_onedrive_of_a_librarys_person_is_added_from_its_sign_in() {
    let s = Setup::with(&[library_entry(MARKETING, "Marketing", "b!L1")], OwnDrive::D1).await;
    let library = account_path(MARKETING).unwrap();
    let (name, message) = refusal(s.manager.sign_in_beside(&library, "read-only").await);
    assert!(name == FAILED && message.contains("signed out"), "{name}: {message}");
    s.sign_in(MARKETING, "lib-code").await;
    s.signed_in(MARKETING).await;

    let mut ended = s.manager.receive_sign_in_finished().await.unwrap();
    let (number, url) = s.manager.sign_in_beside(&library, "read-write").await.unwrap();
    assert!(url.contains("login_hint=P1%40contoso.com") && url.contains("Files.ReadWrite"), "{url}");
    assert_eq!(s.manager.list().await.unwrap().len(), 1);
    assert!(s.manager.cancel_sign_in(number).await.unwrap());
    assert_eq!(next_end(&mut ended).await.1, "cancelled");

    let (number, url) = s.manager.sign_in_beside(&library, "read-only").await.unwrap();
    assert_eq!(url, "", "no browser is needed");
    assert_eq!(next_end(&mut ended).await, (number, "signed-in".to_owned(), "P1@contoso.com".to_owned()));
    let own = s.manager.list().await.unwrap().pop().unwrap();
    let id = own.as_str().rsplit('/').next().unwrap().to_owned();
    s.signed_in(&id).await;
    assert_eq!((s.key(&id).as_deref(), s.key(MARKETING).as_deref()), (Some("RT-2"), Some("RT-1")));
    let own = s.account(&id).await;
    assert_eq!((own.person().await.unwrap(), own.library().await.unwrap().0), ("P1".to_owned(), String::new()));
    assert_eq!(s.account(MARKETING).await.person().await.unwrap(), "P1");

    let (_, url) = s.manager.sign_in_beside(&library, "read-only").await.unwrap();
    assert_eq!((url.as_str(), next_end(&mut ended).await.1.as_str()), ("", "already-added"));

    // A sign-out forgets the name and the email, not whose sign-in it is.
    own.sign_out().await.unwrap();
    assert_eq!((own.email().await.unwrap(), own.person().await.unwrap()), (String::new(), "P1".to_owned()));
}
