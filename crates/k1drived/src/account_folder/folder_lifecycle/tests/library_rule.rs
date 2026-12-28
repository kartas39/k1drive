use std::sync::Arc;
use std::time::Duration;

use k1drive_cloud::{CloudDrive, LibraryReadOnly};
use k1drive_oauth::secret::RefreshTokenMemoryStore;
use serde_json::json;
use wiremock::matchers::{method, path, path_regex, query_param};
use wiremock::{Mock, ResponseTemplate};

use crate::account::folder_drive::FolderDrive;
use crate::account::state::{SignInState, WritesRefusal};
use crate::account::testing::single_account;
use crate::account::{AccountFolder, AccountService};
use crate::account_folder::folder_lifecycle::mode::watch_account;
use crate::account_folder::folder_lifecycle::staged_folder::{end_running_sync, stage_running_sync_from};
use crate::account_folder::testing::wiring;
use crate::cloud_drives::CloudDrives;
use crate::cloud_service::ServiceEndpoints;
use crate::config::{ConfigError, ConfigStore, DriveId, LibraryConfig, Mode, Paths};
use crate::fake_onedrive::FakeGraph;
use crate::listing::listing_cycle::Neighbours;
use crate::mount::item_fixture::ItemFixture;
use crate::sync_parts::sending_holds::SendingHold;
use crate::sync_tasks::tests::{make_start_input, wait_until};

/// The fake drive as a library whose settings are read at a site of the same server: `settings` until another answer
/// is given with [`answer_library_settings`].
async fn make_library(graph: &FakeGraph, settings: ResponseTemplate) -> Arc<dyn CloudDrive> {
    let ids = json!({ "sharePointIds": { "listId": "L", "siteUrl": format!("{}/sites/Marketing", graph.server.uri()) } });
    Mock::given(method("GET")).and(path("/me/drive")).and(query_param("$select", "sharePointIds")).respond_with(ResponseTemplate::new(200).set_body_json(ids)).with_priority(1).mount(&graph.server).await;
    answer_library_settings(&graph.server, settings, 100).await;
    // The fake answers items of the store's own drive.
    graph.with(|cloud| cloud.drive_id = Some("d1".to_owned()));
    graph.library()
}

/// What SharePoint answers of the library's settings from now on: the lowest `priority` given is the one that holds.
async fn answer_library_settings(server: &wiremock::MockServer, answer: ResponseTemplate, priority: u8) {
    Mock::given(method("GET")).and(path_regex("/_api/web/lists")).respond_with(answer).with_priority(priority).mount(server).await;
}

fn library_settings(requires_check_out: bool) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "ForceCheckout": requires_check_out, "EnableModeration": false, "EnableMinorVersions": false, "DraftVersionVisibility": 0,
        "EffectiveBasePermissions": { "High": "66224", "Low": "1010539519" }
    }))
}

/// An account whose drive is the SharePoint library of `graph`, read-write in `config.toml` and allowed to be.
async fn library_account(dir: &std::path::Path, graph: &FakeGraph) -> Arc<AccountService> {
    let config = ConfigStore::open(&Paths::in_dir(dir));
    let id = config.add_account("Marketing - Documents").unwrap().id;
    config
        .update_account(&id, |account| {
            (account.mode, account.drive_id, account.library) = (Mode::ReadWrite, DriveId::new("d1"), Some(LibraryConfig::default()));
            Ok::<_, ConfigError>(())
        })
        .unwrap();
    let endpoints = ServiceEndpoints::at(&url::Url::parse(&format!("{}/", graph.server.uri())).unwrap());
    let account = single_account(dir, endpoints, Arc::new(RefreshTokenMemoryStore::default()), Duration::from_secs(5)).await.unwrap();
    account.state().update(|s| {
        s.state = SignInState::SignedIn;
        s.granted_scopes = "Files.ReadWrite.All User.Read".into();
    });
    // The mode is worked out again.
    FolderDrive::drive_seen(&*account, "d1");
    account
}

