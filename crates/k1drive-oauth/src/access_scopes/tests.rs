use super::*;

fn never(_: &str) -> bool {
    false
}

fn always(_: &str) -> bool {
    true
}

fn granted_by_word(granted: &str, read_write: bool) -> bool {
    granted == if read_write { "all-rw" } else { "all-ro" }
}

/// A service with the consent to reach all files, and one without it.
static WITH: AccessScopes = AccessScopes {
    read_only: "ro",
    read_write: "rw",
    grants_writes: never,
    grants_reads: always,
    is_read_only: never,
    all_files: Some(ConsentScopes { read_only: "all-ro", read_write: "all-rw", is_granted: granted_by_word }),
};
static WITHOUT: AccessScopes =
    AccessScopes { read_only: "ro", read_write: "rw", grants_writes: never, grants_reads: always, is_read_only: never, all_files: None };

#[test]
fn a_refresh_asks_a_wider_scope_only_where_the_grant_has_it() {
    let asked = |scopes: &AccessScopes| {
        [false, true].map(|given| [false, true].map(|read_write| scopes.for_grant(read_write, given, "")))
    };
    assert_eq!(asked(&WITH), [["ro", "rw"], ["all-ro", "all-rw"]]);
    assert_eq!(asked(&WITHOUT), [["ro", "rw"]; 2], "a service that needs no consent asks its mode's scope");
    assert_eq!((WITH.for_mode(false), WITH.for_mode(true)), ("ro", "rw"), "a sign-in asks its mode's scope");
}

/// A consent goes before the mode does, and nothing is narrower than reading.
#[test]
fn a_scope_no_longer_allowed_gives_way_to_the_next_narrower_one() {
    let chain = |scopes: &AccessScopes, from: &'static str| {
        std::iter::successors(Some(from), |asked| scopes.narrower(asked)).collect::<Vec<_>>()
    };
    assert_eq!(chain(&WITH, "all-rw"), ["all-rw", "rw", "ro"]);
    assert_eq!(chain(&WITH, "all-ro"), ["all-ro", "ro"]);
    assert_eq!(chain(&WITHOUT, "rw"), ["rw", "ro"]);
}

/// A service whose permission to change files does not stand for the one to read them.
#[test]
fn a_read_only_account_granted_only_to_change_files_asks_for_that() {
    let apart = AccessScopes { grants_writes: |granted| granted.contains("rw"), grants_reads: |granted| granted.contains("ro"), read_only: "ro", read_write: "rw", is_read_only: never, all_files: None };
    for (granted, asked) in [("rw", "rw"), ("ro rw", "ro"), ("ro", "ro"), ("", "ro")] {
        assert_eq!(apart.for_grant(false, false, granted), asked, "{granted:?}");
        assert_eq!(apart.for_grant(true, false, granted), "rw");
    }
}

/// The same of the consent to reach all files: the one to read them would be refused.
#[test]
fn a_read_only_account_granted_only_to_change_all_files_asks_for_that() {
    assert_eq!((WITH.for_grant(false, true, "all-rw"), WITH.for_grant(false, true, "all-ro")), ("all-rw", "all-ro"));
    assert_eq!(WITH.for_grant(true, true, "all-rw"), "all-rw");
}
