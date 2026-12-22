use k1drive_dbus::RefusalValues;

use super::*;

fn site(id: &str) -> SharePointSite {
    SharePointSite { id: id.to_owned(), name: format!("Site {id}"), web_url: format!("https://contoso.sharepoint.com/sites/{id}") }
}

fn library(name: &str) -> SharePointLibrary {
    SharePointLibrary { name: name.to_owned(), web_url: format!("https://contoso.sharepoint.com/sites/a/{name}") }
}

fn refusal(name: &str) -> CallError {
    CallError { name: format!("io.github.kartas39.K1Drive.Error.{name}"), message: "no".to_owned(), values: RefusalValues::default() }
}

#[test]
fn a_finding_lists_the_sites_followed_then_those_a_search_finds() {
    let mut finder = LibraryFinder::default();
    assert_eq!(finder.start(), AccountCall::FindSites { number: 1, text: None });
    assert!(finder.finding);
    finder.sites_found(1, Ok((vec![site("a")], true)));
    assert!(!finder.finding);
    assert_eq!(finder.sites.len(), 1);
    assert!(finder.more);
    assert_eq!(finder.search("  team "), AccountCall::FindSites { number: 2, text: Some("team".to_owned()) });
    assert_eq!(finder.searched, "team");
    assert_eq!(finder.search(" "), AccountCall::FindSites { number: 3, text: None });
}

#[test]
fn an_answer_to_an_older_finding_or_after_the_close_is_dropped() {
    let mut finder = LibraryFinder::default();
    finder.start();
    finder.search("b");
    finder.sites_found(1, Ok((vec![site("a")], false)));
    assert!(finder.sites.is_empty());
    assert!(finder.finding);
    finder.close();
    finder.sites_found(2, Ok((vec![site("b")], false)));
    assert!(finder.sites.is_empty());
    assert_eq!(finder.start(), AccountCall::FindSites { number: 4, text: None });
}

#[test]
fn a_finding_that_fails_says_why_and_lists_nothing() {
    let mut finder = LibraryFinder::default();
    finder.start();
    finder.sites_found(1, Ok((vec![site("a")], false)));
    finder.search("x");
    finder.sites_found(2, Err("no network".to_owned()));
    assert!(finder.sites.is_empty());
    assert_eq!(finder.find_error, "no network");
}

#[test]
fn a_site_opened_reads_its_libraries_once_and_again_after_they_failed() {
    let mut finder = LibraryFinder::default();
    finder.start();
    finder.sites_found(1, Ok((vec![site("a")], false)));
    assert_eq!(finder.toggle_site("a"), Some(AccountCall::SiteLibraries("a".to_owned())));
    finder.site_libraries_found("a", Err("no".to_owned()));
    assert_eq!(finder.toggle_site("a"), None);
    assert_eq!(finder.toggle_site("a"), Some(AccountCall::SiteLibraries("a".to_owned())));
    finder.site_libraries_found("a", Ok(vec![library("Documents")]));
    assert_eq!(finder.toggle_site("a"), None);
    assert_eq!(finder.toggle_site("a"), None);
    assert!(finder.sites[0].open);
    assert_eq!(finder.toggle_site("missing"), None);
}

#[test]
fn add_needs_a_library_and_a_full_folder_and_sends_it_with_the_home_written_out() {
    let mut finder = LibraryFinder::default();
    assert_eq!(finder.add("~/Docs", "/home/u"), None);
    finder.choose(" https://contoso.sharepoint.com/sites/a/Documents ");
    assert!(!finder.can_add(" "));
    assert_eq!(finder.add("Docs", "/home/u"), None);
    assert_eq!(finder.add_error, "Type the folder's full path, from / or ~.");
    let call = finder.add("~/Docs", "/home/u");
    assert_eq!(
        call,
        Some(AccountCall::AddLibrary { address: "https://contoso.sharepoint.com/sites/a/Documents".to_owned(), folder: "/home/u/Docs".to_owned() })
    );
    assert!(finder.add_error.is_empty());
    assert!(finder.adding);
    assert_eq!(finder.add("~/Docs", "/home/u"), None);
}

#[test]
fn the_adding_answered_gives_the_library_or_says_why_not() {
    let mut finder = LibraryFinder::default();
    finder.choose("https://contoso.sharepoint.com/sites/a/Documents");
    finder.add("/home/u/Docs", "/home/u");
    finder.added(Err(refusal("NotEmpty")));
    assert!(!finder.adding);
    assert_eq!(finder.add_error, "/home/u/Docs is not empty. Hidden files count too.");
    finder.add("/home/u/Docs", "/home/u");
    let path = OwnedObjectPath::try_from("/io/github/kartas39/K1Drive/Accounts/a/Libraries/b").unwrap();
    finder.added(Ok(path.clone()));
    assert_eq!(finder.added, Some(path));
}

#[test]
fn an_address_in_no_library_is_said_as_such() {
    let text = add_refusal_text(&CallError { name: "org.freedesktop.DBus.Error.InvalidArgs".to_owned(), ..refusal("x") }, "/d", "/home/u");
    assert!(text.starts_with("That address is not in a library"));
}