/// The owner of a library requires check-out while it is synced both ways: the next cycle turns the
/// folder read-only, and what is unsent is kept, also while SharePoint says nothing of the rule. Once the owner lifts it,
/// the next cycle sends that, with no sign-in and nothing done by the person.
#[test]
fn a_library_that_comes_to_require_check_out_keeps_what_is_unsent_until_it_does_not() {
    let fixture = ItemFixture::new();
    // The changes are past the files' quiet time.
    let make_file = |name: &str| {
        fixture.make_own_file(name, b"mine");
        fixture.now.fetch_add(60, std::sync::atomic::Ordering::SeqCst);
    };
    fixture.runtime().block_on(async {
        let graph = fixture.start_fake_onedrive().await;
        let library = make_library(&graph, library_settings(false)).await;
        let dir = tempfile::tempdir().unwrap();
        let account = library_account(dir.path(), &graph).await;
        assert_eq!(account.state().get().writes_refusal, Some(WritesRefusal::Library(LibraryReadOnly::NotChecked)), "not asked yet");
        let service = wiring().folder_drive(Arc::<AccountService>::clone(&account)).build();
        let lifecycle = Arc::clone(service.folder_lifecycle());
        make_file("before.txt");
        let mut input = make_start_input(&fixture, graph.client());
        input.drives = CloudDrives::new(library);
        input.neighbours = Some(Neighbours { folder_drive: Arc::<AccountService>::clone(&account) });
        stage_running_sync_from(&lifecycle, &fixture, input).await;
        let watcher = tokio::spawn(watch_account(account.changes(), Arc::downgrade(&lifecycle)));
        let is_in_cloud = |name: &str| graph.with(|cloud| cloud.at(name).is_some());
        let refusal = || account.state().get().writes_refusal;
        let poll = lifecycle.published_folder().poll.unwrap();

        wait_until("what a library that takes changes has unsent is sent", || is_in_cloud("before.txt")).await;
        tokio::time::timeout(Duration::from_secs(10), async {
            while lifecycle.count_unsent_to_send().await > 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("and is on record as sent");
        assert_eq!((account.mode(), refusal()), (Mode::ReadWrite, None));

        answer_library_settings(&graph.server, library_settings(true), 50).await;
        poll.refresh();
        wait_until("the folder is read-only", || lifecycle.mode() == Mode::ReadOnly).await;
        assert_eq!(refusal(), Some(WritesRefusal::Library(LibraryReadOnly::CheckOut)));
        assert_eq!(account.state().get().mode_note, None, "a state, not an error");
        make_file("after.txt");
        answer_library_settings(&graph.server, ResponseTemplate::new(403), 20).await;
        for asked in 1..=2 {
            let before = graph.with(|cloud| cloud.count("GET", "root/delta"));
            poll.refresh();
            wait_until("another cycle", || graph.with(|cloud| cloud.count("GET", "root/delta")) > before).await;
            assert_eq!(refusal(), Some(WritesRefusal::Library(LibraryReadOnly::CheckOut)), "a refusal says nothing new, {asked}");
        }
        assert!(!is_in_cloud("after.txt"), "nothing is sent");
        assert_eq!(lifecycle.count_unsent_to_send().await, 1, "and nothing is dropped");

        answer_library_settings(&graph.server, library_settings(false), 10).await;
        poll.refresh();
        wait_until("what waited is sent by itself", || is_in_cloud("after.txt")).await;
        assert_eq!((account.mode(), refusal()), (Mode::ReadWrite, None));
        assert_eq!(graph.with(|cloud| cloud.count("POST", "token")), 0, "with no sign-in");
        watcher.abort();
        end_running_sync(&lifecycle).await;
    });
}

/// A person's access to a library is taken away: a change is refused before the listing hears why. The
/// library says that it cannot be read, and the change waits as unsent, refused for good by nothing. Once
/// the access is back it goes by itself.
#[test]
fn what_a_library_refused_when_its_access_was_taken_away_goes_once_it_is_back() {
    let fixture = ItemFixture::new();
    fixture.runtime().block_on(async {
        let graph = fixture.start_fake_onedrive().await;
        let library = make_library(&graph, library_settings(false)).await;
        let dir = tempfile::tempdir().unwrap();
        let account = library_account(dir.path(), &graph).await;
        let service = wiring().folder_drive(Arc::<AccountService>::clone(&account)).build();
        let lifecycle = Arc::clone(service.folder_lifecycle());
        let mut input = make_start_input(&fixture, graph.client());
        input.drives = CloudDrives::new(library);
        input.neighbours = Some(Neighbours { folder_drive: Arc::<AccountService>::clone(&account) });
        let state = lifecycle.state.clone();
        state.update(|state| state.drive = k1drive_cloud::DriveKind::SharePoint);
        stage_running_sync_from(&lifecycle, &fixture, input).await;
        let watcher = tokio::spawn(watch_account(account.changes(), Arc::downgrade(&lifecycle)));
        wait_until("the library takes changes", || lifecycle.mode() == Mode::ReadWrite).await;
        let published = lifecycle.published_folder();
        let (poll, holds) = (published.poll.unwrap(), published.sending_holds.unwrap());
        wait_until("nothing holds", || holds.find(fixture.clock()()).is_none()).await;

        let is_access_gone = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let refuse = async |asked: &str, by: &str| {
            let is_access_gone = Arc::clone(&is_access_gone);
            let refused = Mock::given(method(asked)).and(path_regex(by)).and(move |_: &wiremock::Request| is_access_gone.load(std::sync::atomic::Ordering::SeqCst));
            refused.respond_with(ResponseTemplate::new(403)).with_priority(1).mount(&graph.server).await;
        };
        refuse("POST", "^/me/drive/items/").await;
        fixture.make_own_file("late.txt", b"mine");
        fixture.now.fetch_add(60, std::sync::atomic::Ordering::SeqCst);
        poll.refresh();
        wait_until("the change is refused", || fixture.write_rows(|store| store.step_memory().count_refusal_reasons(None)) == 1).await;
        refuse("GET", "^/me/drive(/root/delta)?$").await;
        poll.refresh();
        wait_until("the library is said to be refused", || holds.find(fixture.clock()()) == Some(SendingHold::LibraryRefused)).await;
        wait_until("no refusal is kept of the file", || fixture.write_rows(|store| store.step_memory().count_refusal_reasons(None)) == 0).await;
        assert_eq!(state.get().cycle.sync_trouble, Some(crate::status::sync_trouble::SyncTrouble::Cycle(crate::status::sync_trouble::CycleError::LibraryRefused)));
        tokio::time::timeout(Duration::from_secs(10), async {
            while lifecycle.count_unsent_to_send().await != 1 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("it waits to be sent, and is not dropped");

        is_access_gone.store(false, std::sync::atomic::Ordering::SeqCst);
        poll.refresh();
        wait_until("the change goes by itself", || graph.with(|cloud| cloud.at("late.txt").is_some())).await;
        watcher.abort();
        end_running_sync(&lifecycle).await;
    });
}

/// A library switched to two-way sync is asked for its owner's rules at once, not with the next cycle, which is an hour away here.
#[test]
fn a_library_switched_to_read_write_is_asked_for_its_rules_at_once() {
    let fixture = ItemFixture::new();
    fixture.runtime().block_on(async {
        let graph = fixture.start_fake_onedrive().await;
        let library = make_library(&graph, library_settings(false)).await;
        let dir = tempfile::tempdir().unwrap();
        let account = library_account(dir.path(), &graph).await;
        let switch_to = |mode| {
            account.config().update_account(account.id(), |entry| { entry.mode = mode; Ok::<_, ConfigError>(()) }).unwrap();
            FolderDrive::drive_seen(&*account, "d1");
        };
        switch_to(Mode::ReadOnly);
        let service = wiring().folder_drive(Arc::<AccountService>::clone(&account)).build();
        let lifecycle = Arc::clone(service.folder_lifecycle());
        let mut input = make_start_input(&fixture, graph.client());
        input.drives = CloudDrives::new(library);
        input.neighbours = Some(Neighbours { folder_drive: Arc::<AccountService>::clone(&account) });
        stage_running_sync_from(&lifecycle, &fixture, input).await;
        let holds = lifecycle.published_folder().sending_holds.unwrap();
        wait_until("the first listing ended", || !matches!(holds.find(fixture.clock()()), Some(SendingHold::FirstListingNotEnded))).await;
        let count = || async { graph.server.received_requests().await.unwrap().iter().filter(|request| request.url.path().contains("/_api/")).count() };
        assert_eq!(count().await, 1, "a read-only library is asked once a cycle");
        assert_eq!(account.state().get().find_what_rules_out_two_way_sync(), None);
        let watcher = tokio::spawn(watch_account(account.changes(), Arc::downgrade(&lifecycle)));
        wait_until("the folder follows", || lifecycle.mode() == Mode::ReadOnly).await;

        switch_to(Mode::ReadWrite);
        wait_until("the library takes changes", || lifecycle.mode() == Mode::ReadWrite).await;
        assert_eq!(count().await, 2, "and again before anything is sent");
        watcher.abort();
        end_running_sync(&lifecycle).await;
    });
}
