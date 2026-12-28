//! The drives of one sign-in (#70), against a fake Microsoft (wiremock): a sign-in of one signs in
//! those that were signed out, each with a refresh token of its own, and a sign-out signs them all
//! out; another person, and the same person with another app registration, are left alone. And the
//! same over a private bus, for an account `Accounts.SignIn` adds.
//!
//! The person has the drive DA by the refresh token RT-a and DB by the one it gives, RT-b: two
//! drives of one person, as an account and its library are.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use k1drive_dbus::accounts::{AccountProxy, AccountsProxy};
use k1drive_dbus::testing::TestBus;
use k1drive_oauth::secret::{RefreshTokenMemoryStore, RefreshTokenStore};
use k1drive_proxy::http_client::HttpClient;
use k1drived::account::all_files_consent::AllFilesConsent;
use k1drived::account::secret::SecretId;
use k1drived::account::state::SignInState;
use k1drived::account::testing::SecretMemoryStore;
use k1drived::account::{AccountService, Siblings};
use k1drived::config::{AccountId, AppRegistration, ConfigError, ConfigStore, DriveId, Mode, Paths};
use serde_json::json;
use wiremock::matchers::{body_string_contains, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// All the person ever allowed, which every answer of Microsoft's lists.
const EVERYTHING: &str = "Files.Read Files.ReadWrite User.Read";

/// The code `code-a` signs in as the person P1 (AT-a, RT-a, drive DA), and a refresh with RT-a
/// answers `given`.
async fn mock_person(server: &MockServer, given: ResponseTemplate) {
    let tokens = |who: &str| json!({"access_token": format!("AT-{who}"), "expires_in": 3600, "refresh_token": format!("RT-{who}"), "scope": EVERYTHING});
    let answers = [
        ("code=code-a", ResponseTemplate::new(200).set_body_json(tokens("a"))),
        ("refresh_token=RT-a", given),
        ("refresh_token=RT-b", ResponseTemplate::new(200).set_body_json(tokens("b"))),
    ];
    for (asked, answer) in answers {
        Mock::given(method("POST")).and(path(TOKEN_PATH)).and(body_string_contains(asked)).respond_with(answer).mount(server).await;
    }
    for (token, drive) in [("AT-a", "DA"), ("AT-b", "DB")] {
        let bearer = || header("authorization", format!("Bearer {token}"));
        let drive = json!({"id": drive, "driveType": "business", "quota": {"used": 1u64, "total": 2u64}});
        Mock::given(method("GET")).and(path("/me/drive")).and(bearer()).respond_with(ResponseTemplate::new(200).set_body_json(drive)).mount(server).await;
        let me = json!({"id": "P1", "displayName": "Ann", "mail": "ann@contoso.com"});
        Mock::given(method("GET")).and(path("/me")).and(bearer()).respond_with(ResponseTemplate::new(200).set_body_json(me)).mount(server).await;
    }
}

/// The refresh with RT-a that gives the sign-in of the other drive.
fn a_sign_in_for_b() -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({"access_token": "AT-b", "expires_in": 3600, "refresh_token": "RT-b", "scope": EVERYTHING}))
}

struct Drives {
    server: MockServer,
    dir: tempfile::TempDir,
    config: Arc<ConfigStore>,
    siblings: Arc<Siblings>,
}

impl Drives {
    async fn new(given: ResponseTemplate) -> Self {
        let server = MockServer::start().await;
        mock_person(&server, given).await;
        let dir = tempfile::tempdir().unwrap();
        let config = Arc::new(ConfigStore::open(&Paths::in_dir(dir.path())));
        Self { server, dir, config, siblings: Arc::default() }
    }

