//! The SharePoint document libraries of an account over a private bus, against a fake Microsoft
//! (wiremock): found once the account has the consent to find them, loaded from `config.toml`, refused
//! with nothing left behind, held back, waiting while the account does not reach them, and gone
//! with a removal of theirs or of their account. And the checked-in XML of the interfaces
//! `Libraries` and `Library` against the live ones.
//!
//! No library here has a folder that is mounted: that one is added, read and removed in
//! `k1drivectl`'s `tests/sync_cli/library.rs`, in the VM.

mod common;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use common::*;
use k1drive_dbus::accounts::{AccountProxy, AccountsProxy, FilesProxy, FolderProxy, LibrariesProxy, LibraryProxy};
use k1drive_dbus::overall::Reason;
use k1drive_dbus::rows::{SharePointLibrary, SharePointSite};
use k1drive_dbus::testing::TestBus;
use k1drive_dbus::{error_name, library_path, ACCOUNTS_PATH, FOLDER_INTERFACE_NAME, LIBRARIES_INTERFACE_NAME, LIBRARY_INTERFACE_NAME};
use k1drived::account::all_files_consent::AllFilesConsent;
use k1drived::account::folder_drive::{FolderDrive, ReadRefusal};
use k1drived::account::testing::SecretMemoryStore;
use k1drived::config::{DriveId, Mode, Paths};
use k1drived::daemon::manager::{Account, AccountManager, Bus, Library};
use k1drived::daemon::startup::Daemon;
use k1drived::dbus::export::OnBus;
use serde_json::json;
use wiremock::matchers::{body_string_contains, header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};
use zbus::OwnedObjectPath;

const LIBRARIES_XML: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dbus/io.github.kartas39.K1Drive.Libraries.xml"));
const LIBRARY_XML: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dbus/io.github.kartas39.K1Drive.Library.xml"));

const WIDE: &str = "Files.Read.All Sites.Read.All User.Read offline_access";
const ACCOUNT: &str = "3f9a1c0e5b7d";
const MARKETING: &str = "8c21d07a44e1";
const ADDRESS: &str = "https://h.example/sites/Marketing/Shared%20Documents";
const INVALID_ARGS: &str = "org.freedesktop.DBus.Error.InvalidArgs";
const FAILED: &str = "org.freedesktop.DBus.Error.Failed";

/// Beyond `mock_microsoft`: the account is an organization's, the code `lib-code` grants
/// [`WIDE`] (AT-LIB), and the site `Marketing` has the library `Documents`, the drive b!L1.
async fn mock_sharepoint(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/me/drive"))
        .and(query_param("$select", "driveType"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"driveType": "business"})))
        .with_priority(1)
        .mount(server)
        .await;
    Mock::given(method("POST"))
        .and(path(TOKEN_PATH))
        .and(body_string_contains("code=lib-code"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"access_token": "AT-LIB", "expires_in": 3600, "refresh_token": "RT-LIB", "scope": WIDE})))
        .with_priority(1)
        .mount(server)
        .await;
    let site = json!({"id": "S1", "displayName": "Marketing", "webUrl": "https://h.example/sites/Marketing"});
    let library = json!({"id": "b!L1", "name": "Documents", "driveType": "documentLibrary", "webUrl": ADDRESS});
    for (route, answer) in [
        ("/me", json!({"displayName": "Test User", "userPrincipalName": "test@outlook.com"})),
        ("/me/drive", json!({"id": "D1", "quota": {"used": 1, "total": 2}})),
        ("/me/followedSites", json!({"value": [site]})),
        ("/sites/h.example:/sites/Marketing", site.clone()),
        ("/sites/S1/drives", json!({"value": [library]})),
    ] {
        Mock::given(method("GET"))
            .and(path(route))
            .and(header("authorization", "Bearer AT-LIB"))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer))
            .mount(server)
            .await;
    }
}

/// One `[[accounts.drives]]` of `config.toml`.
fn library_entry(id: &str, site: &str, drive: &str) -> String {
    format!("[[accounts.drives]]\nid = \"{id}\"\nname = \"Documents\"\nsite = \"{site}\"\nweb_url = \"{ADDRESS}\"\ndrive_id = \"{drive}\"\n")
}

