//! A SharePoint library from its adding to its removal, read-only and synced both ways, in an
//! account whose own OneDrive is on no folder.
//!
//! Ignored in an ordinary run, as `fuse` is: it mounts a filesystem.

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::json;
use wiremock::matchers::{body_string_contains, method, path, path_regex, query_param};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::common::{mock_identity, mock_person, mock_refresh, run_signing_in, start_daemon_syncing};
use super::*;

const ADDRESS: &str = "https://h.example/sites/Marketing/Shared%20Documents";

/// `account consent --libraries` lets the account find its libraries, and `library add` registers the folder. Then its files are read as
/// they are downloaded, nothing can be made in it, the calls by path find it, and after the
/// removal what was downloaded stays, the user's own again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "mounts a filesystem: run in the VM (tests/fuse-probe/run.sh cli)"]
async fn a_library_is_added_read_and_removed() {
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
    mock_person(&server, "AT1", "P1").await;
    mock_refresh(&server, "Files.Read.All Sites.Read.All User.Read offline_access").await;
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
        let allowed = run_signing_in(&address, &["account", "consent", "--libraries"], "code=lib-code");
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
        let listed = out_text(&run(&address, &["account", "list"]));
        assert!(listed.contains("Marketing - Documents") && listed.contains(&folder.display().to_string()), "{listed}");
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

        let removed = run(&address, &["account", "remove", "Marketing - Documents", "--yes"]);
        assert!(removed.status.success(), "{removed:?}");
        assert_eq!(std::fs::read_to_string(&plan).unwrap(), "plan", "what was downloaded stays");
        assert!(!folder.join("later.txt").exists(), "what was not is not there");
        assert_ne!(std::fs::metadata(&folder).unwrap().permissions().mode() & 0o200, 0, "the folder is the user's own again");
    });
    done.await.unwrap();
    assert_eq!(daemon.manager.registry().accounts().len(), 1, "the own OneDrive goes on alone");
}

/// The library b!L1 as SharePoint keeps it (measured 2026-12-18): a `.docx` it is sent becomes
/// another content, and the last part of a new content of a file is refused when its session was
/// told the file's time.
#[derive(Clone)]
struct SharePoint {
    base: String,
    files: Arc<Mutex<Files>>,
}

#[derive(Default)]
struct Files {
    /// By id: the name, the content and how often it changed.
    kept: BTreeMap<String, (String, String, u32)>,
    removed: Vec<String>,
    /// By number: the file's id, its name, and whether the last part is refused.
    sessions: Vec<(String, String, bool)>,
    /// The contents sent, in order.
    sent: Vec<String>,
    /// How many times a file was given.
    time_count: u32,
}

impl SharePoint {
    fn item(&self, id: &str, (name, content, change): &(String, String, u32)) -> serde_json::Value {
        let mut hasher = k1drive_onedrive::quickxor::QuickXor::new();
        hasher.update(content.as_bytes());
        json!({
            "id": id, "name": name, "size": content.len(), "cTag": format!("c{id}-{change}"), "eTag": format!("e{id}-{change}"),
            "file": {"hashes": {"quickXorHash": hasher.finish_base64()}}, "parentReference": {"id": "LR", "driveId": "b!L1"},
            "@microsoft.graph.downloadUrl": format!("{}/dl/{id}", self.base),
        })
    }

    /// The names and the contents there are.
    fn kept(&self) -> Vec<(String, String)> {
        self.files.lock().unwrap().kept.values().map(|(name, content, _)| (name.clone(), content.clone())).collect()
    }
}