    /// A signed-out account whose entry records `person`, `drive`, `registration` and `mode`.
    fn account(&self, person: &str, drive: &str, registration: &AppRegistration, mode: Mode) -> (Arc<AccountService>, Arc<RefreshTokenMemoryStore>) {
        let id = self.config.add_account(&format!("{person} {drive}")).unwrap().id;
        self.config
            .update_account(&id, |account| {
                account.person = person.into();
                account.drive_id = DriveId::new(drive);
                account.mode = mode;
                account.set_app_registration(registration);
                Ok::<_, ConfigError>(())
            })
            .unwrap();
        let store = Arc::new(RefreshTokenMemoryStore::default());
        let paths = Paths::in_dir(self.dir.path()).account(&id).unwrap();
        let service = AccountService::new(
            Arc::clone(&self.config),
            &id,
            paths,
            endpoints(&self.server),
            store.clone(),
            Duration::from_secs(10),
            &HttpClient::direct(),
            None,
        );
        self.siblings.add(&service);
        (service, store)
    }
}

async fn sign_in(account: &Arc<AccountService>) {
    let url = account.begin_sign_in().await.unwrap();
    simulate_browser(&url, "code=code-a").await;
    wait_for(account.state(), |s| s.state == SignInState::SignedIn && s.quota.total != 0).await;
}

fn state(account: &AccountService) -> SignInState {
    account.state().get().state
}

/// A sign-in of one drive signs its neighbour in, with a refresh token of the neighbour's own and
/// no browser; the one that gave it keeps its own. Another person's drive and the person's drive
/// with another app registration stay signed out.
#[tokio::test]
async fn a_sign_in_of_one_drive_signs_its_neighbour_in() {
    let drives = Drives::new(a_sign_in_for_b()).await;
    let own = own_registration();
    let (a, a_secrets) = drives.account("P1", "DA", &own, Mode::ReadOnly);
    let (b, b_secrets) = drives.account("P1", "DB", &own, Mode::ReadOnly);
    let (stranger, _) = drives.account("P2", "DC", &own, Mode::ReadOnly);
    let (elsewhere, _) = drives.account("P1", "DD", &AppRegistration::BuiltIn, Mode::ReadOnly);

    sign_in(&a).await;
    let b_now = wait_for(b.state(), |s| s.state == SignInState::SignedIn && s.quota.total != 0).await;

    assert_eq!((b_now.email.as_str(), b_now.live_drive.as_str()), ("ann@contoso.com", "db"));
    assert_eq!((a_secrets.current().as_deref(), b_secrets.current().as_deref()), (Some("RT-a"), Some("RT-b")));
    assert_eq!((state(&stranger), state(&elsewhere)), (SignInState::SignedOut, SignInState::SignedOut));
}

/// A read-write neighbour is read-write again with the sign-in it is given. While it writes, the
/// read-only drive says nothing of the wider grant Microsoft answers it with; with no neighbour
/// that writes it does, as an account always did.
#[tokio::test]
async fn a_read_write_neighbour_writes_again_and_the_read_only_drive_does_not_complain_of_its_grant() {
    let drives = Drives::new(a_sign_in_for_b()).await;
    let own = own_registration();
    let (a, _) = drives.account("P1", "DA", &own, Mode::ReadOnly);
    let (b, _) = drives.account("P1", "DB", &own, Mode::ReadWrite);
    sign_in(&a).await;
    wait_for(b.state(), |s| s.state == SignInState::SignedIn && s.quota.total != 0).await;
    assert_eq!((a.mode(), b.mode()), (Mode::ReadOnly, Mode::ReadWrite));
    assert_eq!((a.state().get().published_error(), b.state().get().published_error()), (String::new(), String::new()));

    let alone = Drives::new(a_sign_in_for_b()).await;
    let (a, _) = alone.account("P1", "DA", &own, Mode::ReadOnly);
    sign_in(&a).await;
    assert!(a.state().get().published_error().contains("can also change files"), "{}", a.state().get().published_error());
}

/// Microsoft gives no sign-in for the neighbour: it stays signed out, and the drive that signed in
/// stays signed in.
#[tokio::test]
async fn a_neighbour_that_gets_no_sign_in_stays_signed_out() {
    let refused = ResponseTemplate::new(400).set_body_json(json!({"error": "invalid_grant", "error_description": "AADSTS50173"}));
    let drives = Drives::new(refused).await;
    let own = own_registration();
    let (a, a_secrets) = drives.account("P1", "DA", &own, Mode::ReadOnly);
    let (b, b_secrets) = drives.account("P1", "DB", &own, Mode::ReadOnly);
    sign_in(&a).await;
    let server = &drives.server;
    eventually("the refresh for the neighbour", || async {
        server.received_requests().await.unwrap().iter().any(|request| String::from_utf8_lossy(&request.body).contains("refresh_token=RT-a"))
    })
    .await;
    // The sharing is over once a sign-out, which waits for it, has gone through.
    b.sign_out_everywhere().await.unwrap();
    assert_eq!((state(&b), b_secrets.current()), (SignInState::SignedOut, None));
    assert_eq!((state(&a), a_secrets.current()), (SignInState::SignedOut, None), "signed out with its neighbour");
}

