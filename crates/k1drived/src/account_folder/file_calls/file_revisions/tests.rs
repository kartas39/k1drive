use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use k1drive_onedrive::drive::DriveClient;
use k1drive_oauth::token::StaticToken;
use serde_json::json;
use wiremock::matchers::{body_bytes, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::account::state::WritesRefusal;
use crate::account_folder::folder_lifecycle::staged_folder::{end_published_folder, end_running_sync, make_kept_parts, make_service_with_drive, publish_running_view, stage_running_sync, START};
use crate::account_folder::testing::{make_file_calls, FolderFixture};
use crate::fake_google_drive::{FakeGoogleDrive, ROOT};
use crate::mount::item_fixture::ItemFixture;
use crate::sync_parts::running_steps::StepClass;
use crate::sync_parts::sending_holds::SendingHolds;

const NOW: i64 = 1_700_000_000;

/// A file the two sides agree on, closed, in a folder that takes changes, with nothing
/// holding the sending.
fn agreed() -> RestoreCase {
    RestoreCase { access_mode: AccessMode::ReadWrite, is_in_unwritable_share: false, sending_hold: None, sync_state: FileSyncState::Synced, is_open_for_writing: false, now: NOW }
}

#[test]
fn nothing_holds_a_restore_of_a_file_the_two_sides_agree_on_or_that_is_not_downloaded() {
    assert_eq!(decide_restore(&agreed()), Ok(()));
    assert_eq!(decide_restore(&RestoreCase { sync_state: FileSyncState::RemoteOnly, ..agreed() }), Ok(()));
}

#[test]
fn what_holds_all_sending_holds_a_restore_too() {
    let held = |hold| decide_restore(&RestoreCase { sending_hold: Some(hold), ..agreed() });
    assert_eq!(held(SendingHold::Stopping), Err(RestoreRefusal::Stopping));
    assert_eq!(held(SendingHold::NotReadable { refusal: ReadRefusal::SignedOut }), Err(RestoreRefusal::SignedOut));
    assert_eq!(held(SendingHold::NotReadable { refusal: ReadRefusal::ConsentMissing }), Err(RestoreRefusal::ConsentMissing), "nobody is told to sign in");
    assert_eq!(held(SendingHold::NotReadable { refusal: ReadRefusal::ConsentNotKnown }), Err(RestoreRefusal::ConsentNotKnown));
    assert_eq!(held(SendingHold::WritesNotAllowed { reason: WritesRefusal::ConfigUnreadable }), Err(RestoreRefusal::ReadOnly));
    assert_eq!(held(SendingHold::FolderReadOnly), Err(RestoreRefusal::ReadOnly));
    assert_eq!(held(SendingHold::Paused { until: None }), Err(RestoreRefusal::Paused));
    assert_eq!(held(SendingHold::Throttled { until: NOW + 30 }), Err(RestoreRefusal::Throttled { seconds_left: 30 }));
}

#[test]
fn a_restore_is_not_held_by_an_unanswering_microsoft_or_the_first_listing() {
    let held = |hold| decide_restore(&RestoreCase { sending_hold: Some(hold), ..agreed() });
    assert_eq!(held(SendingHold::Unreachable), Ok(()));
    assert_eq!(held(SendingHold::FirstListingNotEnded), Ok(()));
}

#[test]
fn a_read_only_folder_refuses_a_restore() {
    assert_eq!(decide_restore(&RestoreCase { access_mode: AccessMode::ReadOnly, ..agreed() }), Err(RestoreRefusal::ReadOnly));
}

#[test]
fn a_file_open_for_writing_refuses_a_restore() {
    assert_eq!(decide_restore(&RestoreCase { is_open_for_writing: true, ..agreed() }), Err(RestoreRefusal::OpenForWriting));
}

#[test]
fn a_file_in_a_folder_shared_to_view_only_refuses_a_restore() {
    assert_eq!(decide_restore(&RestoreCase { is_in_unwritable_share: true, ..agreed() }), Err(RestoreRefusal::SharedFolderReadOnly));
    let read_only_account = RestoreCase { access_mode: AccessMode::ReadOnly, is_in_unwritable_share: true, ..agreed() };
    assert_eq!(decide_restore(&read_only_account), Err(RestoreRefusal::ReadOnly), "the account's mode is said first");
}

#[test]
fn a_file_changed_here_refuses_a_restore() {
    assert_eq!(decide_restore(&RestoreCase { sync_state: FileSyncState::ModifiedHere, ..agreed() }), Err(RestoreRefusal::ModifiedHere));
    assert_eq!(decide_restore(&RestoreCase { sync_state: FileSyncState::LocalOnly, ..agreed() }), Err(RestoreRefusal::ModifiedHere));
}

fn client(server: &MockServer) -> DriveClient {
    DriveClient::new(url::Url::parse(&format!("{}/", server.uri())).unwrap(), Arc::new(StaticToken::new("T")), &k1drive_proxy::http_client::HttpClient::direct())
}

/// The calls over `fixture` with a sync that runs, as published, and the cloud at `drive`, of
/// either service: the folder takes changes when `read_write`. The count of the cycles the
/// listing was asked for.
fn stage(fixture: &ItemFixture, drive: impl Into<crate::cloud_service::ServiceClient>, read_write: bool) -> (FolderFixture<FileCalls>, Arc<AtomicUsize>) {
    let calls = make_file_calls(Some(crate::cloud_service::DriveConnection::new(drive)));
    let kept = make_kept_parts(fixture);
    if read_write {
        kept.mount.switch_to_read_write().unwrap();
    }
    let cycles = publish_running_view(&calls.published_folder, fixture, kept);
    (calls, cycles)
}

async fn end(calls: &FolderFixture<FileCalls>) {
    end_published_folder(&calls.published_folder, ()).await;
}

fn item_route(fixture_item: &k1drive_tree::Item) -> String {
    format!("/me/drive/items/{}", fixture_item.cloud_item.as_ref().unwrap().item_id.as_str())
}

#[test]
fn a_file_only_in_cloud_lists_its_revisions_without_being_downloaded() {
    let fixture = ItemFixture::new();
    let file = fixture.show_cloud_file("notes.txt", b"cloud");
    let route = item_route(&file);
    fixture.runtime().block_on(async {
        let graph = MockServer::start().await;
        Mock::given(method("GET")).and(path(&route))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": "x", "eTag": "current", "parentReference": {"driveId": "d1"}})))
            .expect(1).mount(&graph).await;
        Mock::given(method("GET")).and(path(format!("{route}/versions")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"value": [
                {"id": "2.0", "size": 5, "lastModifiedBy": {"user": {"displayName": "Ada"}}},
                {"id": "1.0"}
            ]})))
            .expect(1).mount(&graph).await;
        let (calls, _) = stage(&fixture, client(&graph), false);
        let (item_tag, revisions) = calls.part.list_revisions(&fixture.disk_path("notes.txt")).await.unwrap();
        assert_eq!(item_tag, "current");
        assert_eq!(revisions.iter().map(|revision| revision.id.as_str()).collect::<Vec<_>>(), ["2.0", "1.0"]);
        assert_eq!(revisions[0].modified_by.as_deref(), Some("Ada"));
        assert!(!fixture.disk_path("notes.txt").exists(), "nothing was downloaded");
        end(&calls).await;
    });
}

