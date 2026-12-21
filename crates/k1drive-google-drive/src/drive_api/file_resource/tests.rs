use serde_json::json;

use super::*;

#[test]
fn a_files_resource_is_read_with_its_numbers_as_text() {
    let file: FileResource = serde_json::from_value(json!({
        "id": "F", "name": "a.txt", "mimeType": "text/plain", "parents": ["P"], "trashed": false, "size": "1024",
        "md5Checksum": "d41d8cd98f00b204e9800998ecf8427e", "headRevisionId": "R1", "modifiedTime": "2026-12-15T10:00:00.000Z"
    }))
    .unwrap();
    assert_eq!((file.size, file.parents.as_slice(), file.is_folder()), (Some(1024), ["P".to_owned()].as_slice(), false));
    let folder: FileResource = serde_json::from_value(json!({"id": "D", "name": "d", "mimeType": FOLDER_MIME_TYPE})).unwrap();
    assert!(folder.is_folder() && folder.size.is_none() && folder.parents.is_empty());
    let about: About = serde_json::from_value(json!({"storageQuota": {"usage": 7}})).unwrap();
    assert_eq!((about.storage_quota.limit, about.storage_quota.usage), (None, Some(7)), "no limit, a number as a number");
}

#[test]
fn a_revision_is_read_with_its_size_as_text() {
    let page: RevisionList = serde_json::from_value(json!({ "nextPageToken": "N", "revisions": [
        { "id": "R1", "modifiedTime": "2023-11-14T22:15:10.000Z", "size": "2000", "md5Checksum": "abc", "lastModifyingUser": { "displayName": "Ann" } },
        { "id": "R2" }
    ] }))
    .unwrap();
    assert_eq!(page.next_page_token.as_deref(), Some("N"));
    let (first, second) = (&page.revisions[0], &page.revisions[1]);
    assert_eq!((first.size, first.md5_checksum.as_deref(), first.last_modifying_user.as_ref().map(|user| user.display_name.as_str())), (Some(2000), Some("abc"), Some("Ann")));
    assert_eq!((second.size, second.modified_time.as_ref(), second.last_modifying_user.as_ref()), (None, None, None), "each field may be missing");
}