/// `config.toml` with the account [`ACCOUNT`], `Work`, of the drive D1, and `rest` after it.
fn write_config(dir: &Path, rest: &str) {
    let account = format!("[[accounts]]\nid = \"{ACCOUNT}\"\nlabel = \"Work\"\nmode = \"read-only\"\nservice = \"onedrive\"\ndrive_id = \"D1\"\n{rest}");
    std::fs::write(Paths::in_dir(dir).config_file, account).unwrap();
}

struct Setup {
    daemon: Daemon,
    client: zbus::Connection,
    manager: AccountsProxy<'static>,
    libraries: LibrariesProxy<'static>,
    server: MockServer,
    dir: tempfile::TempDir,
    _bus: TestBus,
}

impl Setup {
    /// The daemon on a `config.toml` of [`write_config`], its account signed out.
    async fn with(rest: &str) -> Self {
        Self::on(rest, Arc::new(OnBus)).await
    }

    /// [`with`](Self::with), the daemon's objects served by `exports`.
    async fn on(rest: &str, exports: Arc<dyn Bus>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        write_config(dir.path(), rest);
        let server = MockServer::start().await;
        mock_sharepoint(&server).await;
        mock_microsoft(&server).await;
        let bus = TestBus::start();
        let options = k1drived::daemon::manager::Options {
            endpoints: endpoints(&server),
            secret_stores: Arc::new(SecretMemoryStore::default()).as_secret_service(),
            sign_in_timeout: Duration::from_secs(10),
            baloo: k1drived::desktop::baloo::Baloo::disabled,
            thumbnails: None,
            drive: k1drived::daemon::manager::own_drive(),
            bus: exports,
            proxy_environment: Default::default(),
            latest_release: None,
        };
        let daemon = start_daemon_with(&bus, dir.path(), options).await;
        let client = bus.connect().await;
        let uncached = zbus::proxy::CacheProperties::No;
        let manager = AccountsProxy::builder(&client).cache_properties(uncached).build().await.unwrap();
        let account = k1drive_dbus::account_path(ACCOUNT).unwrap();
        let libraries = LibrariesProxy::builder(&client).path(account).cache_properties(uncached).build().await.unwrap();
        Self { daemon, client, manager, libraries, server, dir, _bus: bus }
    }

    /// The account signs in, then gives the consent to find libraries.
    async fn consent(&self) {
        let account = self.account_proxy().await;
        let url = account.begin_sign_in().await.unwrap();
        assert_eq!(simulate_browser(&url, "code=good-code").await.status(), 200);
        // Its profile and its kind read too: what the consent's sign-in is pinned to, and whether
        // it is asked at all.
        eventually("signed in", || async { account.all_files_consent().await.unwrap() == "not-given" }).await;
        let url = account.begin_libraries_consent().await.unwrap();
        assert_eq!(simulate_browser(&url, "code=lib-code").await.status(), 200);
        eventually("the consent given", || async { account.libraries_consent().await.unwrap() == "given" }).await;
    }

    async fn account_proxy(&self) -> AccountProxy<'static> {
        AccountProxy::builder(&self.client).path(self.account()).cache_properties(zbus::proxy::CacheProperties::No).build().await.unwrap()
    }

    fn account(&self) -> OwnedObjectPath {
        k1drive_dbus::account_path(ACCOUNT).unwrap()
    }

    async fn folder(&self, path: &OwnedObjectPath) -> FolderProxy<'static> {
        FolderProxy::builder(&self.client).path(path.clone()).cache_properties(zbus::proxy::CacheProperties::No).build().await.unwrap()
    }

    fn config(&self) -> String {
        std::fs::read_to_string(Paths::in_dir(self.dir.path()).config_file).unwrap()
    }

    fn library_dir(&self, id: &str) -> std::path::PathBuf {
        Paths::in_dir(self.dir.path()).state_dir.join("accounts").join(ACCOUNT).join("libraries").join(id)
    }

    /// How many libraries have an object on the bus. The node above them is there only while one is.
    async fn library_objects(&self) -> usize {
        if !introspect(&self.client, self.account().as_str()).await.contains("<node name=\"Libraries\"") {
            return 0;
        }
        introspect(&self.client, &format!("{}/Libraries", self.account())).await.matches("<node name=").count()
    }

    /// The ids of the daemon's folders, as the registry has them.
    fn folders(&self) -> Vec<String> {
        self.daemon.manager.registry().accounts().iter().map(|folder| folder.id().to_string()).collect()
    }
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