#[test]
fn a_folder_and_a_file_cloud_does_not_have_have_no_revisions() {
    let fixture = ItemFixture::new();
    fixture.show_cloud_directory("Photos");
    fixture.runtime().block_on(async {
        let graph = MockServer::start().await;
        let (calls, _) = stage(&fixture, client(&graph), true);
        let folder = calls.part.list_revisions(&fixture.disk_path("Photos")).await.unwrap_err();
        assert!(matches!(folder, SyncError::Unsupported { .. }), "{folder:?}");
        let unknown = calls.part.list_revisions(&fixture.disk_path("never-there.txt")).await.unwrap_err();
        assert!(matches!(unknown, SyncError::NotInCloud(_)), "{unknown:?}");
        assert!(graph.received_requests().await.unwrap().is_empty());
        end(&calls).await;
    });
}

#[test]
fn a_restore_is_refused_before_anything_is_sent_when_the_case_says_so() {
    let fixture = ItemFixture::new();
    fixture.show_cloud_file("notes.txt", b"cloud");
    let changed = fixture.show_cloud_file("draft.txt", b"cloud");
    fixture.land_copy(changed.local_item_id, b"cloud");
    fixture.change_file_here(changed.local_item_id, b"unsent");
    fixture.runtime().block_on(async {
        let graph = MockServer::start().await;
        let (calls, _) = stage(&fixture, client(&graph), true);
        fixture.sending_holds.set_folder_read_only(true);
        let read_only = calls.part.restore_revision(&fixture.disk_path("notes.txt"), "current", "1.0").await.unwrap_err();
        assert!(matches!(read_only, SyncError::RestoreRefused(RestoreRefusal::ReadOnly)), "{read_only:?}");
        fixture.sending_holds.set_folder_read_only(false);
        let draft = fixture.disk_path("draft.txt");
        let unsent = calls.part.restore_revision(&draft, "current", "1.0").await.unwrap_err();
        assert!(matches!(unsent, SyncError::RestoreRefused(RestoreRefusal::ModifiedHere)), "{unsent:?}");
        assert!(graph.received_requests().await.unwrap().is_empty());
        assert_eq!(std::fs::read(&draft).unwrap(), b"unsent");
        end(&calls).await;
    });
}

