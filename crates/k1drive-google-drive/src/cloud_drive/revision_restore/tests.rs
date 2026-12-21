use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use k1drive_oauth::token::StaticToken;
use k1drive_proxy::http_client::HttpClient;
use serde_json::{json, Value};
use url::Url;
use wiremock::matchers::{any, method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::*;
use crate::cloud_drive::answer_error::REVISION_NOT_GIVEN;
use crate::cloud_drive::item_state::item_tag_of;
use crate::drive_api::file_resource::{FileResource, FILE_FIELDS, FOLDER_MIME_TYPE};
use crate::drive_api::{DriveApiClient, RetryPolicy};

/// The version restored in most tests: eight bytes, sent in parts of three.
const OLD: &[u8] = b"abcdefgh";
const PART: u64 = 3;

fn drive(server: &MockServer) -> GoogleDrive {
    let base = Url::parse(&format!("{}/", server.uri())).unwrap();
    let client = DriveApiClient::new(base, Arc::new(StaticToken::new("T")), &HttpClient::direct())
        .with_retry(RetryPolicy { attempts: 3, default_wait: Duration::from_millis(10), max_wait: Duration::from_millis(50) });
    GoogleDrive::new(client)
}

/// A gate that lets `parts` parts go, then says no, counting the times it was asked; watching
/// a cloud, it notes how many times the file was read by then, each time.
struct Gate {
    parts: usize,
    asked: AtomicUsize,
    watched: Option<Arc<Mutex<Cloud>>>,
    reads_seen: Mutex<Vec<usize>>,
}

impl Gate {
    fn open() -> Self {
        Self::letting(usize::MAX)
    }

    fn letting(parts: usize) -> Self {
        Self { parts, asked: AtomicUsize::new(0), watched: None, reads_seen: Mutex::new(Vec::new()) }
    }

    fn watching(cloud: &Arc<Mutex<Cloud>>) -> Self {
        Self { watched: Some(Arc::clone(cloud)), ..Self::open() }
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    fn reads_seen(&self) -> Vec<usize> {
        self.reads_seen.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl RestoreGate for Gate {
    async fn may_send_part(&self) -> bool {
        if let Some(cloud) = &self.watched {
            let reads = cloud.lock().unwrap().file_reads;
            self.reads_seen.lock().unwrap().push(reads);
        }
        self.asked.fetch_add(1, Ordering::SeqCst) < self.parts
    }
}

/// What the fake Google Drive does wrong, once each.
#[derive(Default)]
struct Faults {
    /// The part sent at this offset is taken, and its answer is a `500`.
    lose_answer_at: Option<u64>,
    /// Where the session stands is answered `500`.
    status_fails: bool,
    /// The session takes no more than this many bytes of the part sent at this offset.
    take_at_most: Option<(u64, u64)>,
    /// The version's bytes are refused `403` for this reason, as Google refuses an unmarked old
    /// one.
    refuse_download: Option<&'static str>,
    /// The version's bytes come with its last byte changed.
    wrong_bytes: bool,
    /// After the part at this offset, the file's content is written by someone else.
    written_after: Option<u64>,
    /// After the part at this offset, the file is renamed by someone else.
    renamed_after: Option<u64>,
    /// The part at this offset is refused `429`, to be sent again in 30 s.
    throttled_at: Option<u64>,
    /// The session answers a part with a place past the content's end.
    past_the_end: bool,
}

/// The cloud's file `F` in My Drive's root `ROOT`: its revisions, the current one last, and an
/// upload session into it.
struct Cloud {
    base: String,
    name: String,
    /// How many times the file's metadata was read.
    file_reads: usize,
    revisions: Vec<(String, Vec<u8>)>,
    session: Option<(u64, Vec<u8>)>,
    faults: Faults,
}

impl Cloud {
    fn head(&self) -> &(String, Vec<u8>) {
        self.revisions.last().unwrap()
    }

    fn file(&self) -> Value {
        let (head, content) = self.head();
        json!({ "id": "F", "name": self.name, "mimeType": "text/plain", "parents": ["ROOT"], "size": content.len().to_string(),
                "md5Checksum": Md5Hasher::of(content).as_str(), "headRevisionId": head, "modifiedTime": "2026-12-15T10:00:00Z" })
    }

    fn write(&mut self, content: Vec<u8>) {
        let id = format!("R{}", self.revisions.len() + 1);
        self.revisions.push((id, content));
    }

    fn revision(&self, id: &str) -> Option<&Vec<u8>> {
        self.revisions.iter().find(|(revision, _)| revision == id).map(|(_, content)| content)
    }

    fn session_answer(&self) -> ResponseTemplate {
        match &self.session {
            Some((_, taken)) if taken.is_empty() => ResponseTemplate::new(308),
            Some((_, taken)) => ResponseTemplate::new(308).insert_header("range", format!("bytes=0-{}", taken.len() - 1).as_str()),
            None => ResponseTemplate::new(200).set_body_json(self.file()),
        }
    }

    fn answer(&mut self, request: &Request) -> ResponseTemplate {
        let query = |name: &str| request.url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned());
        let header = |name: &str| request.headers.get(name).and_then(|value| value.to_str().ok()).map(str::to_owned);
        let segments: Vec<&str> = request.url.path().trim_start_matches('/').split('/').collect();
        match (request.method.as_str(), segments.as_slice()) {
            ("GET", ["drive", "v3", "files", "root"]) => ResponseTemplate::new(200).set_body_json(json!({ "id": "ROOT" })),
            ("GET", ["drive", "v3", "files", "ROOT"]) => ResponseTemplate::new(200).set_body_json(json!({ "id": "ROOT", "name": "My Drive", "mimeType": FOLDER_MIME_TYPE })),
            ("GET", ["drive", "v3", "files", "F"]) => {
                self.file_reads += 1;
                ResponseTemplate::new(200).set_body_json(self.file())
            }
            ("GET", ["drive", "v3", "files", "F", "revisions", id]) => {
                let Some(content) = self.revision(id).cloned() else {
                    return refusal(404, "notFound");
                };
                if query("alt").as_deref() != Some("media") {
                    return ResponseTemplate::new(200).set_body_json(json!({ "id": id, "size": content.len().to_string(), "md5Checksum": Md5Hasher::of(&content).as_str() }));
                }
                if let Some(reason) = self.faults.refuse_download {
                    return refusal(403, reason);
                }
                let mut served = content.clone();
                if self.faults.wrong_bytes {
                    *served.last_mut().unwrap() ^= 1;
                }
                let range = header("range").unwrap();
                let (from, last) = range.strip_prefix("bytes=").unwrap().split_once('-').unwrap();
                let (from, last): (usize, usize) = (from.parse().unwrap(), last.parse().unwrap());
                ResponseTemplate::new(206).insert_header("content-range", format!("bytes {from}-{last}/{}", content.len()).as_str()).set_body_bytes(served[from..=last].to_vec())
            }
            ("PATCH", ["upload", "drive", "v3", "files", "F"]) if query("uploadType").as_deref() == Some("resumable") => {
                self.session = Some((header("x-upload-content-length").unwrap().parse().unwrap(), Vec::new()));
                ResponseTemplate::new(200).insert_header("location", format!("{}/upload/drive/v3/files/F?uploadType=resumable&upload_id=U", self.base).as_str())
            }
            ("PATCH", ["upload", "drive", "v3", "files", "F"]) => {
                // Sent whole: an empty content, whose answer may be lost.
                self.write(Vec::new());
                match self.faults.lose_answer_at.take() {
                    Some(_) => refusal(500, "backendError"),
                    None => ResponseTemplate::new(200).set_body_json(self.file()),
                }
            }
            ("PUT", ["upload", "drive", "v3", "files", "F"]) => {
                let range = header("content-range").unwrap();
                if range.starts_with("bytes */") {
                    return match std::mem::take(&mut self.faults.status_fails) {
                        true => refusal(500, "backendError"),
                        false => self.session_answer(),
                    };
                }
                let (first, _) = range.strip_prefix("bytes ").unwrap().split_once('-').unwrap();
                let first: u64 = first.parse().unwrap();
                if self.faults.throttled_at == Some(first) {
                    self.faults.throttled_at = None;
                    return refusal(429, "rateLimitExceeded").insert_header("retry-after", "30");
                }
                let (size, taken) = self.session.as_mut().unwrap();
                assert_eq!(first, taken.len() as u64, "a part sent from where the session stands");
                let takes = match self.faults.take_at_most {
                    Some((at, most)) if at == first => {
                        self.faults.take_at_most = None;
                        request.body.len().min(most as usize)
                    }
                    _ => request.body.len(),
                };
                taken.extend_from_slice(&request.body[..takes]);
                if taken.len() as u64 == *size {
                    let content = std::mem::take(taken);
                    self.session = None;
                    self.write(content);
                }
                if self.faults.written_after == Some(first) {
                    self.write(b"written meanwhile".to_vec());
                }
                if self.faults.renamed_after == Some(first) {
                    self.name = "G.txt".into();
                }
                if std::mem::take(&mut self.faults.past_the_end) {
                    let size = self.session.as_ref().map_or(0, |(size, _)| *size);
                    return ResponseTemplate::new(308).insert_header("range", format!("bytes=0-{size}").as_str());
                }
                match self.faults.lose_answer_at == Some(first) {
                    true => {
                        self.faults.lose_answer_at = None;
                        refusal(500, "backendError")
                    }
                    false => self.session_answer(),
                }
            }
            _ => ResponseTemplate::new(418),
        }
    }
}

fn refusal(status: u16, reason: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_json(json!({ "error": { "code": status, "message": reason, "errors": [{ "reason": reason }] } }))
}

struct Fake(Arc<Mutex<Cloud>>);

impl Respond for Fake {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        self.0.lock().unwrap().answer(request)
    }
}

/// A fake Google Drive whose file `F` has the revision `R1` of `old`, and `R2` of `new`,
/// its current content; with `faults`.
async fn start(old: &[u8], faults: Faults) -> (MockServer, Arc<Mutex<Cloud>>) {
    let server = MockServer::start().await;
    let cloud = Arc::new(Mutex::new(Cloud { base: server.uri(), name: "F.txt".into(), file_reads: 0, revisions: vec![("R1".into(), old.to_vec()), ("R2".into(), b"new".to_vec())], session: None, faults }));
    Mock::given(any()).respond_with(Fake(Arc::clone(&cloud))).mount(&server).await;
    (server, cloud)
}

/// The precondition of `F` as the list of its revisions read it.
fn as_listed(cloud: &Arc<Mutex<Cloud>>) -> WritePrecondition {
    let file: FileResource = serde_json::from_value(cloud.lock().unwrap().file()).unwrap();
    WritePrecondition { item_tag: Some(item_tag_of(&file)), ..WritePrecondition::default() }
}

async fn restore(server: &MockServer, cloud: &Arc<Mutex<Cloud>>, gate: &Gate) -> Result<RevisionRestore, CloudError> {
    restore_of(server, cloud, "R1", gate, PART).await
}

async fn restore_of(server: &MockServer, cloud: &Arc<Mutex<Cloud>>, revision: &str, gate: &Gate, part_size: u64) -> Result<RevisionRestore, CloudError> {
    drive(server).restore_parts(&CloudItemId::new("F"), &RevisionId::new(revision), &as_listed(cloud), gate, part_size).await
}

/// The ranges each request of `method_name` asked for, by the header `name`.
async fn ranges(server: &MockServer, method_name: &str, name: &str) -> Vec<String> {
    let requests = server.received_requests().await.unwrap();
    requests.iter().filter(|request| request.method.as_str() == method_name).filter_map(|request| request.headers.get(name)).map(|value| value.to_str().unwrap().to_owned()).collect()
}

fn head(cloud: &Arc<Mutex<Cloud>>) -> (String, Vec<u8>) {
    cloud.lock().unwrap().head().clone()
}

fn revision(id: &str, time: Option<&str>) -> RevisionResource {
    RevisionResource { id: id.into(), modified_time: time.map(str::to_owned), ..RevisionResource::default() }
}

#[test]
fn the_current_revision_is_first_and_the_rest_newest_first() {
    let listed = vec![revision("A", Some("2026-01-01T00:00:00Z")), revision("B", None), revision("H", Some("2025-01-01T00:00:00Z")), revision("C", Some("2026-06-01T00:00:00Z"))];
    let ids = |revisions: Vec<FileRevision>| revisions.into_iter().map(|revision| revision.id.as_str().to_owned()).collect::<Vec<_>>();
    assert_eq!(ids(order_revisions(listed.clone(), Some("H"))), ["H", "C", "A", "B"], "the current one by its id, whatever its time");
    assert_eq!(ids(order_revisions(listed, Some("gone"))), ["C", "A", "H", "B"], "a list without the current one is by time alone");
}

#[tokio::test]
async fn a_files_revisions_are_listed_every_page_the_current_one_first() {
    let server = MockServer::start().await;
    Mock::given(method("GET")).and(path("/drive/v3/files/root")).respond_with(ResponseTemplate::new(200).set_body_json(json!({ "id": "ROOT" }))).mount(&server).await;
    let file = json!({ "id": "F", "name": "F.txt", "mimeType": "text/plain", "parents": ["ROOT"], "headRevisionId": "R2", "trashed": false });
    Mock::given(method("GET")).and(path("/drive/v3/files/F")).and(query_param("fields", FILE_FIELDS)).respond_with(ResponseTemplate::new(200).set_body_json(file)).mount(&server).await;
    Mock::given(method("GET")).and(path("/drive/v3/files/F/revisions")).and(query_param_is_missing("pageToken"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "nextPageToken": "N", "revisions": [
            { "id": "R1", "modifiedTime": "2026-12-20T10:00:00Z", "size": "5", "lastModifyingUser": { "displayName": "Ann" } },
        ] })))
        .mount(&server).await;
    Mock::given(method("GET")).and(path("/drive/v3/files/F/revisions")).and(query_param("pageToken", "N"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "revisions": [{ "id": "R2", "modifiedTime": "2026-12-20T09:00:00Z", "size": "3" }] })))
        .mount(&server).await;
    let revisions = drive(&server).list_revisions(&CloudItemId::new("F")).await.unwrap();
    assert_eq!(revisions, vec![
        FileRevision { id: RevisionId::new("R2"), modified_at: Some(1_797_757_200), modified_by: None, size: Some(3) },
        FileRevision { id: RevisionId::new("R1"), modified_at: Some(1_797_760_800), modified_by: Some("Ann".into()), size: Some(5) },
    ]);
}