/// Found once the account has the consent to find them, and refused before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_account_finds_its_libraries_once_it_has_the_consent() {
    let s = Setup::with("").await;
    let (name, message) = refusal(s.libraries.followed_sites().await);
    assert!(name == FAILED && message.contains("sign in"), "signed out: {name}: {message}");

    s.consent().await;

    let marketing = SharePointSite { id: "S1".into(), name: "Marketing".into(), web_url: "https://h.example/sites/Marketing".into() };
    assert_eq!(s.libraries.followed_sites().await.unwrap(), (vec![marketing], false));
    let documents = SharePointLibrary { name: "Documents".into(), web_url: ADDRESS.into() };
    assert_eq!(s.libraries.site_libraries("S1").await.unwrap(), (vec![documents], false));
}

/// Each refusal of `Add` leaves no library: not in `config.toml`, on the bus, among the daemon's
/// folders or on disk. The folder's refusals are the folder's own.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_library_that_is_refused_leaves_nothing_behind() {
    let s = Setup::with("").await;
    let home = tempfile::tempdir().unwrap();
    let (empty, full) = (home.path().join("Empty"), home.path().join("Full"));
    std::fs::create_dir(&empty).unwrap();
    std::fs::create_dir(&full).unwrap();
    std::fs::write(full.join("mine.txt"), "mine").unwrap();
    let add = async |address: &str, folder: &Path| refusal(s.libraries.add(address, folder.to_str().unwrap()).await);

    assert_eq!(add(ADDRESS, &empty).await.0, FAILED, "before the consent");
    s.consent().await;
    let before = s.config();
    let (name, message) = add("https://h.example/sites/Marketing/Other", &empty).await;
    assert!(name == INVALID_ARGS && message.contains("in no SharePoint library"), "{name}: {message}");
    for _ in 0..2 {
        assert_eq!(add(ADDRESS, &full).await.0, "io.github.kartas39.K1Drive.Error.NotEmpty");
        assert_eq!(s.config(), before);
    }
    assert!(s.libraries.list().await.unwrap().is_empty());
    assert_eq!(s.folders(), [ACCOUNT]);
    assert_eq!(s.library_objects().await, 0, "no object is left");
    let left: Vec<_> = std::fs::read_dir(s.library_dir("")).map(|dir| dir.flatten().collect()).unwrap_or_default();
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(std::fs::read_to_string(full.join("mine.txt")).unwrap(), "mine");
}

/// A bus on which no library can be put, which takes its time to say so.
struct NoLibraryExports;

#[async_trait::async_trait]
impl Bus for NoLibraryExports {
    async fn serve(&self, connection: &zbus::Connection, manager: &Arc<AccountManager>) -> zbus::Result<()> {
        OnBus.serve(connection, manager).await
    }

    async fn export(&self, connection: &zbus::Connection, manager: &Arc<AccountManager>, account: &Arc<Account>) -> zbus::Result<Vec<tokio::task::JoinHandle<()>>> {
        OnBus.export(connection, manager, account).await
    }

    async fn unexport(&self, connection: &zbus::Connection, path: &zbus::ObjectPath<'_>, partly: bool) -> zbus::Result<()> {
        OnBus.unexport(connection, path, partly).await
    }

    async fn export_library(&self, _connection: &zbus::Connection, _library: &Arc<Library>) -> zbus::Result<Vec<tokio::task::JoinHandle<()>>> {
        // Long enough for a `List` announced before this to reach the bus.
        tokio::time::sleep(Duration::from_millis(300)).await;
        Err(zbus::Error::Failure("no library on this bus".into()))
    }

    async fn unexport_library(&self, connection: &zbus::Connection, path: &zbus::ObjectPath<'_>, partly: bool) -> zbus::Result<()> {
        OnBus.unexport_library(connection, path, partly).await
    }