#[test]
fn a_restore_of_a_file_changed_in_cloud_since_its_revisions_were_read_is_never_sent() {
    let fixture = ItemFixture::new();
    let file = fixture.show_cloud_file("notes.txt", b"cloud");
    let route = item_route(&file);
    fixture.runtime().block_on(async {
        let graph = MockServer::start().await;
        Mock::given(method("GET")).and(path(&route))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": "x", "eTag": "newer", "parentReference": {"driveId": "d1"}})))
            .expect(1).mount(&graph).await;
        let (calls, cycles) = stage(&fixture, client(&graph), true);
        let refused = calls.part.restore_revision(&fixture.disk_path("notes.txt"), "current", "1.0").await.unwrap_err();
        assert!(matches!(refused, SyncError::ItemChanged(_)), "{refused:?}");
        assert_eq!(graph.received_requests().await.unwrap().len(), 1, "only the read");
        assert_eq!(cycles.load(Ordering::SeqCst), 0);
        end(&calls).await;
    });
}

#[test]
fn a_restore_is_sent_guarded_by_the_item_tag_read_and_asks_for_a_sync() {
    let fixture = ItemFixture::new();
    let file = fixture.show_cloud_file("notes.txt", b"cloud");
    let route = item_route(&file);
    fixture.runtime().block_on(async {
        let graph = MockServer::start().await;
        Mock::given(method("GET")).and(path(&route))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": "x", "eTag": "current", "parentReference": {"driveId": "d1"}})))
            .expect(1).mount(&graph).await;
        let (calls, cycles) = stage(&fixture, client(&graph), true);
        // The request is counted while the cloud has it, for a switch to read-only to wait for;
        // the folder's mount (and its store with it) is not held meanwhile, for a take-down.
        let restore_requests = Arc::clone(&calls.part.restore_requests);
        let mount = Arc::clone(&calls.published_folder.borrow().parts.clone().unwrap().mount);
        let mount_holders = Arc::strong_count(&mount);
        let (requests, held_mount) = (Arc::clone(&restore_requests), Arc::clone(&mount));
        let seen = Arc::new(std::sync::Mutex::new(None));
        let seen_then = Arc::clone(&seen);
        Mock::given(method("POST")).and(path(format!("{route}/versions/1.0/restoreVersion"))).and(header("if-match", "current"))
            .and(body_bytes(Vec::new()))
            .respond_with(move |_: &wiremock::Request| {
                // Less the one this closure holds.
                *seen_then.lock().unwrap() = Some((requests.has_request_in_flight(), Arc::strong_count(&held_mount) - 1));
                ResponseTemplate::new(204)
            })
            .expect(1).mount(&graph).await;
        calls.part.restore_revision(&fixture.disk_path("notes.txt"), "current", "1.0").await.unwrap();
        assert_eq!(cycles.load(Ordering::SeqCst), 1);
        assert_eq!(*seen.lock().unwrap(), Some((true, mount_holders)), "counted while in flight, and the mount is not held");
        assert!(!restore_requests.has_request_in_flight(), "and no more once answered");
        end(&calls).await;
    });
}