/// A sign-out goes over the whole sign-in. A drive whose key the secret store does not delete
/// stays signed in and says why; the others are signed out all the same.
#[tokio::test]
async fn a_sign_out_signs_every_neighbour_out_but_one_whose_key_stays() {
    let drives = Drives::new(a_sign_in_for_b()).await;
    let own = own_registration();
    let (a, a_secrets) = drives.account("P1", "DA", &own, Mode::ReadOnly);
    let (b, b_secrets) = drives.account("P1", "DB", &own, Mode::ReadOnly);
    sign_in(&a).await;
    wait_for(b.state(), |s| s.state == SignInState::SignedIn && s.quota.total != 0).await;

    b_secrets.set_locked(true);
    a.sign_out_everywhere().await.unwrap();
    assert_eq!((state(&a), a_secrets.current()), (SignInState::SignedOut, None));
    assert_eq!(state(&b), SignInState::SignedIn);
    let said = b.state().get().published_error();
    assert!(said.starts_with("This drive is still signed in"), "{said}");

    b_secrets.set_locked(false);
    a.sign_out_everywhere().await.unwrap();
    assert_eq!((state(&b), b_secrets.current()), (SignInState::SignedOut, None), "from the drive that is signed out already");
}

/// An account of 0.6.3, whose entry names no person, records them at the first read of its info,
/// with no sign-in; one whose sign-in reaches another drive than its own does not.
#[tokio::test]
async fn an_account_whose_person_is_not_recorded_records_them_at_a_start() {
    let drives = Drives::new(a_sign_in_for_b()).await;
    let own = own_registration();
    let (own_drive, own_secrets) = drives.account("", "DB", &own, Mode::ReadOnly);
    let (other_drive, other_secrets) = drives.account("", "DX", &own, Mode::ReadOnly);
    for (account, secrets) in [(&own_drive, own_secrets), (&other_drive, other_secrets)] {
        secrets.store("RT-b").await.unwrap();
        account.startup().await;
        wait_for(account.state(), |s| s.quota.total != 0).await;
    }
    let person = |account: &AccountService| drives.config.account(account.id()).unwrap().person;
    assert_eq!((person(&own_drive).as_str(), person(&other_drive).as_str()), ("P1", ""));
}

/// Over the bus: an account that `Accounts.SignIn` adds signs in the drive of the same person that
/// was signed out; the new entry records the person, and `Account.SignOut` signs both out.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_account_added_signs_its_neighbour_in_and_a_sign_out_signs_both_out() {
    let bus = TestBus::start();
    let server = MockServer::start().await;
    mock_person(&server, a_sign_in_for_b()).await;
    let dir = tempfile::tempdir().unwrap();
    let b = AccountId::new("3f9a1c0e5b7d");
    std::fs::write(
        dir.path().join("config.toml"),
        "[[accounts]]\nid = \"3f9a1c0e5b7d\"\nlabel = \"B\"\nmode = \"read-only\"\nservice = \"onedrive\"\ndrive_id = \"DB\"\nperson = \"P1\"\n",
    )
    .unwrap();
    let secrets = Arc::new(SecretMemoryStore::default());
    let daemon = start_daemon(&bus, dir.path(), endpoints(&server), secrets.clone(), Duration::from_secs(10)).await;
    let client = bus.connect().await;
    let manager = AccountsProxy::builder(&client).cache_properties(zbus::proxy::CacheProperties::No).build().await.unwrap();
    let (_, url) = manager.sign_in("", "", "read-only").await.unwrap();
    simulate_browser(&url, "code=code-a").await;
    let services = || daemon.manager.accounts().iter().map(|account| Arc::clone(&account.account)).collect::<Vec<_>>();
    eventually("both signed in", || async { services().len() == 2 && services().iter().all(|s| s.state().get().quota.total != 0) }).await;
    let new = services()[1].id().clone();
    assert_eq!(daemon.manager.config().account(&new).unwrap().person, "P1");
    let key = |id: &AccountId| secrets.current(&SecretId::AccountToken(id.clone()));
    assert_eq!((key(&new).as_deref(), key(&b).as_deref()), (Some("RT-a"), Some("RT-b")));

    let account = AccountProxy::builder(&client).path(daemon.manager.accounts()[1].path.clone()).build().await.unwrap();
    account.sign_out().await.unwrap();
    assert!(services().iter().all(|s| s.state().get().state == SignInState::SignedOut));
    assert_eq!((key(&new), key(&b)), (None, None));
}