    async fn sign_in_finished(&self, connection: &zbus::Connection, sign_in: u32, outcome: &str, message: &str, account: &zbus::ObjectPath<'_>, listed: bool) -> zbus::Result<()> {
        OnBus.sign_in_finished(connection, sign_in, outcome, message, account, listed).await
    }
}

/// `Libraries.List` says no library before its objects are on the bus: a client reads them once,
/// as soon as it is told, and would take a library that is not there yet for one with no service.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_library_is_announced_only_once_it_is_on_the_bus() {
    use futures_util::{FutureExt, StreamExt};
    let s = Setup::on("", Arc::new(NoLibraryExports)).await;
    s.consent().await;
    let properties = zbus::fdo::PropertiesProxy::builder(&s.client).destination(k1drive_dbus::SERVICE_NAME).path(s.account()).build().await.unwrap();
    let mut changes = properties.receive_properties_changed().await.unwrap();
    let home = tempfile::tempdir().unwrap();
    let (name, message) = refusal(s.libraries.add(ADDRESS, home.path().to_str().unwrap()).await);
    assert!(name == FAILED && message.contains("no library on this bus"), "{name}: {message}");
    // What was sent before the refusal is here before it: one connection's messages keep their order.
    while let Some(Some(change)) = changes.next().now_or_never() {
        let args = change.args().unwrap();
        assert!(args.interface_name.as_str() != LIBRARIES_INTERFACE_NAME, "{args:?}");
    }
    assert!(s.libraries.list().await.unwrap().is_empty());
}

/// A library of `config.toml` is an object below its account's, not an account, with the
/// folder's interfaces; it can be added once; removed, it is gone everywhere.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_library_is_loaded_at_the_start_and_removed() {
    let s = Setup::with(&library_entry(MARKETING, "Marketing", "b!L1")).await;
    let library = library_path(ACCOUNT, MARKETING).unwrap();
    assert_eq!(s.manager.list().await.unwrap(), [s.account()], "a library is no account");
    assert_eq!(s.libraries.list().await.unwrap(), [library.clone()]);
    assert_eq!(s.folders(), [ACCOUNT, MARKETING]);
    let shown = LibraryProxy::new(&s.client, library.clone()).await.unwrap();
    assert_eq!((shown.id().await.unwrap().as_str(), shown.account().await.unwrap()), (MARKETING, s.account()));
    assert_eq!((shown.name().await.unwrap(), shown.site().await.unwrap(), shown.web_url().await.unwrap()), ("Documents".into(), "Marketing".into(), ADDRESS.into()));
    assert_eq!(s.folder(&library).await.state().await.unwrap(), "none");
    for (path, interface, xml) in [(s.account(), LIBRARIES_INTERFACE_NAME, LIBRARIES_XML), (library.clone(), LIBRARY_INTERFACE_NAME, LIBRARY_XML)] {
        let live = introspect(&s.client, path.as_str()).await;
        assert_eq!(signature_lines(&live, interface), signature_lines(xml, interface));
        assert!(!signature_lines(&live, FOLDER_INTERFACE_NAME).is_empty(), "{path}");
    }

    s.consent().await;
    let home = tempfile::tempdir().unwrap();
    let (name, message) = refusal(s.libraries.add(ADDRESS, home.path().to_str().unwrap()).await);
    assert!(name == FAILED && message == "this library is already added as 'Marketing - Documents'", "{name}: {message}");

    assert!(s.library_dir(MARKETING).is_dir());
    assert_eq!(refusal(s.libraries.remove(&s.account().as_ref()).await).0, INVALID_ARGS, "an account is no library");
    s.libraries.remove(&library.as_ref()).await.unwrap();
    assert!(s.libraries.list().await.unwrap().is_empty());
    assert_eq!(s.folders(), [ACCOUNT]);
    assert!(!s.library_dir(MARKETING).exists());
    assert!(s.config().contains("Work") && !s.config().contains("accounts.drives"), "{}", s.config());
    assert_eq!(s.library_objects().await, 0);
    assert_eq!(refusal(s.libraries.remove(&library.as_ref()).await).0, INVALID_ARGS);
}