#[test]
fn a_throttled_restore_holds_the_folders_sending_and_is_refused_by_name() {
    let fixture = ItemFixture::new();
    let file = fixture.show_cloud_file("notes.txt", b"cloud");
    let route = item_route(&file);
    fixture.runtime().block_on(async {
        let graph = MockServer::start().await;
        Mock::given(method("GET")).and(path(&route))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": "x", "eTag": "current", "parentReference": {"driveId": "d1"}})))
            .expect(1).mount(&graph).await;
        Mock::given(method("POST")).and(path(format!("{route}/versions/1.0/restoreVersion")))
            .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "30")).expect(1).mount(&graph).await;
        let (calls, cycles) = stage(&fixture, client(&graph), true);
        let path = fixture.disk_path("notes.txt");
        let throttled = calls.part.restore_revision(&path, "current", "1.0").await.unwrap_err();
        assert!(matches!(throttled, SyncError::Throttled(_)), "{throttled:?}");
        assert_eq!(fixture.sending_holds.find(START), Some(SendingHold::Throttled { until: START + 30 }));
        // The next one waits too, and nothing is sent for it.
        let held = calls.part.restore_revision(&path, "current", "1.0").await.unwrap_err();
        assert!(matches!(held, SyncError::RestoreRefused(RestoreRefusal::Throttled { seconds_left: 30 })), "{held:?}");
        assert_eq!(graph.received_requests().await.unwrap().len(), 2);
        assert_eq!(cycles.load(Ordering::SeqCst), 0);
        end(&calls).await;
    });
}

/// A `429` holds the sending of the sync that runs when the cloud answers: one that replaced
/// the sync the restore began under, over the same registration of the folder, keeps the
/// wait, and the replaced one is not told.
#[test]
fn a_throttle_answered_after_the_sync_was_replaced_holds_the_sync_that_runs_then() {
    let fixture = ItemFixture::new();
    let file = fixture.show_cloud_file("notes.txt", b"cloud");
    let route = item_route(&file);
    fixture.runtime().block_on(async {
        let graph = MockServer::start().await;
        Mock::given(method("GET")).and(path(&route))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": "x", "eTag": "current", "parentReference": {"driveId": "d1"}})))
            .expect(1).mount(&graph).await;
        let (calls, _) = stage(&fixture, client(&graph), true);
        let replacing = Arc::new(SendingHolds::new(Arc::new(crate::sync_parts::sync_plan_wake::SyncPlanWake::new())));
        let (replaced, holds) = (calls.published_folder.clone(), Arc::clone(&replacing));
        Mock::given(method("POST")).and(path(format!("{route}/versions/1.0/restoreVersion")))
            .respond_with(move |_: &wiremock::Request| {
                // The sync is replaced while the restore waits for its answer.
                replaced.send_modify(|published| published.sending_holds = Some(Arc::clone(&holds)));
                ResponseTemplate::new(429).insert_header("retry-after", "30")
            })
            .expect(1).mount(&graph).await;
        let throttled = calls.part.restore_revision(&fixture.disk_path("notes.txt"), "current", "1.0").await.unwrap_err();
        assert!(matches!(throttled, SyncError::Throttled(_)), "{throttled:?}");
        assert_eq!(replacing.find(START), Some(SendingHold::Throttled { until: START + 30 }));
        assert!(!matches!(fixture.sending_holds.find(START), Some(SendingHold::Throttled { .. })), "the replaced sync is not told");
        end(&calls).await;
    });
}

/// The mount made again while the restore waited for the cloud is the same registration of
/// the folder: the sync that runs on it then is asked for the cycle that brings the restored
/// content, and the one the restore began under is not.
#[test]
fn an_answer_after_the_mount_was_made_again_asks_the_sync_that_runs_then_for_a_cycle() {
    let fixture = ItemFixture::new();
    let file = fixture.show_cloud_file("notes.txt", b"cloud");
    let route = item_route(&file);
    fixture.runtime().block_on(async {
        let graph = MockServer::start().await;
        Mock::given(method("GET")).and(path(&route))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": "x", "eTag": "current", "parentReference": {"driveId": "d1"}})))
            .expect(1).mount(&graph).await;
        let (calls, cycles) = stage(&fixture, client(&graph), true);
        let (poll, remounted_cycles) = fixture.poll_handle();
        let remade = std::sync::Mutex::new(Some((poll, make_kept_parts(&fixture))));
        let remounted = calls.published_folder.clone();
        Mock::given(method("POST")).and(path(format!("{route}/versions/1.0/restoreVersion")))
            .respond_with(move |_: &wiremock::Request| {
                // Taken down and mounted again, the folder recorded as it was: parts and a sync of its own.
                if let Some((poll, parts)) = remade.lock().unwrap().take() {
                    remounted.send_modify(|published| {
                        published.poll = Some(poll);
                        published.parts = Some(parts);
                    });
                }
                ResponseTemplate::new(204)
            })
            .expect(1).mount(&graph).await;
        calls.part.restore_revision(&fixture.disk_path("notes.txt"), "current", "1.0").await.unwrap();
        assert_eq!(remounted_cycles.load(Ordering::SeqCst), 1, "the sync that runs now");
        assert_eq!(cycles.load(Ordering::SeqCst), 0, "not the one the restore began under");
        end(&calls).await;
    });
}

