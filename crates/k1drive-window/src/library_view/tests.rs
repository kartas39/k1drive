use k1drive_dbus::rows::{SharePointLibrary, SharePointSite};

use super::*;

#[test]
fn a_site_opened_lists_its_libraries_under_it_and_the_one_chosen() {
    let (mut finder, _) = LibraryFinder::start(1);
    assert!(add_library(Some(&finder)).finding && !add_library(None).finding);
    let site = |id: &str| SharePointSite { id: id.into(), name: format!("Site {id}"), web_url: format!("https://x/sites/{id}") };
    finder.sites_found(1, Ok((vec![site("a"), site("b")], false)));
    finder.toggle_site("a");
    assert_eq!(choices(Some(&finder)).iter().map(|row| row.kind.to_string()).collect::<Vec<_>>(), ["site", "loading", "site"]);
    finder.site_libraries_found("a", Ok(vec![SharePointLibrary { name: "Documents".into(), web_url: "https://x/sites/a/Documents".into() }]));
    finder.choose("https://x/sites/a/Documents");
    let rows = choices(Some(&finder));
    assert_eq!(rows[1].kind, "library");
    assert!(rows[1].chosen);
    assert!(rows[0].open);
    finder.toggle_site("b");
    finder.site_libraries_found("b", Ok(Vec::new()));
    assert_eq!(choices(Some(&finder))[3].name, "This site has no document library.");
}
