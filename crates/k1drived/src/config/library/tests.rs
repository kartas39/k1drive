use super::*;
use crate::config::{AccountConfig, Mode};

fn id(text: &str) -> AccountId {
    AccountId::new(text)
}

fn library(at: &str, drive: &str, name: &str) -> LibraryConfig {
    LibraryConfig::new(id(at), DriveId::new(drive).unwrap(), name.into(), "Marketing".into(), "https://h/sites/mkt/d".into())
}

fn root(path: &str, root_id: &str) -> Option<RootConfig> {
    Some(RootConfig { path: path.into(), id: root_id.into(), source: "onedrive".into(), baloo_excluded: false })
}

/// Two accounts, the first with two libraries, the second with one.
fn config() -> Config {
    let mut work = AccountConfig::new(id("aaaaaaaaaaaa"), "Work");
    work.mode = Mode::ReadWrite;
    work.drive_id = DriveId::new("D1");
    work.root = root("/h/Work", "r1");
    work.drives = vec![library("bbbbbbbbbbbb", "b!L1", "Documents"), library("cccccccccccc", "b!L2", "Plans")];
    let mut other = AccountConfig::new(id("dddddddddddd"), "Other");
    other.drives = vec![library("eeeeeeeeeeee", "b!L3", "Documents")];
    Config { accounts: vec![work, other], ..Config::default() }
}

#[test]
fn a_folder_is_found_by_its_id_whether_an_accounts_or_a_librarys() {
    let config = config();
    let work = config.folder(&id("aaaaaaaaaaaa")).unwrap();
    assert_eq!((work.label.as_str(), work.root), ("Work", root("/h/Work", "r1")));
    let plans = config.folder(&id("cccccccccccc")).unwrap();
    assert_eq!((plans.label.as_str(), plans.drive_id), ("Marketing - Plans", DriveId::new("b!L2")));
    assert!(config.folder(&id("ffffffffffff")).is_none());
    assert_eq!(config.folder_ids().count(), 5);
    assert_eq!(config.find_label_with_drive(&DriveId::new("b!L3").unwrap()).as_deref(), Some("Marketing - Documents"));
    assert_eq!(config.find_label_with_drive(&DriveId::new("D1").unwrap()).as_deref(), Some("Work"));
}

#[test]
fn a_change_of_a_librarys_folder_changes_that_library_alone() {
    let (before, mut config) = (config(), config());
    let changed = config.update_folder(&id("cccccccccccc"), |folder| {
        folder.root = root("/h/Plans", "r2");
        folder.thumbnails = Some(false);
        folder.label = "not written".into();
    });
    assert_eq!(changed, Some(()));
    let plans = config.library(&id("cccccccccccc")).unwrap();
    assert_eq!((plans.root.clone(), plans.thumbnails, plans.name.as_str()), (root("/h/Plans", "r2"), Some(false), "Plans"));
    config.accounts[0].drives[1] = before.accounts[0].drives[1].clone();
    assert_eq!(config, before);
    assert_eq!(config.update_folder(&id("ffffffffffff"), |_| ()), None);
}

#[test]
fn libraries_are_written_and_read_again_as_they_were() {
    let mut config = config();
    config.update_folder(&id("bbbbbbbbbbbb"), |folder| folder.root = root("/h/Marketing", "r2"));
    let text = toml::to_string_pretty(&config).unwrap();
    assert!(text.contains("[[accounts.drives]]") && text.contains("[accounts.drives.root]"), "{text}");
    assert_eq!(toml::from_str::<Config>(&text).unwrap(), config);
}

/// An account without libraries is written as before there were any.
#[test]
fn a_file_with_no_libraries_is_written_without_them() {
    let config = Config { accounts: vec![AccountConfig::new(id("aaaaaaaaaaaa"), "Work")], ..Config::default() };
    assert!(!toml::to_string_pretty(&config).unwrap().contains("drives"));
}

#[test]
fn a_library_that_repeats_what_another_folder_has_is_held() {
    let hold = |change: fn(&mut Config)| {
        let mut config = config();
        change(&mut config);
        config.library_hold(0, 1)
    };
    let first = || "Marketing - Documents".to_owned();
    assert_eq!(hold(|_| ()), None);
    assert_eq!(hold(|c| c.accounts[0].drives[1].id = id("x")), Some(AccountHold::BadId { id: id("x") }));
    assert_eq!(hold(|c| c.accounts[0].drives[1].drive_id = None), Some(AccountHold::NoDrive));
    assert_eq!(hold(|c| c.accounts[0].drives[1].id = id("bbbbbbbbbbbb")), Some(AccountHold::SameId { other: first() }));
    // A later account comes first too: an account is never held for a library.
    assert_eq!(hold(|c| c.accounts[0].drives[1].id = id("dddddddddddd")), Some(AccountHold::SameId { other: "Other".into() }));
    assert_eq!(hold(|c| c.accounts[0].drives[1].drive_id = DriveId::new("b!L1")), Some(AccountHold::SameLibrary { other: first() }));
    assert_eq!(hold(|c| c.accounts[0].drives[1].root = root("/h/Plans", "r1")), Some(AccountHold::SameRoot { other: "Work".into() }));
    assert!(matches!(hold(|c| c.accounts[0].drives[1].root = root("/h/Work/Plans", "r3")), Some(AccountHold::NestedFolder { .. })));
    // The later library is the one held, not the earlier.
    let mut config = config();
    config.accounts[0].drives[1].drive_id = DriveId::new("b!L1");
    assert_eq!(config.library_hold(0, 0), None);
}