/// A folder registered while the restore waited for the cloud is another folder: its sync
/// is neither held by the restore's `429` nor asked for anything by its answer.
#[test]
fn an_answer_after_another_folder_was_registered_tells_it_nothing() {
    let fixture = ItemFixture::new();
    let file = fixture.show_cloud_file("notes.txt", b"cloud");
    let route = item_route(&file);
    fixture.runtime().block_on(async {
        let graph = MockServer::start().await;
        Mock::given(method("GET")).and(path(&route))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": "x", "eTag": "current", "parentReference": {"driveId": "d1"}})))
            .expect(1).mount(&graph).await;
        let (calls, _) = stage(&fixture, client(&graph), true);
        let other_holds = Arc::new(SendingHolds::new(Arc::new(crate::sync_parts::sync_plan_wake::SyncPlanWake::new())));
        let (registered, holds) = (calls.published_folder.clone(), Arc::clone(&other_holds));
        Mock::given(method("POST")).and(path(format!("{route}/versions/1.0/restoreVersion")))
            .respond_with(move |_: &wiremock::Request| {
                // The folder is forgotten and another registered, at another place.
                registered.send_modify(|published| {
                    published.record = Some(crate::account_folder::folder_lifecycle::staged_folder::make_record(std::path::Path::new("/elsewhere"), None));
                    published.sending_holds = Some(Arc::clone(&holds));
                });
                ResponseTemplate::new(429).insert_header("retry-after", "30")
            })
            .expect(1).mount(&graph).await;
        let throttled = calls.part.restore_revision(&fixture.disk_path("notes.txt"), "current", "1.0").await.unwrap_err();
        assert!(matches!(throttled, SyncError::Throttled(_)), "{throttled:?}");
        assert!(!matches!(other_holds.find(START), Some(SendingHold::Throttled { .. })), "the other folder is not held");
        assert!(!matches!(fixture.sending_holds.find(START), Some(SendingHold::Throttled { .. })), "nor the forgotten one");
        end(&calls).await;
    });
}

/// The whole way, over the fake OneDrive: the restore is an edit in the cloud, which the
/// next sync brings to the folder as any other.
#[test]
fn a_restored_revision_reaches_the_folder_through_the_next_sync() {
    let fixture = ItemFixture::new();
    let file = fixture.show_cloud_file("notes.txt", b"before");
    let local_id = file.local_item_id;
    fixture.land_copy(local_id, b"before");
    let item_id = file.cloud_item.unwrap().item_id.as_str().to_owned();
    fixture.runtime().block_on(async {
        let graph = fixture.start_fake_onedrive().await;
        let item_tag = graph.with(|cloud| cloud.item(&item_id).unwrap().item_tag.clone());
        let cloud = Arc::clone(&graph.cloud);
        let restored = item_id.clone();
        Mock::given(method("POST")).and(path(format!("/me/drive/items/{item_id}/versions/1.0/restoreVersion"))).and(header("if-match", item_tag.as_str()))
            .respond_with(move |_: &wiremock::Request| {
                cloud.lock().unwrap().edit(&restored, b"restored content");
                ResponseTemplate::new(204)
            })
            .expect(1).mount(&graph.server).await;
        let (service, _clock) = make_service_with_drive(&fixture, graph.client());
        stage_running_sync(service.folder_lifecycle(), &fixture, graph.client()).await;
        let parts = service.folder_lifecycle().published_folder().parts.unwrap();
        let holds = service.folder_lifecycle().published_folder().sending_holds.unwrap();
        crate::sync_tasks::tests::wait_until("the folder takes changes and sends them", || {
            parts.mount.access_mode_switch().is_read_write() && !holds.is_held(StepClass::Content, START)
        })
        .await;
        let file_path = fixture.disk_path("notes.txt");
        assert_eq!(std::fs::read(&file_path).unwrap(), b"before");
        service.file_calls().restore_revision(&file_path, &item_tag, "1.0").await.unwrap();

        let new_item_tag = graph.with(|cloud| cloud.item(&item_id).unwrap().item_tag.clone());
        crate::sync_tasks::tests::wait_until("the folder has the restored version and lets go of the old copy", || {
            fixture.find_item(local_id).is_some_and(|item| {
                item.cloud_item_tag.as_ref().map(|tag| tag.as_str()) == Some(new_item_tag.as_str()) && item.file_sync_state() == Some(FileSyncState::RemoteOnly)
            })
        })
        .await;
        assert!(!file_path.exists());
        end_running_sync(service.folder_lifecycle()).await;
    });
}