#[tokio::test]
async fn a_revision_is_restored_part_by_part_under_the_contents_guard() {
    let (server, cloud) = start(OLD, Faults::default()).await;
    let gate = Gate::watching(&cloud);
    let before = now();
    assert_eq!(restore(&server, &cloud, &gate).await, Ok(RevisionRestore::Made));
    assert_eq!(head(&cloud), ("R3".to_owned(), OLD.to_vec()), "the version is a new revision, the file's content");
    assert_eq!(ranges(&server, "GET", "range").await, ["bytes=0-2", "bytes=3-5", "bytes=6-7"], "read a part at a time");
    assert_eq!(ranges(&server, "PUT", "content-range").await, ["bytes 0-2/8", "bytes 3-5/8", "bytes 6-7/8"]);
    // Read by the list's tag and at the session's opening; before the last part the file is
    // read again, and the gate asked after it.
    assert_eq!(gate.reads_seen(), [2, 2, 3], "the gate before each part");
    let opened = server.received_requests().await.unwrap().into_iter().find(|request| request.method.as_str() == "PATCH").unwrap();
    let mtime = serde_json::from_slice::<Value>(&opened.body).unwrap()["modifiedTime"].as_str().and_then(parse_rfc3339).unwrap();
    assert!(mtime >= before, "the restore's time, not the version's");
}

