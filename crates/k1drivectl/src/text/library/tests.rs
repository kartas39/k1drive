use super::*;

fn row(id: &str, site: &str, name: &str) -> LibraryRow {
    LibraryRow {
        id: id.into(),
        site: site.into(),
        name: name.into(),
        web_url: format!("https://contoso.sharepoint.com/sites/{site}/{name}"),
        folder: format!("/home/u/{site}"),
        state: "ready".into(),
        trouble: String::new(),
        reason: Some(Reason::UpToDate),
    }
}

#[test]
fn the_list_shows_each_librarys_folder_and_trouble_and_when_they_wait_for_the_consent() {
    assert_eq!(library_list_text(&[], "k1drivectl"), "No SharePoint libraries. `k1drivectl library find` lists those you can add.\n");
    let mut rows = [row("3f9a1c0e5b7d", "Marketing", "Documents"), row("8c21d07a44e1", "", "Plans")];
    rows[0].trouble = "SharePoint does not answer".into();
    rows[1].folder.clear();
    let shown = library_list_text(&rows, "k1drivectl");
    assert!(shown.starts_with("3f9a1c0e5b7d  Marketing - Documents\n  Folder:  /home/u/Marketing (ready)\n"), "{shown}");
    assert!(shown.contains("  Trouble: SharePoint does not answer\n8c21d07a44e1  Plans\n  Folder:  (no folder)\n"), "{shown}");
    assert!(!shown.contains("may not reach"), "{shown}");
    rows[1].reason = Some(Reason::ConsentMissing);
    let waiting = library_list_text(&rows, "k1drivectl --account Work");
    assert!(waiting.contains("their folders wait") && waiting.contains("`k1drivectl --account Work account consent` allows it"), "{waiting}");
    rows[1].reason = Some(Reason::SignedOut);
    let signed_out = library_list_text(&rows, "k1drivectl --account Work");
    assert!(signed_out.contains("`k1drivectl --account Work login`") && !signed_out.contains("account consent"), "{signed_out}");
}

#[test]
fn what_is_found_is_shown_with_the_addresses_to_add() {
    let site = |libraries| SiteRow { name: "Marketing".into(), web_url: "https://c/sites/M".into(), libraries };
    let found = library_find_text(&[site(Ok(vec![("Documents".into(), "https://c/sites/M/Docs".into())]))], false, None, "k1drivectl");
    assert_eq!(
        found,
        "Marketing  https://c/sites/M\n  Documents\n    https://c/sites/M/Docs\n\nAdd a library with `k1drivectl library add '<ADDRESS>' <FOLDER>`.\n"
    );
    let failed = library_find_text(&[site(Err("no answer".into())), site(Ok(Vec::new()))], true, Some("m"), "k1drivectl");
    assert!(failed.contains("cannot be listed: no answer") && failed.contains("(no document library)") && failed.contains("more sites"), "{failed}");
    assert!(library_find_text(&[], false, Some("xyz"), "k1drivectl").contains("\"xyz\""));
    assert!(library_find_text(&[], false, None, "k1drivectl").contains("follows no SharePoint site"));
}

/// A name several libraries have is refused, never guessed between.
#[test]
fn a_library_is_named_by_its_id_name_folder_or_address() {
    let rows = [row("3f9a1c0e5b7d", "Marketing", "Documents"), row("8c21d07a44e1", "Sales", "Documents")];
    for named in ["3f9a1c0e5b7d", "marketing - documents", "/home/u/Marketing", "/home/u/Marketing/", "https://contoso.sharepoint.com/sites/Marketing/Documents"] {
        assert_eq!(choose_library(&rows, named, "k1drivectl").unwrap().id, "3f9a1c0e5b7d", "{named}");
    }
    let several = choose_library(&rows, "Documents", "k1drivectl").unwrap_err();
    assert!(several.contains("Marketing - Documents (3f9a1c0e5b7d), Sales - Documents (8c21d07a44e1)"), "{several}");
    assert!(choose_library(&rows, "Plans", "k1drivectl").unwrap_err().contains("library list"));
}

#[test]
fn adding_and_removing_say_what_became_of_the_folder() {
    let added = library_added_text(&row("a", "Marketing", "Documents"), false, "k1drivectl");
    assert!(added.contains("/home/u/Marketing") && added.contains("not changed") && added.contains("`k1drivectl account mode read-write`"), "{added}");
    let added = library_added_text(&row("a", "Marketing", "Documents"), true, "k1drivectl");
    assert!(added.contains("What you change there is uploaded") && !added.contains("read-only"), "{added}");
    let removed = library_removed_text(&row("a", "Marketing", "Documents"));
    assert!(removed.contains("Kept: the folder /home/u/Marketing") && removed.contains("Nothing was changed in SharePoint"), "{removed}");
    assert!(library_removed_text(&LibraryRow { folder: String::new(), ..row("a", "", "Plans") }).contains("It had no folder."));
}

#[test]
fn the_consent_is_asked_for_first_by_its_own_command() {
    assert_eq!(
        consent_first_text("Work", "k1drivectl --account Work"),
        "K1Drive may not look for the SharePoint libraries of Work yet: allow it with `k1drivectl --account Work account consent --libraries` first"
    );
}

#[test]
fn a_removal_says_what_the_librarys_folder_is_left_as_and_an_accounts_says_its_libraries_go_too() {
    let mut library = row("3f9a1c0e5b7d", "Marketing", "Documents");
    let said = remove_library_question_text(&library);
    assert!(said.starts_with("K1Drive stops syncing /home/u/Marketing, the library Marketing - Documents."), "{said}");
    assert!(said.ends_with("the rest are only in SharePoint. Nothing in SharePoint is deleted."), "{said}");
    library.folder.clear();
    assert_eq!(remove_library_question_text(&library), "K1Drive forgets the library Marketing - Documents on this computer. Nothing in SharePoint is deleted.");
    assert_eq!(libraries_removed_too_text(0), "");
    assert_eq!(libraries_removed_too_text(1), " Its SharePoint library is removed too; its folder stays as it is.");
    assert_eq!(libraries_removed_too_text(2), " Its 2 SharePoint libraries are removed too; their folders stay as they are.");
}
