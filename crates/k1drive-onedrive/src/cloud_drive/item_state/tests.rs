use serde_json::json;

use super::*;
use crate::quickxor::QuickXor;

fn item(value: serde_json::Value) -> DriveItem {
    serde_json::from_value(value).unwrap()
}

fn own() -> DriveId {
    DriveId::new("d0").unwrap()
}

/// The state of the first change `value` is, which is the item's own.
fn present(value: serde_json::Value) -> CloudItemState {
    match to_changes(&item(value.clone()), Some(&own())).unwrap().into_iter().next() {
        Some(CloudChange::Present(state)) => state,
        other => panic!("{value}: {other:?}"),
    }
}

#[test]
fn a_file_item_becomes_a_placed_file_state() {
    let hash = QuickXor::new().finish_base64();
    let state = present(json!({
        "id": "F", "name": "a.jpg", "size": 7, "eTag": "e", "cTag": "c",
        "parentReference": {"id": "R", "driveId": "d0"},
        "file": {"mimeType": "image/jpeg", "hashes": {"quickXorHash": hash}},
        "fileSystemInfo": {"lastModifiedDateTime": "2024-05-01T10:00:00Z"}
    }));
    assert_eq!((state.kind, state.placement, state.name.as_str()), (CloudItemKind::File, Placement::Placed, "a.jpg"));
    assert_eq!(state.parent.map(|parent| parent.item_id), Some(CloudItemId::new("R")));
    assert_eq!(state.item_tag, Some(ItemTag::new("e")));
    let content = state.content.unwrap();
    assert_eq!((content.size, content.mtime, content.mime.as_deref()), (7, 1_714_557_600, Some("image/jpeg")));
    assert_eq!((content.hash, content.content_tag), (Some(ContentHash::new(hash)), Some(ContentTag::new("c"))));
}

#[test]
fn the_root_removals_and_directories_are_told_apart() {
    let root = to_changes(&item(json!({"id": "R", "name": "root", "root": {}, "folder": {}})), Some(&own())).unwrap();
    let [CloudChange::Root(root)] = &root[..] else { panic!("{root:?}") };
    let root = root.clone();
    assert_eq!((root.parent, root.name.as_str(), root.kind, root.placement), (None, "", CloudItemKind::Directory, Placement::Placed));
    assert_eq!(to_changes(&item(json!({"id": "X", "deleted": {"state": "deleted"}})), None).unwrap()[0], CloudChange::Removed(CloudItemId::new("X")));
    let directory = present(json!({"id": "D", "name": "d", "size": 999, "folder": {"childCount": 0}, "parentReference": {"id": "R"}}));
    assert_eq!((directory.kind, directory.content, directory.child_count), (CloudItemKind::Directory, None, Some(0)), "a directory's size is its content's, not a file's");
}

#[test]
fn an_item_of_onedrives_own_kinds_is_not_placed() {
    let cases = [
        (json!({"id": "2", "name": "Personal Vault", "folder": {}, "specialFolder": {"name": "vault"}, "parentReference": {"id": "R"}}), SkipReason::PersonalVault),
        (json!({"id": "3", "name": "shared", "folder": {}, "remoteItem": {"id": "x"}, "parentReference": {"id": "R"}}), SkipReason::Shared),
        (json!({"id": "4", "name": "Notes", "package": {"type": "oneNote"}, "parentReference": {"id": "R"}}), SkipReason::OneNote),
        (json!({"id": "5", "name": "Album", "package": {"type": "album"}, "folder": {}, "parentReference": {"id": "R"}}), SkipReason::Unsupported),
        (json!({"id": "6", "name": "odd", "parentReference": {"id": "R"}}), SkipReason::Unsupported),
    ];
    for (value, reason) in cases {
        assert_eq!(present(value.clone()).placement, Placement::Skipped(reason), "{value}");
    }
    let notebook = present(json!({"id": "4", "name": "Notes", "package": {"type": "oneNote"}, "parentReference": {"id": "R"}}));
    assert_eq!((notebook.kind, notebook.content), (CloudItemKind::Directory, None), "a notebook is no file");
    for name in ["..", ".k1drive-new-1", &"я".repeat(128)] {
        assert_eq!(present(json!({"id": "7", "name": name, "file": {}, "parentReference": {"id": "R"}})).placement, Placement::Placed, "the folder's own reasons are the listing's: {name}");
    }
}