#[tokio::test]
async fn a_gate_that_says_no_stops_the_restore_before_the_next_part() {
    let (server, cloud) = start(OLD, Faults::default()).await;
    let gate = Gate::letting(1);
    assert_eq!(restore(&server, &cloud, &gate).await, Ok(RevisionRestore::Stopped));
    assert_eq!(ranges(&server, "PUT", "content-range").await, ["bytes 0-2/8"], "the first part alone");
    assert_eq!(head(&cloud).0, "R2", "the content is as it was");
    let (server, cloud) = start(OLD, Faults::default()).await;
    assert_eq!(restore_of(&server, &cloud, "R1", &Gate::letting(0), 100).await, Ok(RevisionRestore::Stopped));
    assert!(ranges(&server, "PUT", "content-range").await.is_empty(), "the only part is not sent");
    assert_eq!(head(&cloud).0, "R2");
}

#[tokio::test]
async fn a_part_whose_answer_is_lost_goes_on_from_where_the_session_stands() {
    let (server, cloud) = start(OLD, Faults { lose_answer_at: Some(3), ..Faults::default() }).await;
    assert_eq!(restore(&server, &cloud, &Gate::open()).await, Ok(RevisionRestore::Made));
    assert_eq!(ranges(&server, "PUT", "content-range").await, ["bytes 0-2/8", "bytes 3-5/8", "bytes */8", "bytes 6-7/8"]);
    assert_eq!(head(&cloud).1, OLD);
}