/// More than one part of Google Drive's upload: the daemon has no say in a part's size.
const TWO_PARTS: usize = 11 * 1024 * 1024;

/// What a fake Google Drive does as a request is answered: it says so, and waits for the test
/// to let it go on, so that the test acts exactly between two requests. A test that ends first
/// lets it go.
fn handshake() -> (impl FnOnce() + Send + 'static, tokio::sync::oneshot::Receiver<()>, std::sync::mpsc::Sender<()>) {
    let (reached, heard) = tokio::sync::oneshot::channel();
    let (go_on, gone_on) = std::sync::mpsc::channel::<()>();
    let act = move || {
        let _ = reached.send(());
        let _ = gone_on.recv();
    };
    (act, heard, go_on)
}

/// Google Drive with the fixture's file at `path`, whose revision `r1` is `old` and whose
/// content now, `r2`, is `new`.
fn google_with_file(google: &FakeGoogleDrive, path: &str, old: &[u8], new: &[u8]) {
    let id = crate::mount::item_fixture::cloud_id_of(path);
    google.with(|drive| {
        drive.add_file(&id, ROOT, path, old);
        drive.edit(&id, new);
    });
}

fn google_content(google: &FakeGoogleDrive, path: &str) -> Vec<u8> {
    google.with(|drive| drive.file(&crate::mount::item_fixture::cloud_id_of(path)).unwrap().content.clone())
}

/// The whole way over Google Drive, which has no request for it: the version is downloaded and
/// uploaded a part at a time; between two parts the request is counted and the folder's mount
/// is not held; once made, a sync is asked for.
#[test]
fn a_google_drive_restore_is_sent_a_part_at_a_time_and_asks_for_a_sync() {
    let fixture = ItemFixture::new();
    fixture.show_cloud_file("notes.txt", b"cloud");
    let old = vec![7_u8; TWO_PARTS];
    fixture.runtime().block_on(async {
        let google = FakeGoogleDrive::start().await;
        google_with_file(&google, "notes.txt", &old, b"new");
        let (calls, cycles) = stage(&fixture, google.client(), true);
        let path = fixture.disk_path("notes.txt");
        let (item_tag, revisions) = calls.part.list_revisions(&path).await.unwrap();
        assert_eq!(revisions.iter().map(|revision| revision.id.as_str()).collect::<Vec<_>>(), ["r2", "r1"]);
        let requests = Arc::clone(&calls.part.restore_requests);
        let mount = Arc::clone(&calls.published_folder.borrow().parts.clone().unwrap().mount);
        let mount_holders = Arc::strong_count(&mount);
        let seen = Arc::new(std::sync::Mutex::new(None));
        let (seen_then, held_mount) = (Arc::clone(&seen), Arc::clone(&mount));
        google.with(|drive| drive.act_on("PUT", "upload/", move || *seen_then.lock().unwrap() = Some((requests.has_request_in_flight(), Arc::strong_count(&held_mount) - 1))));
        calls.part.restore_revision(&path, &item_tag, "r1").await.unwrap();
        assert_eq!(google_content(&google, "notes.txt"), old);
        assert_eq!(google.with(|drive| drive.count("PUT", "upload/")), 2, "two parts");
        assert_eq!(*seen.lock().unwrap(), Some((true, mount_holders)), "counted between two parts, and the mount not held");
        assert!(!calls.part.restore_requests.has_request_in_flight());
        assert_eq!(cycles.load(Ordering::SeqCst), 1);
        end(&calls).await;
    });
}