impl Respond for SharePoint {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap_or_default();
        let route = request.url.path().replace("%21", "!");
        let parts: Vec<&str> = route.trim_start_matches("/drives/b!L1/").trim_start_matches('/').split('/').collect();
        let answer = |status, body: serde_json::Value| ResponseTemplate::new(status).set_body_json(body);
        let missing = || answer(404, json!({"error": {"code": "itemNotFound", "message": "not found"}}));
        let mut files = self.files.lock().unwrap();
        let is_told_time = body["item"].get("fileSystemInfo").is_some();
        match (request.method.as_str(), parts.as_slice()) {
            ("GET", ["drives", "b!L1"]) => answer(200, json!({"id": "b!L1"})),
            ("GET", ["root", "delta"]) => {
                let mut value = vec![json!({"id": "LR", "root": {}, "folder": {}})];
                value.extend(files.kept.iter().map(|(id, file)| self.item(id, file)));
                value.extend(files.removed.iter().map(|id| json!({"id": id, "deleted": {}})));
                answer(200, json!({"value": value, "@odata.deltaLink": format!("{}/drives/b!L1/root/delta?token=T", self.base)}))
            }
            ("POST", ["items", "LR:", name, "createUploadSession"]) => {
                let id = format!("F{}", files.sessions.len());
                files.sessions.push((id, name.trim_end_matches(':').to_owned(), false));
                answer(200, json!({"uploadUrl": format!("{}/upload/{}", self.base, files.sessions.len() - 1), "expirationDateTime": "2099-01-01T00:00:00Z"}))
            }
            ("POST", ["items", id, "createUploadSession"]) => {
                let Some((name, _, change)) = files.kept.get(*id).cloned() else { return missing() };
                let tag = request.headers.get("if-match").map(|tag| tag.to_str().unwrap().to_owned()).unwrap_or_default();
                if ![format!("c{id}-{change}"), format!("e{id}-{change}")].contains(&tag) {
                    return answer(412, json!({"error": {"code": "notAllowed", "message": tag}}));
                }
                files.sessions.push(((*id).to_owned(), name, is_told_time));
                answer(200, json!({"uploadUrl": format!("{}/upload/{}", self.base, files.sessions.len() - 1), "expirationDateTime": "2099-01-01T00:00:00Z"}))
            }
            ("PUT", ["upload", number]) => {
                let (id, name, is_refused) = files.sessions[number.parse::<usize>().unwrap()].clone();
                if is_refused {
                    return missing();
                }
                let sent = String::from_utf8(request.body.clone()).unwrap();
                let content = if name.ends_with(".docx") { format!("{sent} (kept by SharePoint)") } else { sent.clone() };
                files.sent.push(sent);
                let change = files.kept.get(&id).map_or(0, |(_, _, change)| change + 1);
                let file = (name, content, change);
                files.kept.insert(id.clone(), file.clone());
                answer(201, self.item(&id, &file))
            }
            ("PATCH", ["items", id]) => {
                files.time_count += u32::from(body.get("fileSystemInfo").is_some());
                let Some(file) = files.kept.get_mut(*id) else { return missing() };
                if let Some(name) = body["name"].as_str() {
                    file.0 = name.to_owned();
                }
                let file = file.clone();
                answer(200, self.item(id, &file))
            }
            ("DELETE", ["items", id]) => {
                files.kept.remove(*id);
                files.removed.push((*id).to_owned());
                ResponseTemplate::new(204)
            }
            ("GET", ["items", id]) => files.kept.get(*id).map_or_else(missing, |file| answer(200, self.item(id, file))),
            ("GET", ["dl", id]) => files.kept.get(*id).map_or_else(missing, |(_, content, _)| ResponseTemplate::new(200).set_body_bytes(content.clone())),
            _ => answer(400, json!({"error": {"code": "invalidRequest", "message": route}})),
        }
    }
}

