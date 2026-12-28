use super::*;

#[test]
fn what_is_found_is_shown_with_the_addresses_to_add() {
    let site = |libraries| SiteRow { name: "Marketing".into(), web_url: "https://c/sites/M".into(), libraries };
    let found = library_find_text(&[site(Ok(vec![("Documents".into(), "https://c/sites/M/Docs".into())]))], false, None, "k1drivectl", " --another-account");
    assert_eq!(
        found,
        "Marketing  https://c/sites/M\n  Documents\n    https://c/sites/M/Docs\n\nAdd a library with `k1drivectl library add '<ADDRESS>' <FOLDER> --mode read-only --another-account`, or --mode read-write to change its files.\n"
    );
    let failed = library_find_text(&[site(Err("no answer".into())), site(Ok(Vec::new()))], true, Some("m"), "k1drivectl", "");
    assert!(failed.contains("cannot be listed: no answer") && failed.contains("(no document library)") && failed.contains("more sites"), "{failed}");
    assert!(library_find_text(&[], false, Some("xyz"), "k1drivectl", "").contains("\"xyz\""));
    assert!(library_find_text(&[], false, None, "k1drivectl", "").contains("follows no SharePoint site"));
}

#[test]
fn adding_says_that_the_library_is_an_account_and_whether_it_can_be_changed() {
    let added_with = |is_read_write, library_read_only| library_added_text("Marketing - Documents", "/home/u/Marketing", is_read_write, library_read_only, "k1drivectl --account 'Marketing - Documents'");
    let added = |is_read_write| added_with(is_read_write, "");
    let read_only = added(false);
    assert!(read_only.starts_with("Added the library Marketing - Documents, as an account of its own. Its files show up in /home/u/Marketing. "), "{read_only}");
    assert!(read_only.contains("`k1drivectl --account 'Marketing - Documents' account mode read-write`"), "{read_only}");
    assert!(added(true).contains("What you change there is uploaded") && !added(true).contains("read-only"));
    // Two-way sync was chosen: never told to choose it.
    let not_checked = added_with(false, "not-checked");
    assert!(not_checked.contains("Two-way sync is on.") && !not_checked.contains("account mode"), "{not_checked}");
    let checked_out = added_with(false, "check-out");
    assert!(checked_out.contains("This library is read-only here") && !checked_out.contains("account mode"), "{checked_out}");
}

#[test]
fn a_sign_in_for_a_library_that_did_not_go_through_says_why() {
    use k1drive_dbus::sign_in::{CANCELLED, FAILED, READY};
    assert_eq!(library_sign_in_ended(READY, "ann@contoso.com"), Ok(()));
    assert_eq!(library_sign_in_ended(FAILED, "Need admin approval"), Err("Need admin approval".to_owned()));
    assert!(library_sign_in_ended(CANCELLED, "").unwrap_err().contains("another sign-in replaced this one"));
}
