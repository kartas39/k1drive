use k1drive_cloud::{CloudItemReference, ContentHasher, DriveId, ItemTag};
use serde_json::json;

use super::*;

fn item(value: serde_json::Value) -> DriveItem {
    serde_json::from_value(value).unwrap()
}

const PAGE: &str = "https://onedrive.live.com/personal/c/_layouts/15/doc.aspx?resid=N&cid=c";

fn notebook(page: Option<&str>) -> DriveItem {
    let mut value = json!({
        "id": "C!sN", "name": "Notes", "eTag": "\"{N},3\"", "size": 22522,
        "package": {"type": "oneNote"}, "folder": {"childCount": 2},
        "parentReference": {"id": "C!sR", "driveId": "c"},
        "fileSystemInfo": {"lastModifiedDateTime": "2026-12-18T16:15:08Z"}
    });
    if let Some(page) = page {
        value["webUrl"] = json!(page);
    }
    item(value)
}

fn directory_state() -> CloudItemState {
    let reference = |id: &str| CloudItemReference { drive_id: DriveId::new("c").unwrap(), item_id: CloudItemId::new(id) };
    CloudItemState {
        item: reference("C!sN"),
        parent: Some(reference("C!sR")),
        name: "Notes".into(),
        kind: CloudItemKind::Directory,
        content: None,
        item_tag: Some(ItemTag::new("\"{N},3\"")),
        placement: Placement::Skipped(SkipReason::OneNote),
        child_count: Some(2),
        created_at: Some(1_700_000_000),
        web_link_extension: None,
    }
}

#[test]
fn a_notebook_of_ones_own_has_a_link_and_no_other_item_has() {
    assert!(has_link(&notebook(Some(PAGE))));
    assert!(has_link(&notebook(None)), "one with no page has a link, not placed");
    let shared = item(json!({"id": "S", "name": "Shared notes", "package": {"type": "oneNote"}, "remoteItem": {"id": "x"}}));
    assert!(!has_link(&shared), "a notebook shared with the account is the shared folders' (#51)");
    let other = item(json!({"id": "P", "name": "Album", "package": {"type": "album"}}));
    assert!(!has_link(&other), "a package of another type");
    let folder = item(json!({"id": "F", "name": "Notes", "folder": {"childCount": 0}}));
    assert!(!has_link(&folder));
}

#[test]
fn a_links_id_names_its_notebook_and_a_graph_id_names_itself() {
    let link = link_id_of("D940AD35D1B7E869!s155cd023b3a147fa9aa891c6c201513d");
    assert_eq!(link.as_str(), "D940AD35D1B7E869!s155cd023b3a147fa9aa891c6c201513d#link");
    assert_eq!(named(&link), NamedItem::NotebookLink { notebook: "D940AD35D1B7E869!s155cd023b3a147fa9aa891c6c201513d" });
    assert_eq!(named(&CloudItemId::new("01ABCDEF")), NamedItem::Graph("01ABCDEF"));
    assert_eq!(named(&CloudItemId::new("#link")), NamedItem::Graph("#link"), "no notebook is named before it");
}

#[test]
fn a_links_state_is_its_notebooks_page_as_a_file_beside_it() {
    let link = link_state_of(&directory_state(), &notebook(Some(PAGE)));
    assert_eq!(link.item.item_id, link_id_of("C!sN"));
    assert_eq!(link.item.drive_id.as_str(), "c");
    assert_eq!(link.parent.as_ref().map(|parent| parent.item_id.as_str()), Some("C!sR"), "beside the notebook, not in it");
    assert_eq!((link.name.as_str(), link.web_link_extension.as_deref()), ("Notes", Some(".onenote.html")));
    assert_eq!((link.kind, link.placement, link.child_count), (CloudItemKind::File, Placement::Placed, None));
    assert_eq!(link.item_tag, Some(ItemTag::new("\"{N},3\"")), "a move or a removal is guarded by the notebook's tag");
    assert_eq!(link.created_at, Some(1_700_000_000));

    let bytes = k1drive_cloud::web_link::bytes_of(PAGE);
    let mut hasher = QuickXor::new();
    ContentHasher::update(&mut hasher, &bytes);
    let content = link.content.unwrap();
    assert_eq!((content.size, content.mtime), (bytes.len() as u64, 1_797_610_508), "the page's bytes, not the notebook's 22522");
    assert_eq!(content.hash, Some(ContentHasher::finish(&hasher)), "QuickXorHash, the drive's own kind");
    assert_eq!((content.content_tag, content.mime.as_deref()), (None, Some("text/html")));

    let unplaced = link_state_of(&directory_state(), &notebook(None));
    assert_eq!(unplaced.placement, Placement::Skipped(SkipReason::Unsupported), "no page to open");
}