/// A pause made between two parts ends the restore before the next one, and the file in the
/// cloud is as it was.
#[test]
fn a_pause_between_two_parts_ends_a_google_drive_restore_with_the_file_as_it_was() {
    let fixture = ItemFixture::new();
    fixture.show_cloud_file("notes.txt", b"cloud");
    fixture.runtime().block_on(async {
        let google = FakeGoogleDrive::start().await;
        google_with_file(&google, "notes.txt", &vec![7_u8; TWO_PARTS], b"new");
        let (calls, cycles) = stage(&fixture, google.client(), true);
        let path = fixture.disk_path("notes.txt");
        let (item_tag, _) = calls.part.list_revisions(&path).await.unwrap();
        let holds = Arc::clone(&fixture.sending_holds);
        google.with(|drive| drive.act_on("PUT", "upload/", move || holds.set_paused(Some(None))));
        let paused = calls.part.restore_revision(&path, &item_tag, "r1").await.unwrap_err();
        assert!(matches!(paused, SyncError::RestoreRefused(RestoreRefusal::Paused)), "{paused:?}");
        assert_eq!(google_content(&google, "notes.txt"), b"new");
        assert_eq!(google.with(|drive| drive.count("PUT", "upload/")), 1, "nothing after the first part");
        assert_eq!(cycles.load(Ordering::SeqCst), 0, "nothing changed to sync");
        end(&calls).await;
    });
}

/// A save here between two parts ends the restore, which would leave the save as a conflict
/// copy, and says it is a save here, whether the program wrote the file or renamed a new one
/// over it (`QSaveFile`); a rename here does not end it: the file is found by its item in the
/// cloud, wherever it is shown.
#[test]
fn a_save_here_in_place_or_by_a_rename_over_between_two_parts_ends_a_google_drive_restore_and_a_rename_does_not() {
    let fixture = ItemFixture::new();
    let saved = fixture.show_cloud_file("saved.txt", b"cloud");
    fixture.land_copy(saved.local_item_id, b"cloud");
    let saved_over = fixture.show_cloud_file("saved-over.txt", b"cloud");
    fixture.land_copy(saved_over.local_item_id, b"cloud");
    let renamed = fixture.show_cloud_file("renamed.txt", b"cloud");
    let old = vec![7_u8; TWO_PARTS];
    fixture.runtime().block_on(async {
        let google = FakeGoogleDrive::start().await;
        for name in ["saved.txt", "saved-over.txt", "renamed.txt"] {
            google_with_file(&google, name, &old, b"new");
        }
        let (calls, _) = stage(&fixture, google.client(), true);
        for (name, item) in [("saved.txt", saved.local_item_id), ("saved-over.txt", saved_over.local_item_id), ("renamed.txt", renamed.local_item_id)] {
            let path = fixture.disk_path(name);
            let (item_tag, _) = calls.part.list_revisions(&path).await.unwrap();
            let (act, reached, go_on) = handshake();
            google.with(|drive| drive.act_on("PUT", "upload/", act));
            let (answer, ()) = tokio::join!(calls.part.restore_revision(&path, &item_tag, "r1"), async {
                reached.await.unwrap();
                match name {
                    "saved.txt" => drop(fixture.change_file_here(item, b"saved here")),
                    "saved-over.txt" => drop(fixture.save_by_rename_here(item, b"saved here")),
                    _ => drop(fixture.move_here(item, "moved.txt")),
                }
                go_on.send(()).unwrap();
            });
            match name {
                "saved.txt" | "saved-over.txt" => {
                    assert!(matches!(answer, Err(SyncError::RestoreRefused(RestoreRefusal::ModifiedHere))), "{name}: {answer:?}");
                    assert_eq!(google_content(&google, name), b"new");
                }
                _ => {
                    answer.unwrap();
                    assert_eq!(google_content(&google, name), old);
                }
            }
        }
        end(&calls).await;
    });
}

