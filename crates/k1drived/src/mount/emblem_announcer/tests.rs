use super::*;
use crate::mount::item_fixture::ItemFixture;
use crate::mount::TakeDownCause;

/// What is queued on the bridge of `fixture`, taking for granted that all of it is touches of
/// marks: the items, a change after the other.
fn list_touched(fixture: &ItemFixture) -> Vec<LocalItemId> {
    let touched = |change: Vec<ItemAnnouncement>| match change[..] {
        [ItemAnnouncement::MarksChanged { item }] => item,
        _ => panic!("not one touch of the marks: {change:?}"),
    };
    fixture.inotify_bridge.list_queued().into_iter().map(touched).collect()
}

#[test]
fn each_item_is_a_change_of_its_own_and_the_root_is_left_out() {
    let fixture = ItemFixture::new();
    let [a, b] = [7, 8].map(LocalItemId::new);
    fixture.emblem_announcer.announce_items([b, LocalItemId::ROOT, a]);
    fixture.emblem_announcer.announce_items([]);
    assert_eq!(list_touched(&fixture), [b, a]);
}

/// Each writer is any writer of the rows: nobody but the store tells the announcer.
#[test]
fn what_the_rows_say_of_an_emblem_is_announced_whoever_wrote_it() {
    let fixture = ItemFixture::new();
    let docs = fixture.show_cloud_directory("docs").local_item_id;
    let file = fixture.show_cloud_file("docs/a.txt", b"a").local_item_id;
    let top = fixture.show_cloud_file("top.txt", b"top").local_item_id;
    fixture.land_copy(file, b"a");
    fixture.land_copy(top, b"top");
    fixture.emblem_announcer.watch(&fixture.store).unwrap();

    fixture.write_rows(move |store| store.item_store().set_item_pins(&[docs, top], true));
    assert_eq!(list_touched(&fixture), [LocalItemId::ROOT], "two pins set together: one touch, which renews all that is shown");
    fixture.write_rows(|store| store.item_store().set_item_pins(&[LocalItemId::ROOT], false));
    assert_eq!(list_touched(&fixture)[1..], [LocalItemId::ROOT], "Unpin All");
    fixture.change_file_here(top, b"changed");
    fixture.change_file_here(file, b"changed");
    let touched = list_touched(&fixture)[2..].to_vec();
    assert!([top, docs, file].iter().all(|item| touched.contains(item)), "each saved file, at the top too, and the directory above: {touched:?}");
    assert!(!touched.contains(&LocalItemId::ROOT), "{touched:?}");
}

#[test]
fn nothing_is_announced_once_a_take_down_was_asked() {
    let fixture = ItemFixture::new();
    let file = fixture.show_cloud_file("a.txt", b"a").local_item_id;
    fixture.emblem_announcer.watch(&fixture.store).unwrap();
    let take_down = Arc::clone(&fixture.mount_take_down);
    fixture.run_on_write_operation_thread(move || take_down.ask(TakeDownCause::UndoFailed { path: "the test asks".into() }));
    fixture.emblem_announcer.announce_items([file]);
    fixture.write_rows(move |store| store.item_store().set_item_pins(&[file], true));
    assert_eq!(list_touched(&fixture), []);
}
