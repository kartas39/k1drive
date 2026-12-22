use std::sync::Arc;

use k1drive_tree::LocalItemId;

use crate::mount::item_fixture::ItemFixture;

/// The directories above a file in `b`, 3, in `a`, 2, in the root.
fn directories_above() -> Vec<LocalItemId> {
    [3, 2, 1].map(LocalItemId::new).into()
}

fn announced_items(fixture: &ItemFixture) -> Vec<Vec<LocalItemId>> {
    fixture.inotify_bridge.list_queued().iter().map(|change| change.iter().map(|announcement| announcement.item()).collect()).collect()
}

#[test]
fn a_directory_has_a_download_below_while_one_of_its_downloads_is_held() {
    let fixture = ItemFixture::new();
    let directories = Arc::clone(&fixture.directories_with_downloads);
    let first = directories.begin(directories_above());
    let second = directories.begin(vec![LocalItemId::new(2), LocalItemId::ROOT]);
    assert!([3, 2, 1].iter().all(|id| directories.is_downloading_below(LocalItemId::new(*id))));
    assert!(!directories.is_downloading_below(LocalItemId::new(4)));

    drop(first);
    assert_eq!([3, 2, 1].map(|id| directories.is_downloading_below(LocalItemId::new(id))), [false, true, true], "the other download still runs below a and the root");
    drop(second);
    assert!(![3, 2, 1].iter().any(|id| directories.is_downloading_below(LocalItemId::new(*id))));
}

#[test]
fn only_the_directories_whose_count_turned_to_or_from_0_are_announced() {
    let fixture = ItemFixture::new();
    let directories = Arc::clone(&fixture.directories_with_downloads);
    let (b, a) = (LocalItemId::new(3), LocalItemId::new(2));

    let first = directories.begin(directories_above());
    assert_eq!(announced_items(&fixture), [vec![b], vec![a]], "each on its own; the root has no emblem");
    let second = directories.begin(directories_above());
    drop(first);
    assert_eq!(announced_items(&fixture).len(), 2, "neither count turned");
    drop(second);
    assert_eq!(announced_items(&fixture), [vec![b], vec![a], vec![b], vec![a]]);
}