/// How many refreshes were sent with `refresh_token`.
async fn refreshes_with(server: &MockServer, refresh_token: &str) -> usize {
    let requests = server.received_requests().await.unwrap();
    requests.iter().filter(|request| String::from_utf8_lossy(&request.body).contains(&format!("refresh_token={refresh_token}"))).count()
}

/// What the person allows in one drive counts in the others at once, not with their next token: a
/// neighbour that is signed in asks for a fresh one, once, and asks nobody in its turn. One that
/// gets no answer goes on as it was.
#[tokio::test]
async fn what_one_drive_is_allowed_its_neighbour_has_at_once() {
    const MORE: &str = "Files.Read Files.Read.All Files.ReadWrite Files.ReadWrite.All User.Read";
    for (answer, consent) in [
        (ResponseTemplate::new(200).set_body_json(json!({"access_token": "AT-b", "expires_in": 3600, "scope": MORE})), AllFilesConsent::Given),
        (ResponseTemplate::new(503), AllFilesConsent::NotGiven),
    ] {
        let drives = Drives::new(a_sign_in_for_b()).await;
        let own = own_registration();
        let (a, _) = drives.account("P1", "DA", &own, Mode::ReadOnly);
        let (b, b_secrets) = drives.account("P1", "DB", &own, Mode::ReadWrite);
        sign_in(&a).await;
        let b_now = wait_for(b.state(), |s| s.state == SignInState::SignedIn && s.quota.total != 0 && s.account_kind.is_some()).await;
        assert_eq!(b_now.all_files_consent, AllFilesConsent::NotGiven);
        let before = (refreshes_with(&drives.server, "RT-a").await, refreshes_with(&drives.server, "RT-b").await);

        Mock::given(method("POST")).and(path(TOKEN_PATH)).and(body_string_contains("refresh_token=RT-b")).respond_with(answer).with_priority(1).mount(&drives.server).await;
        let allowed = json!({"access_token": "AT-a", "expires_in": 3600, "refresh_token": "RT-a", "scope": MORE});
        Mock::given(method("POST")).and(path(TOKEN_PATH)).and(body_string_contains("code=code-more")).respond_with(ResponseTemplate::new(200).set_body_json(allowed)).mount(&drives.server).await;
        let url = a.begin_all_files_consent().await.unwrap();
        simulate_browser(&url, "code=code-more").await;
        let server = &drives.server;
        eventually("the neighbour asks", || async move { refreshes_with(server, "RT-b").await > before.1 }).await;
        wait_for(b.state(), |s| s.all_files_consent == consent).await;
        tokio::time::sleep(Duration::from_millis(200)).await;

        assert_eq!((refreshes_with(server, "RT-a").await, refreshes_with(server, "RT-b").await), (before.0, before.1 + 1), "nothing goes round");
        assert!(b.tokens().access_token().await.is_ok(), "the token it had serves on where no other came");
        assert_eq!((state(&b), b.mode(), b_secrets.current().as_deref()), (SignInState::SignedIn, Mode::ReadWrite, Some("RT-b")));
        a.sign_out_everywhere().await.unwrap();
        assert_eq!((state(&a), state(&b), b_secrets.current()), (SignInState::SignedOut, SignInState::SignedOut, None));
    }
}
