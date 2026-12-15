use super::*;

#[test]
fn a_cursor_is_read_back_as_it_was_written_and_another_is_none() {
    for cursor in [
        FeedCursor::Walk { start: "123".into(), after: None, page: 0 },
        FeedCursor::Walk { start: "123".into(), after: Some("1AbC-_x".into()), page: 4 },
        FeedCursor::Changes { token: "456".into() },
    ] {
        assert_eq!(FeedCursor::read(&cursor.write()), Some(cursor.clone()), "{}", cursor.write());
    }
    assert_eq!(FeedCursor::read("https://graph.microsoft.com/v1.0/me/drive/root/delta?token=x"), None, "OneDrive's");
    assert_eq!(FeedCursor::read("walk:x:1:"), None);
    assert_eq!(FeedCursor::read("changes:"), None);
}

#[test]
fn the_folders_of_my_drive_are_those_whose_parents_reach_the_root() {
    let folder = |id: &str, parent: Option<&str>| (id.to_owned(), parent.map(str::to_owned));
    let parents = [folder("c", Some("b")), folder("b", Some("R")), folder("s", None), folder("t", Some("s")), folder("u", Some("unseen")), folder("a", Some("R"))];
    assert_eq!(my_drive_folders("R", &parents), ["R", "a", "b", "c"]);
}

#[test]
fn the_batches_go_in_the_order_of_the_ids_after_the_last_finished() {
    let folders: Vec<String> = (0..FOLDERS_PER_QUERY + 3).map(|n| format!("f{n:03}")).collect();
    let memory = WalkMemory { folders: folders.clone(), ..WalkMemory::default() };
    assert_eq!(memory.batch_after(None), &folders[..FOLDERS_PER_QUERY]);
    assert_eq!(memory.batch_after(Some(&folders[FOLDERS_PER_QUERY - 1])), &folders[FOLDERS_PER_QUERY..]);
    assert!(memory.batch_after(folders.last().map(String::as_str)).is_empty());
    assert_eq!(files_of_query(&folders[..2]), "('f000' in parents or 'f001' in parents) and trashed = false and mimeType != 'application/vnd.google-apps.folder'");
}