#[test]
fn an_item_is_in_the_drive_its_answer_names_else_in_the_drives_own() {
    let named = present(json!({"id": "F", "name": "a", "file": {}, "parentReference": {"id": "P", "driveId": "D1"}}));
    assert_eq!((named.item.drive_id.as_str(), named.parent.unwrap().drive_id.as_str()), ("d1", "d1"));
    let unnamed = present(json!({"id": "F", "name": "a", "file": {}, "parentReference": {"id": "P"}}));
    assert_eq!(unnamed.item.drive_id, own());
    assert!(to_item_state(&item(json!({"id": "F", "name": "a", "file": {}, "parentReference": {"id": "P"}})), None).is_err(), "no drive is known");
}

#[test]
fn a_hash_is_kept_as_its_kind_writes_it_and_one_that_cannot_be_read_is_none() {
    let mut hasher = QuickXor::new();
    hasher.update(b"abc");
    let hash = hasher.finish_base64();
    let with = |text: &str| present(json!({"id": "F", "name": "a", "file": {"hashes": {"quickXorHash": text}}, "parentReference": {"id": "R"}})).content.unwrap().hash;
    assert_eq!(with(&hash), Some(ContentHash::new(hash.clone())));
    assert_eq!(with("not a hash"), None);
    assert_eq!(with("AAAA"), None, "too short for a QuickXorHash");
}

#[test]
fn an_item_whose_answer_names_no_parent_is_never_the_root() {
    let unplaced = present(json!({"id": "D", "name": "d", "folder": {}, "parentReference": {"driveId": "d1"}}));
    assert_eq!(unplaced.parent.map(|parent| parent.item_id), Some(CloudItemId::new("")), "a parent of no id, which the store refuses");
    let root = to_item_state(&item(json!({"id": "R", "root": {}, "folder": {}})), Some(&own())).unwrap();
    assert_eq!(root.parent, None, "no parent is the root's alone");
}

#[test]
fn a_notebook_is_two_changes_and_every_removal_names_a_link_too() {
    let page = "https://onedrive.live.com/personal/d0/_layouts/15/doc.aspx?resid=N&cid=d0";
    let notebook = json!({
        "id": "N", "name": "Notes", "eTag": "e", "package": {"type": "oneNote"}, "folder": {"childCount": 2},
        "parentReference": {"id": "R"}, "webUrl": page
    });
    let changes = to_changes(&item(notebook), Some(&own())).unwrap();
    let [CloudChange::Present(directory), CloudChange::Present(link)] = &changes[..] else { panic!("{changes:?}") };
    assert_eq!((directory.item.item_id.as_str(), directory.kind, &directory.placement), ("N", CloudItemKind::Directory, &Placement::Skipped(SkipReason::OneNote)));
    assert_eq!((link.item.item_id.as_str(), link.kind, &link.placement), ("N#link", CloudItemKind::File, &Placement::Placed));
    assert_eq!((link.name.as_str(), link.web_link_extension.as_deref()), ("Notes", Some(".onenote.html")));

    let shared = json!({"id": "S", "name": "Shared", "package": {"type": "oneNote"}, "remoteItem": {"id": "x"}, "parentReference": {"id": "R"}, "webUrl": page});
    assert_eq!(to_changes(&item(shared), Some(&own())).unwrap().len(), 1, "a shared notebook has no link yet (#51)");

    let removed = to_changes(&item(json!({"id": "N", "deleted": {"state": "deleted"}})), None).unwrap();
    assert_eq!(removed, [CloudChange::Removed(CloudItemId::new("N")), CloudChange::Removed(CloudItemId::new("N#link"))], "a removed item no longer says what it was");
}
