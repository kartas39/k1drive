use super::*;
use k1drive_dbus::rows::NotInFolder;
use k1drive_text::skipped::text;

#[test]
fn an_item_not_here_says_only_why() {
    let item = NotInFolder { path: "/d/x".into(), reason: "shared".into(), waits: String::new(), here: String::new() };
    assert_eq!(why(&item, DriveKind::OneDrive), text("shared", DriveKind::OneDrive));
}

#[test]
fn an_item_still_here_says_where_it_is() {
    let item = NotInFolder {
        path: "/d/x".into(),
        reason: "reserved-name".into(),
        waits: "uploads:2".into(),
        here: "/home/u/OneDrive/x".into(),
    };
    let why = why(&item, DriveKind::OneDrive);
    assert!(why.starts_with(&text("reserved-name", DriveKind::OneDrive)));
    assert!(why.ends_with(" It is at /home/u/OneDrive/x."));
}
