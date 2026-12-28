use super::*;
use crate::sync_plan::tests::{id, reference, synced_directory, ROOT};

const SHARED: CloudFileSystemId = CloudFileSystemId::new(2);

/// The folder `folder`, shown at the row `shown_at`, as the file system `number`.
fn file_system(number: i64, folder: &str, shown_at: i64, inside: Option<i64>) -> CloudFileSystem {
    CloudFileSystem { id: CloudFileSystemId::new(number), folder: reference(folder), shown_at: id(shown_at), drive_kind: None, library_rule: None, is_drive_root: number == 1, inside: inside.map(CloudFileSystemId::new) }
}

/// The account's own file system, and the folder `T` shown at the row 3.
fn one_shared_folder() -> CloudFileSystems {
    CloudFileSystems::new(vec![file_system(1, "root", 1, None), file_system(2, "T", 3, None)])
}

#[test]
fn what_is_in_a_directory_is_of_the_file_system_shown_at_it_else_of_the_directorys_own() {
    let file_systems = one_shared_folder();
    assert_eq!(file_systems.find_inside(&crate::sync_plan::tests::root()), CloudFileSystemId::OWN);
    assert_eq!(file_systems.find_inside(&synced_directory(2, ROOT, "d")), CloudFileSystemId::OWN);
    let shortcut = synced_directory(3, ROOT, "s");
    assert_eq!(shortcut.cloud_file_system, CloudFileSystemId::OWN, "its name and place are the account's");
    assert_eq!(file_systems.find_inside(&shortcut), SHARED);
    let mut below = synced_directory(4, id(3), "t");
    below.cloud_file_system = SHARED;
    assert_eq!(file_systems.find_inside(&below), SHARED, "at any depth, by the row alone");
}

#[test]
fn what_is_sent_into_a_shortcuts_directory_goes_into_the_shared_folder() {
    let file_systems = one_shared_folder();
    assert_eq!(file_systems.find_contents_binding(&synced_directory(3, ROOT, "s")), Some(&reference("T")));
    assert_eq!(file_systems.find_contents_binding(&synced_directory(2, ROOT, "d")), Some(&reference("I2")));
    assert_eq!(file_systems.find_contents_binding(&crate::sync_plan::tests::made_directory(5, ROOT, "new")), None, "the cloud does not have it");
}

#[test]
fn the_root_of_a_drive_is_the_folders_own_or_the_directory_a_whole_drive_is_shown_at() {
    let library = CloudFileSystem { is_drive_root: true, ..file_system(3, "L", 4, None) };
    let file_systems = CloudFileSystems::new(vec![file_system(1, "root", 1, None), file_system(2, "T", 3, None), library]);
    let place = |directory: i64, file_system: i64| file_systems.find_drive_place(id(directory), CloudFileSystemId::new(file_system));
    assert_eq!(place(1, 1), (CloudFileSystemId::OWN, true));
    assert_eq!(place(2, 1), (CloudFileSystemId::OWN, false));
    assert_eq!(place(3, 1), (SHARED, false), "a folder in a drive is not its root");
    assert_eq!(place(4, 3), (CloudFileSystemId::new(3), true));
    assert_eq!(place(9, 3), (CloudFileSystemId::new(3), false), "a directory in the library");
}

#[test]
fn what_is_in_the_own_drive_is_the_accounts_and_in_another_the_owners() {
    let mut owners = file_system(3, "T", 4, None);
    owners.folder.drive_id = crate::DriveId::new("d2").unwrap();
    let file_systems = CloudFileSystems::new(vec![file_system(1, "root", 1, None), file_system(2, "S", 3, None), owners]);
    let is_own = |number: i64| file_systems.is_in_own_drive(CloudFileSystemId::new(number));
    assert_eq!([is_own(1), is_own(2), is_own(3), is_own(9)], [true, true, false, false]);
    assert!(CloudFileSystems::default().is_in_own_drive(CloudFileSystemId::OWN), "before its drive is known");
}

#[test]
fn a_folder_is_inside_another_through_any_between_them() {
    let file_systems = CloudFileSystems::new(vec![file_system(1, "root", 1, None), file_system(2, "A", 2, None), file_system(3, "B", 3, Some(2)), file_system(4, "C", 4, Some(3)), file_system(5, "D", 5, None)]);
    let is_inside = |inner: i64, outer: i64| file_systems.is_inside(CloudFileSystemId::new(inner), CloudFileSystemId::new(outer));
    assert!(is_inside(3, 2) && is_inside(4, 3) && is_inside(4, 2));
    assert!(!is_inside(2, 3) && !is_inside(2, 2) && !is_inside(5, 2) && !is_inside(9, 2));
    // Two folders, each said to be in the other while a listing is under way: the way up ends.
    let circle = CloudFileSystems::new(vec![file_system(2, "A", 2, Some(3)), file_system(3, "B", 3, Some(2))]);
    assert!(!circle.is_inside(CloudFileSystemId::new(2), CloudFileSystemId::new(7)));
}