/// A setting of a library's folder is the library's alone, and kept in its entry.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_librarys_folder_has_settings_of_its_own() {
    let s = Setup::with(&library_entry(MARKETING, "Marketing", "b!L1")).await;
    let (own, library) = (s.folder(&s.account()).await, s.folder(&library_path(ACCOUNT, MARKETING).unwrap()).await);
    library.set_ignore_patterns(&["*.tmp"]).await.unwrap();
    assert_eq!(library.ignore_patterns().await.unwrap(), ["*.tmp"]);
    assert_ne!(own.ignore_patterns().await.unwrap(), ["*.tmp"]);
    let entry = s.config().split("[[accounts.drives]]").nth(1).unwrap().to_owned();
    assert!(entry.contains("*.tmp"), "{entry}");
}

/// A library's folder may not be, hold or be in another's, an account's own included.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_library_takes_no_folder_that_overlaps_another() {
    let home = tempfile::tempdir().unwrap();
    let own = home.path().join("OneDrive");
    std::fs::create_dir_all(own.join("Marketing")).unwrap();
    // Recorded, and not the folder that is there, so nothing is mounted over it.
    let root = format!("[accounts.root]\npath = {:?}\nid = \"0b6a1c9e-3f2d-4a8b-9c7e-5d4f3a2b1c0e\"\nsource = \"onedrive\"\nbaloo_excluded = false\n", own.display().to_string());
    let s = Setup::with(&root).await;
    s.consent().await;
    for folder in [own.join("Marketing"), home.path().to_owned()] {
        let (name, message) = refusal(s.libraries.add(ADDRESS, folder.to_str().unwrap()).await);
        assert!(name == "io.github.kartas39.K1Drive.Error.Overlaps" && message.contains("Work"), "{name}: {message}");
    }
    assert!(s.libraries.list().await.unwrap().is_empty());
    assert_eq!(FilesProxy::new(&s.client).await.unwrap().item_state(own.join("Marketing/a").to_str().unwrap()).await.unwrap(), "not-managed");
}

/// A library that repeats another's drive is held back, saying why; one with no id of its own is
/// not loaded, and `Accounts.LastError` says so. The others go on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_library_that_repeats_another_is_held_back() {
    const COPY: &str = "5d4f3a2b1c0e";
    let s = Setup::with(&[library_entry(MARKETING, "Marketing", "b!L1"), library_entry(COPY, "Copy", "b!L1"), library_entry(MARKETING, "Again", "b!L3")].concat()).await;
    let paths = s.libraries.list().await.unwrap();
    assert_eq!(paths, [library_path(ACCOUNT, MARKETING).unwrap(), library_path(ACCOUNT, COPY).unwrap()]);
    let home = tempfile::tempdir().unwrap();
    s.consent().await;
    let (_, message) = refusal(s.folder(&paths[1]).await.register(home.path().to_str().unwrap()).await);
    assert!(message.contains("Marketing - Documents"), "{message}");
    let trouble = s.manager.last_error().await.unwrap();
    assert!(trouble.contains("the SharePoint library \"Again - Documents\" is not loaded"), "{trouble}");
}