/// In a read-write account what is made, changed, renamed and removed in a library's folder is so
/// in SharePoint. A Word file SharePoint changes as it takes it is sent once, and the folder then
/// has SharePoint's version.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "mounts a filesystem: run in the VM (tests/fuse-probe/run.sh cli)"]
async fn a_library_of_a_read_write_account_is_synced_both_ways() {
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
            "scope": "Files.Read.All Files.ReadWrite.All Sites.Read.All User.Read offline_access"
        })))
        .mount(&server)
        .await;
    mock_person(&server, "AT1", "P1").await;
    mock_refresh(&server, "Files.Read.All Files.ReadWrite.All Sites.Read.All User.Read offline_access").await;
    mock_identity(&server, "good-code", "AT1", "ann@outlook.com", "D1").await;
    for (route, answer) in [
        ("/sites/h.example:/sites/Marketing", json!({"id": "S1", "displayName": "Marketing"})),
        ("/sites/S1/drives", json!({"value": [{"id": "b!L1", "name": "Documents", "driveType": "documentLibrary", "webUrl": ADDRESS}]})),
    ] {
        Mock::given(method("GET")).and(path(route)).respond_with(ResponseTemplate::new(200).set_body_json(answer)).mount(&server).await;
    }
    let sharepoint = SharePoint { base: server.uri(), files: Arc::default() };
    Mock::given(path_regex(r"^/(drives/b(!|%21)L1|upload|dl)(/|$)")).respond_with(sharepoint.clone()).mount(&server).await;
    let (bus, config, home) = (TestBus::start(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let _daemon = start_daemon_syncing(&bus, config.path(), &server).await;
    let folder = home.path().join("Marketing");
    std::fs::create_dir(&folder).unwrap();
    let address = bus.address().to_owned();
    let done = tokio::task::spawn_blocking(move || {
        let account = run_signing_in(&address, &["account", "add", "--mode", "read-write"], "code=good-code");
        assert!(account.status.success(), "{account:?}");
        let allowed = run_signing_in(&address, &["account", "consent", "--libraries"], "code=lib-code");
        assert!(allowed.status.success(), "{allowed:?}");
        let added = run(&address, &["library", "add", ADDRESS, folder.to_str().unwrap()]);
        assert!(added.status.success() && out_text(&added).contains("What you change there is uploaded"), "{added:?}");
        let wait_for = |what: &str, is_so: &dyn Fn() -> bool| {
            for _ in 0..1500 {
                if is_so() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let status = out_text(&run(&address, &["status"]));
            panic!("{what}: SharePoint has {:?}; {status}", sharepoint.kept());
        };
        let (report, notes) = (folder.join("report.docx"), folder.join("notes.txt"));
        let has = |path: &Path, content: &str| std::fs::read_to_string(path).is_ok_and(|read| read == content);

        wait_for("the folder takes changes", &|| std::fs::write(&report, "draft").is_ok());
        std::fs::write(&notes, "as sent").unwrap();
        let kept = |report: &str, content: &str| {
            let mut kept = sharepoint.kept();
            kept.sort();
            kept == [("notes.txt".to_owned(), "as sent".to_owned()), (report.to_owned(), format!("{content} (kept by SharePoint)"))]
        };
        wait_for("both are sent", &|| kept("report.docx", "draft"));
        let is_downloaded = || out_text(&run(&address, &["sync", "state", report.to_str().unwrap()])).trim() == "hydrated";
        // A size of SharePoint's version, so that the copy that was sent is not taken for it; and nothing read the file.
        let has_size = |content: &str| std::fs::metadata(&report).is_ok_and(|data| data.len() == format!("{content} (kept by SharePoint)").len() as u64);
        wait_for("SharePoint's version is downloaded unasked", &|| has_size("draft") && is_downloaded());
        wait_for("SharePoint's version is here", &|| has(&report, "draft (kept by SharePoint)"));

        std::fs::write(&report, "second").unwrap();
        wait_for("the change is sent", &|| kept("report.docx", "second"));
        wait_for("SharePoint's version of it is downloaded unasked", &|| has_size("second") && is_downloaded());
        wait_for("SharePoint's version of it is here", &|| has(&report, "second (kept by SharePoint)"));
        // Longer than an upload waits after a change: nothing is sent again.
        std::thread::sleep(Duration::from_secs(4));
        let mut sent = sharepoint.files.lock().unwrap().sent.clone();
        sent.sort();
        assert_eq!(sent, ["as sent", "draft", "second"], "each once");
        assert_eq!(sharepoint.files.lock().unwrap().time_count, 3, "the file's time goes after each");

        std::fs::rename(&report, folder.join("plan.docx")).unwrap();
        wait_for("the new name is sent", &|| kept("plan.docx", "second"));
        std::fs::remove_file(folder.join("plan.docx")).unwrap();
        wait_for("the removal is sent", &|| sharepoint.kept().len() == 1);
        let mut names: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        names.sort();
        assert_eq!(names, ["notes.txt"], "and no conflict copy");
        let removed = run(&address, &["account", "remove", "Marketing - Documents", "--yes"]);
        assert!(removed.status.success(), "{removed:?}");
        assert!(has(&notes, "as sent"));
    });
    done.await.unwrap();
}