/// One restore of the account runs at a time: a second asks the cloud nothing until the first
/// has ended, and is then checked in full; a pause during the first ends both. The first's
/// first part is answered late, which a second that did not wait would ask the cloud during.
#[test]
fn a_second_restore_of_the_account_waits_for_the_first_to_end() {
    let fixture = ItemFixture::new();
    fixture.show_cloud_file("a.txt", b"cloud");
    fixture.show_cloud_file("b.txt", b"cloud");
    let old = vec![7_u8; TWO_PARTS];
    fixture.runtime().block_on(async {
        let google = FakeGoogleDrive::start().await;
        google_with_file(&google, "a.txt", &old, b"new");
        google_with_file(&google, "b.txt", b"old b", b"new b");
        let (calls, _) = stage(&fixture, google.client(), true);
        let (a, b) = (fixture.disk_path("a.txt"), fixture.disk_path("b.txt"));
        for pause in [false, true] {
            let (a_tag, _) = calls.part.list_revisions(&a).await.unwrap();
            let (b_tag, _) = calls.part.list_revisions(&b).await.unwrap();
            let logged = google.with(|drive| drive.log.len());
            let holds = Arc::clone(&fixture.sending_holds);
            google.with(|drive| {
                drive.delay("PUT", "upload/", std::time::Duration::from_millis(300), 1);
                if pause {
                    drive.act_on("PUT", "upload/", move || holds.set_paused(Some(None)));
                }
            });
            let (first, second) = tokio::join!(calls.part.restore_revision(&a, &a_tag, "r1"), calls.part.restore_revision(&b, &b_tag, "r1"));
            let log = google.with(|drive| drive.log[logged..].to_vec());
            let asked_of_b = log.iter().position(|(_, route)| route.contains("files/b.txt"));
            let parts_before_b = log[..asked_of_b.unwrap_or(log.len())].iter().filter(|(method, route)| method == "PUT" && route.contains("upload/")).count();
            match pause {
                false => {
                    first.unwrap();
                    second.unwrap();
                    assert_eq!(parts_before_b, 2, "both parts of the first were sent before the second asked anything");
                    assert_eq!((google_content(&google, "a.txt"), google_content(&google, "b.txt")), (old.clone(), b"old b".to_vec()));
                    google.with(|drive| {
                        drive.edit("a.txt", b"new");
                        drive.edit("b.txt", b"new b");
                    });
                }
                true => {
                    assert!(matches!(first, Err(SyncError::RestoreRefused(RestoreRefusal::Paused))), "{first:?}");
                    assert!(matches!(second, Err(SyncError::RestoreRefused(RestoreRefusal::Paused))), "{second:?}");
                    assert_eq!(asked_of_b, None, "the second asked nothing at all");
                }
            }
        }
        end(&calls).await;
    });
}

/// A version Google Drive gives out only marked Keep Forever is refused with the person's step,
/// and the file is as it was.
#[test]
fn a_version_google_drive_gives_out_only_marked_is_refused_with_the_persons_step() {
    let fixture = ItemFixture::new();
    fixture.show_cloud_file("notes.txt", b"cloud");
    fixture.runtime().block_on(async {
        let google = FakeGoogleDrive::start().await;
        google_with_file(&google, "notes.txt", b"old", b"new");
        google.with(|drive| drive.refuse_revision("notes.txt", "r1"));
        let (calls, _) = stage(&fixture, google.client(), true);
        let path = fixture.disk_path("notes.txt");
        let (item_tag, _) = calls.part.list_revisions(&path).await.unwrap();
        let refused = calls.part.restore_revision(&path, &item_tag, "r1").await.unwrap_err();
        assert!(matches!(&refused, SyncError::Io(why) if why.starts_with("Google Drive refused the restore of") && why.contains("Mark it in Google Drive on the web")), "{refused:?}");
        assert_eq!(google_content(&google, "notes.txt"), b"new");
        end(&calls).await;
    });
}

/// A web link is no file of its own: neither service keeps versions of it, and neither is asked.
#[test]
fn a_web_link_has_no_revisions() {
    let fixture = ItemFixture::new();
    fixture.show_cloud_notebook("Notes");
    fixture.runtime().block_on(async {
        let (graph, google) = (MockServer::start().await, FakeGoogleDrive::start().await);
        for (calls, _) in [stage(&fixture, client(&graph), true), stage(&fixture, google.client(), true)] {
            let path = fixture.disk_path("Notes.onenote.html");
            let listed = calls.part.list_revisions(&path).await.unwrap_err();
            assert!(matches!(&listed, SyncError::Unsupported { why, .. } if why.contains("a link to a page")), "{listed:?}");
            let restored = calls.part.restore_revision(&path, "tag", "r1").await.unwrap_err();
            assert!(matches!(restored, SyncError::Unsupported { .. }), "{restored:?}");
            end(&calls).await;
        }
        assert!(graph.received_requests().await.unwrap().is_empty());
        assert!(google.with(|drive| drive.log.is_empty()));
    });
}