/// The account's sign-out, and a sign-in that has not given the consent again, leave its
/// libraries waiting; they have the account's mode, and a switch to read-only reaches them at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_library_waits_while_its_account_does_not_reach_it() {
    let s = Setup::with(&library_entry(MARKETING, "Marketing", "b!L1")).await;
    let account = Arc::clone(&s.daemon.manager.accounts()[0]);
    let library = Arc::clone(&account.libraries()[0].sync);
    let on_bus = s.folder(&s.libraries.list().await.unwrap()[0]).await;
    let refused = async |wanted: Option<ReadRefusal>, reason: Reason| {
        eventually("the library follows its account", || async { library.folder_drive().availability().read_refusal == wanted }).await;
        assert_eq!(on_bus.overall().await.unwrap(), reason.into());
    };
    refused(Some(ReadRefusal::SignedOut), Reason::SignedOut).await;
    s.consent().await;
    refused(None, Reason::NoFolder).await;
    assert_eq!(library.folder_drive().availability().live_drive, DriveId::new("b!L1"), "its drive is its own");
    account.account.state().update(|state| {
        state.mode = Mode::ReadWrite;
        state.granted_scopes = "Files.Read.All Files.ReadWrite.All Sites.Read.All".into();
    });
    eventually("the library has its account's mode", || async { library.folder_lifecycle().mode() == Mode::ReadWrite }).await;
    account.account.state().update(|state| state.mode = Mode::ReadOnly);
    assert_eq!(library.folder_drive().availability().mode, Mode::ReadOnly, "at once");
    eventually("the library has its account's mode", || async { library.folder_lifecycle().mode() == Mode::ReadOnly }).await;

    // All files, and no sites: the library goes on, and only looking for one is refused.
    let give = |granted: &str| {
        account.account.state().update(|state| {
            state.granted_scopes = granted.into();
            state.wider_grant.clear();
        });
        account.account.drive_seen("D1");
    };
    give("Files.Read.All User.Read offline_access");
    assert_eq!(library.folder_drive().availability().read_refusal, None);
    let home = tempfile::tempdir().unwrap();
    for (name, message) in [refusal(s.libraries.followed_sites().await), refusal(s.libraries.add(ADDRESS, home.path().to_str().unwrap()).await)] {
        assert!(name == FAILED && message.contains("allow access to them first"), "{name}: {message}");
    }
    give(WIDE);
    s.libraries.followed_sites().await.unwrap();

    // The grant without the consent, as after a sign-in that did not ask for it again.
    account.account.state().update(|state| state.all_files_consent = AllFilesConsent::NotGiven);
    refused(Some(ReadRefusal::ConsentMissing), Reason::ConsentMissing).await;
    let home = tempfile::tempdir().unwrap();
    let (name, message) = refusal(on_bus.register(home.path().to_str().unwrap()).await);
    assert!(name.ends_with(".ConsentMissing") && message.contains("allow access to all files"), "{name}: {message}");

    account.account.sign_out().await.unwrap();
    refused(Some(ReadRefusal::SignedOut), Reason::SignedOut).await;
    assert_eq!(s.libraries.list().await.unwrap().len(), 1, "it stays the account's");
    s.consent().await;
    refused(None, Reason::NoFolder).await;
    assert!(!s.server.received_requests().await.unwrap().is_empty());
}

/// An account that is to turn read-only says what is unsent in all its folders, and a library
/// that is removed leaves nothing to wait for.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_unsent_in_a_library_holds_back_its_accounts_switch_to_read_only() {
    let s = Setup::with(&library_entry(MARKETING, "Marketing", "b!L1")).await;
    s.consent().await;
    let account = Arc::clone(&s.daemon.manager.accounts()[0]);
    let config = account.account.config();
    let wish = |account: &mut k1drived::config::AccountConfig| {
        (account.mode, account.read_only_wanted) = (Mode::ReadWrite, true);
        Ok::<_, k1drived::config::ConfigError>(())
    };
    config.update_account(&account.id, wish).unwrap();
    account.account.state().update(|state| state.granted_scopes = "Files.Read.All Files.ReadWrite.All Sites.Read.All".into());
    account.account.drive_seen("D1");
    let shown = || account.account.state().get().read_only_wish.map(|wish| wish.unsent);
    account.account.tell_unsent_count(2);
    account.libraries()[0].sync.folder_drive().tell_unsent_count(3);
    assert_eq!(shown(), Some(5));

    let library = s.libraries.list().await.unwrap().remove(0);
    s.libraries.remove(&library.as_ref()).await.unwrap();
    eventually("the switch made by itself", || async { account.account.configured_mode() == Mode::ReadOnly && shown().is_none() }).await;
}

/// `Accounts.Remove` takes the account's libraries with it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_removed_account_takes_its_libraries_with_it() {
    let s = Setup::with(&library_entry(MARKETING, "Marketing", "b!L1")).await;
    s.manager.remove(&s.account().as_ref()).await.unwrap();
    assert!(s.folders().is_empty() && !s.config().contains("accounts"), "{}", s.config());
    assert!(!s.library_dir(MARKETING).exists());
    let objects = introspect(&s.client, ACCOUNTS_PATH).await;
    assert!(!objects.contains("<node name="), "{objects}");
    let gone = LibraryProxy::new(&s.client, library_path(ACCOUNT, MARKETING).unwrap()).await.unwrap().id().await.unwrap_err();
    assert!(error_name(&gone).is_some() || matches!(gone, zbus::Error::FDO(_)), "{gone:?}");
}