#[tokio::test]
async fn a_part_google_took_less_of_goes_on_from_where_it_stopped() {
    let (server, cloud) = start(OLD, Faults { take_at_most: Some((0, 2)), ..Faults::default() }).await;
    assert_eq!(restore(&server, &cloud, &Gate::open()).await, Ok(RevisionRestore::Made), "the bytes read again are not hashed again");
    assert_eq!(ranges(&server, "GET", "range").await, ["bytes=0-2", "bytes=2-4", "bytes=5-7"]);
    assert_eq!(head(&cloud).1, OLD);
    let (server, cloud) = start(OLD, Faults { take_at_most: Some((6, 1)), ..Faults::default() }).await;
    assert_eq!(restore(&server, &cloud, &Gate::open()).await, Ok(RevisionRestore::Made), "the last part, taken short, is the last part again");
    assert_eq!(ranges(&server, "PUT", "content-range").await, ["bytes 0-2/8", "bytes 3-5/8", "bytes 6-7/8", "bytes 7-7/8"]);
    assert_eq!(head(&cloud).1, OLD);
}

#[tokio::test]
async fn a_last_part_whose_answer_is_lost_and_not_told_may_have_been_restored() {
    let (server, cloud) = start(OLD, Faults { lose_answer_at: Some(6), status_fails: true, ..Faults::default() }).await;
    match restore(&server, &cloud, &Gate::open()).await {
        Err(CloudError::Transient(why)) => assert_eq!(why, "Google Drive answered 500: backendError; the version may have been restored all the same"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_last_part_whose_answer_is_lost_is_made_when_the_session_says_so() {
    let (server, cloud) = start(OLD, Faults { lose_answer_at: Some(6), ..Faults::default() }).await;
    assert_eq!(restore(&server, &cloud, &Gate::open()).await, Ok(RevisionRestore::Made));
    assert_eq!(head(&cloud).1, OLD);
}

#[tokio::test]
async fn a_session_that_goes_no_further_or_past_the_end_ends_the_restore_with_nothing_restored() {
    let (server, cloud) = start(OLD, Faults { take_at_most: Some((0, 0)), ..Faults::default() }).await;
    match restore(&server, &cloud, &Gate::open()).await {
        Err(CloudError::Transient(why)) => assert_eq!(why, "Google Drive had 0 bytes of the version after the part 0..3 was sent; nothing was restored"),
        other => panic!("{other:?}"),
    }
    let (server, cloud) = start(OLD, Faults { past_the_end: true, ..Faults::default() }).await;
    match restore(&server, &cloud, &Gate::open()).await {
        Err(CloudError::Transient(why)) => assert_eq!(why, "Google Drive had 9 bytes of the version after the part 0..3 was sent; nothing was restored", "a place past the end"),
        other => panic!("{other:?}"),
    }
    assert_eq!(ranges(&server, "PUT", "content-range").await, ["bytes 0-2/8"], "nothing is sent after it");
    let (server, cloud) = start(OLD, Faults { lose_answer_at: Some(3), status_fails: true, ..Faults::default() }).await;
    match restore(&server, &cloud, &Gate::open()).await {
        Err(CloudError::Transient(why)) => assert_eq!(why, "Google Drive answered 500: backendError; nothing was restored", "a lost answer before the last part"),
        other => panic!("{other:?}"),
    }
    assert_eq!(head(&cloud).0, "R2");
}

#[tokio::test]
async fn bytes_that_are_not_the_versions_are_never_sent_as_its_last_part() {
    let (server, cloud) = start(OLD, Faults { wrong_bytes: true, ..Faults::default() }).await;
    assert!(matches!(restore(&server, &cloud, &Gate::open()).await, Err(CloudError::Failed(why)) if why.contains("not its content")));
    assert_eq!(ranges(&server, "PUT", "content-range").await, ["bytes 0-2/8", "bytes 3-5/8"]);
    assert_eq!(head(&cloud).0, "R2");
}

#[tokio::test]
async fn a_version_google_gives_out_only_marked_is_refused_with_the_persons_step() {
    for reason in ["downloadRestrictedForRevision", "download_restricted_for_revision"] {
        let (server, cloud) = start(OLD, Faults { refuse_download: Some(reason), ..Faults::default() }).await;
        assert_eq!(restore(&server, &cloud, &Gate::open()).await, Err(CloudError::Failed(REVISION_NOT_GIVEN.into())), "{reason}");
        let requests = server.received_requests().await.unwrap();
        assert!(!requests.iter().any(|request| request.method.as_str() == "PUT"), "{reason}: nothing is sent");
        assert!(!requests.iter().any(|request| request.url.path().contains("/revisions/") && request.method.as_str() != "GET"), "{reason}: nothing is marked");
    }
    let (server, cloud) = start(OLD, Faults { refuse_download: Some("insufficientFilePermissions"), ..Faults::default() }).await;
    assert_eq!(restore(&server, &cloud, &Gate::open()).await, Err(CloudError::Forbidden), "another refusal is the drive's");
}

#[tokio::test]
async fn a_throttled_part_ends_the_restore_and_a_gone_version_is_not_found() {
    let (server, cloud) = start(OLD, Faults { throttled_at: Some(3), ..Faults::default() }).await;
    assert_eq!(restore(&server, &cloud, &Gate::open()).await, Err(CloudError::Throttled { retry_after: Some(Duration::from_secs(30)) }));
    assert_eq!(ranges(&server, "PUT", "content-range").await, ["bytes 0-2/8", "bytes 3-5/8"], "the part is not sent again");
    assert_eq!(head(&cloud).0, "R2");
    let (server, cloud) = start(OLD, Faults::default()).await;
    assert_eq!(restore_of(&server, &cloud, "R9", &Gate::open(), PART).await, Err(CloudError::NotFound));
    assert!(server.received_requests().await.unwrap().iter().all(|request| request.method.as_str() == "GET"), "no session is opened");
}

#[tokio::test]
async fn a_rename_during_the_restore_does_not_end_it() {
    let (server, cloud) = start(OLD, Faults { renamed_after: Some(3), ..Faults::default() }).await;
    assert_eq!(restore(&server, &cloud, &Gate::open()).await, Ok(RevisionRestore::Made));
    assert_eq!(head(&cloud).1, OLD);
    assert_eq!(cloud.lock().unwrap().name, "G.txt");
}

#[tokio::test]
async fn a_file_changed_since_its_versions_were_read_is_never_restored() {
    let (server, cloud) = start(OLD, Faults::default()).await;
    let listed = as_listed(&cloud);
    cloud.lock().unwrap().write(b"newer".to_vec());
    let answer = drive(&server).restore_parts(&CloudItemId::new("F"), &RevisionId::new("R1"), &listed, &Gate::open(), PART).await;
    assert_eq!(answer, Err(CloudError::ItemChanged));
    assert!(server.received_requests().await.unwrap().iter().all(|request| request.method.as_str() == "GET"), "no session is opened");
}

#[tokio::test]
async fn a_file_changed_during_the_restore_is_not_given_its_last_part() {
    let (server, cloud) = start(OLD, Faults { written_after: Some(3), ..Faults::default() }).await;
    assert_eq!(restore(&server, &cloud, &Gate::open()).await, Err(CloudError::ItemChanged));
    assert_eq!(ranges(&server, "PUT", "content-range").await, ["bytes 0-2/8", "bytes 3-5/8"]);
    assert_eq!(head(&cloud).1, b"written meanwhile");
}

#[tokio::test]
async fn an_empty_version_is_sent_whole_and_a_lost_answer_is_read_once() {
    let (server, cloud) = start(b"", Faults::default()).await;
    let gate = Gate::open();
    assert_eq!(restore(&server, &cloud, &gate).await, Ok(RevisionRestore::Made));
    assert_eq!((head(&cloud), gate.asked()), (("R3".to_owned(), Vec::new()), 1));
    assert!(ranges(&server, "GET", "range").await.is_empty(), "nothing to download");
    let (server, cloud) = start(b"", Faults { lose_answer_at: Some(0), ..Faults::default() }).await;
    assert_eq!(restore(&server, &cloud, &Gate::open()).await, Ok(RevisionRestore::Made), "the file has no bytes in another revision");
}

#[tokio::test]
async fn a_part_is_read_as_slices_at_its_place_in_the_version() {
    let part = RevisionPart { offset: 10, bytes: Bytes::from_static(b"abcdef") };
    assert_eq!(part.read(12, 3).await.unwrap(), Bytes::from_static(b"cde"));
    assert_eq!(part.read(9, 2).await, Err(ContentNotRead::Changed), "before the part");
    assert_eq!(part.read(14, 3).await, Err(ContentNotRead::Changed), "past its end");
}
