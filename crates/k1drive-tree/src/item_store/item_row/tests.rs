use super::decide_shown_place;
use crate::model::{Item, ItemKind, PlaceByOwnName};
use crate::sync_plan::tests::{id, listed, place, ROOT};

/// The row of a web link the cloud has in the root under `Notes`, shown under the number 2.
fn numbered_notebook() -> Item {
    let mut row = listed(2, ItemKind::File, ROOT, "Notes (2).onenote.html");
    row.cloud_own_name = Some("Notes".to_owned());
    row.cloud_web_link_extension = Some(".onenote.html".to_owned());
    row.duplicate_number = Some(2);
    row
}

fn by_own_name(parent: crate::model::LocalItemId, own_name: &str) -> PlaceByOwnName {
    PlaceByOwnName { parent_local_item_id: parent, own_name: own_name.to_owned() }
}

/// A number is the directory's, the own name's and the extension's it was given for: it stays
/// while the three do, and goes when any of them changes, the name then shown as the cloud has
/// it. A name that ends as a number does is the item's own, shown as it is.
#[test]
fn a_number_stays_while_the_directory_the_own_name_and_the_extension_do() {
    let row = numbered_notebook();
    let notebook = Some(".onenote.html");
    assert_eq!(decide_shown_place(Some(&row), &by_own_name(ROOT, "Notes"), notebook), (place(ROOT, "Notes (2).onenote.html"), Some(2)));
    assert_eq!(decide_shown_place(Some(&row), &by_own_name(id(7), "Notes"), notebook), (place(id(7), "Notes.onenote.html"), None), "another directory");
    assert_eq!(decide_shown_place(Some(&row), &by_own_name(ROOT, "Plans"), notebook), (place(ROOT, "Plans.onenote.html"), None), "another own name");
    assert_eq!(decide_shown_place(Some(&row), &by_own_name(ROOT, "Notes"), Some(".gdoc.html")), (place(ROOT, "Notes.gdoc.html"), None), "another extension");
    assert_eq!(decide_shown_place(None, &by_own_name(ROOT, "Notes"), notebook), (place(ROOT, "Notes.onenote.html"), None), "a row that is new");

    let own = listed(3, ItemKind::File, ROOT, "Report (2).docx");
    assert_eq!(decide_shown_place(Some(&own), &by_own_name(ROOT, "Report (2).docx"), None), (place(ROOT, "Report (2).docx"), None), "not doubled");
}
