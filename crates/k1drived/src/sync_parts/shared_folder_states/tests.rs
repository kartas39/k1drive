use k1drive_cloud::LibraryRuleUnread;
use k1drive_tree::{CloudFileSystem, CloudItemId, CloudItemReference, DriveId, LocalItemId};

use super::*;

const NOW: i64 = 10_000;

fn read(access: ItemAccess) -> KnownSharedFolder {
    KnownSharedFolder { access: Some(AccessReading { access, owner: None, read_at: NOW }), ..KnownSharedFolder::default() }
}

/// The shared folders the rows have, each with the kind of its drive and the rule they keep.
fn rows(shared: &[(CloudFileSystemId, DriveKind, Option<LibraryReadOnly>)]) -> CloudFileSystems {
    let row = |(number, &(id, kind, library_rule)): (i64, &(CloudFileSystemId, DriveKind, Option<LibraryReadOnly>))| CloudFileSystem {
        id,
        folder: CloudItemReference { drive_id: DriveId::new("d2").unwrap(), item_id: CloudItemId::new(format!("F{number}")) },
        shown_at: LocalItemId::new(100 + number),
        drive_kind: Some(kind),
        is_drive_root: false,
        library_rule,
        inside: None,
    };
    CloudFileSystems::new((0..).zip(shared).map(row).collect())
}

fn library(library_rule: Option<LibraryReadOnly>) -> KnownSharedFolder {
    KnownSharedFolder { is_library: true, library_rule, ..KnownSharedFolder::default() }
}

fn is_writable(state: &KnownSharedFolder) -> bool {
    is_shared_folder_writable(state, AllFilesConsent::Given)
}

fn troubled(trouble: SharedFolderTrouble) -> KnownSharedFolder {
    KnownSharedFolder { trouble: Some(trouble), ..read(ItemAccess::Read) }
}

#[test]
fn a_refused_read_of_a_shared_folder_is_its_trouble_and_any_other_failure_none() {
    let table = [
        (CloudError::Forbidden, Some(SharedFolderTrouble::FolderRefused)),
        (CloudError::NotFound, Some(SharedFolderTrouble::FolderRefused)),
        (CloudError::Unsupported, Some(SharedFolderTrouble::ChangesNotListed)),
        (CloudError::Transient("no network".into()), None),
        (CloudError::Failed("400".into()), None),
        (CloudError::SignedOut, None),
        (CloudError::ChangeFeedExpired, None),
    ];
    for (error, trouble) in table {
        assert_eq!(decide_shared_folder_trouble(&error), trouble, "{error:?}");
    }
}

#[test]
fn a_trouble_holds_before_the_access() {
    let given = AllFilesConsent::Given;
    assert_eq!(decide_shared_folder_hold(&troubled(SharedFolderTrouble::FolderRefused), given), Some(SharedFolderHold::Unreachable));
    assert_eq!(decide_shared_folder_hold(&troubled(SharedFolderTrouble::ChangesNotListed), given), Some(SharedFolderHold::ChangesNotListed));
    assert_eq!(decide_shared_folder_hold(&read(ItemAccess::Read), given), Some(SharedFolderHold::ReadOnly));
    assert_eq!(decide_shared_folder_hold(&read(ItemAccess::Write), given), None);
    assert_eq!(decide_shared_folder_hold(&read(ItemAccess::Unknown), given), None);
    assert_eq!(decide_shared_folder_hold(&KnownSharedFolder::default(), given), None);
}

#[test]
fn a_refused_folder_is_not_granted_while_the_account_has_not_given_its_consent() {
    let refused = troubled(SharedFolderTrouble::FolderRefused);
    let table = [
        (AllFilesConsent::NotGiven, SharedFolderHold::NotGranted),
        (AllFilesConsent::Given, SharedFolderHold::Unreachable),
        (AllFilesConsent::NotNeeded, SharedFolderHold::Unreachable),
        (AllFilesConsent::NotKnown, SharedFolderHold::Unreachable),
    ];
    for (consent, hold) in table {
        assert_eq!(decide_shared_folder_hold(&refused, consent), Some(hold), "{consent:?}");
    }
}

#[test]
fn a_folder_to_view_only_and_one_whose_changes_are_not_listed_take_no_change() {
    assert!(is_writable(&read(ItemAccess::Write)));
    assert!(is_writable(&read(ItemAccess::Unknown)));
    assert!(is_writable(&KnownSharedFolder::default()));
    assert!(is_writable(&KnownSharedFolder { trouble: Some(SharedFolderTrouble::FolderRefused), ..read(ItemAccess::Write) }));
    assert!(!is_writable(&read(ItemAccess::Read)));
    assert!(!is_writable(&KnownSharedFolder { trouble: Some(SharedFolderTrouble::ChangesNotListed), ..read(ItemAccess::Write) }));
}

#[test]
fn the_access_is_read_at_the_first_listing_when_asked_again_and_hourly() {
    assert!(is_access_due(&KnownSharedFolder::default(), true, NOW));
    assert!(!is_access_due(&read(ItemAccess::Write), true, NOW + 60));
    assert!(is_access_due(&KnownSharedFolder { is_access_asked: true, ..read(ItemAccess::Write) }, true, NOW + 60));
    assert!(is_access_due(&read(ItemAccess::Write), true, NOW + ACCESS_READ_EVERY_SECONDS));
}

/// The person was told to ask its owner for more: the answer comes with the folder's next listing.
#[test]
fn a_folder_to_view_only_is_asked_at_every_listing_of_a_read_write_account() {
    assert!(is_access_due(&read(ItemAccess::Read), true, NOW + 60));
    assert!(!is_access_due(&read(ItemAccess::Read), false, NOW + 60));
    assert!(!is_access_due(&read(ItemAccess::Unknown), true, NOW + 60));
}

/// Only a read-write account says that a folder is to view only: a switch says it again at once.
#[test]
fn a_switch_of_the_mode_lists_a_folder_to_view_only_again() {
    let states = SharedFolderStates::new(Arc::new(|| NOW));
    states.set_account(AllFilesConsent::NotNeeded, false);
    states.set_access(CloudFileSystemId::new(2), ItemShare { access: ItemAccess::Write, owner: None });
    assert!(!states.set_account(AllFilesConsent::NotNeeded, true), "one that can be edited says nothing of the mode");
    states.set_access(CloudFileSystemId::new(3), ItemShare { access: ItemAccess::Read, owner: None });
    assert!(states.set_account(AllFilesConsent::NotNeeded, false) && states.set_account(AllFilesConsent::NotNeeded, true));
}

/// Reading all files is not changing them: the folder is read-only and says which consent it waits
/// for, though its owner lets the person edit it. The consent ends it, and its mark is announced
/// both ways; a folder to view only needs its owner, not the consent.
#[test]
fn a_persons_folder_that_may_only_be_read_takes_no_change_until_the_consent_is_given() {
    let (edited, to_read) = (read(ItemAccess::Write), AllFilesConsent::GivenToRead);
    assert_eq!(decide_shared_folder_hold(&edited, to_read), Some(SharedFolderHold::NotGranted));
    assert!(!is_shared_folder_writable(&edited, to_read));
    assert_eq!(decide_shared_folder_state(&edited, to_read, true), SharedFolderState::ReadOnly(LibraryReadOnly::WritesNotGranted));
    assert_eq!(decide_shared_folder_hold(&read(ItemAccess::Read), to_read), Some(SharedFolderHold::ReadOnly));
    assert_eq!(decide_shared_folder_state(&troubled(SharedFolderTrouble::FolderRefused), to_read, true), SharedFolderState::Unreachable, "it may read every file");

    let (edited, viewed) = (CloudFileSystemId::new(2), CloudFileSystemId::new(3));
    let states = SharedFolderStates::new(Arc::new(|| NOW));
    states.set_access(edited, ItemShare { access: ItemAccess::Write, owner: None });
    states.set_access(viewed, ItemShare { access: ItemAccess::Read, owner: None });
    states.take_access_changes();
    for (consent, unwritable) in [(to_read, vec![edited, viewed]), (AllFilesConsent::Given, vec![viewed])] {
        assert!(states.set_account(consent, true), "the folders are listed again");
        assert_eq!((states.list_unwritable().into_iter().collect::<Vec<_>>(), states.take_access_changes()), (unwritable, vec![edited]), "{consent:?}");
    }
}

#[test]
fn the_states_hold_each_shared_folder_and_forget_one_the_rows_do_not_have() {
    let (viewed, edited, gone) = (CloudFileSystemId::new(2), CloudFileSystemId::new(3), CloudFileSystemId::new(4));
    let states = SharedFolderStates::new(Arc::new(|| NOW));
    assert!(states.is_access_due(edited));
    states.set_access(viewed, ItemShare { access: ItemAccess::Read, owner: None });
    states.set_access(edited, ItemShare { access: ItemAccess::Write, owner: None });
    assert!(!states.is_access_due(edited));
    states.set_access(gone, ItemShare { access: ItemAccess::Unknown, owner: None });
    assert_eq!(states.take_access_changes(), vec![viewed, edited], "the mount answered `unknown` before: no change for the third");
    assert_eq!(states.take_access_changes(), Vec::new());
    states.set_trouble(gone, Some(SharedFolderTrouble::FolderRefused));
    assert!(!states.set_account(AllFilesConsent::NotKnown, false));
    assert!(states.set_account(AllFilesConsent::NotGiven, false));

    assert_eq!(states.list_holds(), BTreeMap::from([(viewed, SharedFolderHold::ReadOnly), (gone, SharedFolderHold::NotGranted)]));
    assert_eq!(states.list_unwritable(), BTreeSet::from([viewed]));

    states.ask_access_again();
    assert!(states.find(edited).is_access_asked);
    assert!(states.is_access_due(edited));
    states.set_access(edited, ItemShare { access: ItemAccess::Write, owner: None });
    assert!(!states.find(edited).is_access_asked);
    assert_eq!(states.take_access_changes(), Vec::new(), "read again, the same");

    states.follow(&rows(&[(viewed, DriveKind::OneDrive, None), (edited, DriveKind::OneDrive, None)]));
    assert_eq!(states.find(gone), KnownSharedFolder::default());
    assert_eq!(states.list_holds(), BTreeMap::from([(viewed, SharedFolderHold::ReadOnly)]));
}

#[test]
fn a_shared_folder_is_said_by_its_trouble_the_consent_and_its_access() {
    use SharedFolderState::*;
    let cases = [
        (read(ItemAccess::Read), AllFilesConsent::NotGiven, ReadOnly(LibraryReadOnly::ViewOnly)),
        (read(ItemAccess::Write), AllFilesConsent::Given, Syncing),
        (read(ItemAccess::Unknown), AllFilesConsent::GivenToRead, Syncing),
        (KnownSharedFolder::default(), AllFilesConsent::Given, Syncing),
        (troubled(SharedFolderTrouble::FolderRefused), AllFilesConsent::NotGiven, NotGranted),
        (troubled(SharedFolderTrouble::FolderRefused), AllFilesConsent::Given, Unreachable),
        (troubled(SharedFolderTrouble::FolderRefused), AllFilesConsent::NotNeeded, Unreachable),
        (troubled(SharedFolderTrouble::ChangesNotListed), AllFilesConsent::NotGiven, ChangesNotListed),
    ];
    for (state, consent, said) in cases {
        assert_eq!(decide_shared_folder_state(&state, consent, true), said, "{state:?} {consent:?}");
    }
    let states = SharedFolderStates::new(Arc::new(|| NOW));
    states.set_access(CloudFileSystemId::new(4), ItemShare { access: ItemAccess::Read, owner: Some("Owner".into()) });
    assert_eq!(states.describe(CloudFileSystemId::new(4)), (Some("Owner".into()), Some(ItemAccess::Read), Syncing), "a read-only account misses nothing");
    assert_eq!(states.describe(CloudFileSystemId::new(5)), (None, None, Syncing), "not read yet");
}

/// Whatever keeps changes out of a library, the folder is read-only and says it; in an account that
/// is read-only itself it says nothing. A trouble goes before it, in a library's own words.
#[test]
fn a_library_takes_changes_only_while_its_rule_says_so() {
    let given = AllFilesConsent::Given;
    for rule in LibraryReadOnly::ALL {
        let state = library(Some(rule));
        let is_not_granted = rule == LibraryReadOnly::WritesNotGranted;
        let hold = if is_not_granted { SharedFolderHold::NotGranted } else { SharedFolderHold::ReadOnly };
        assert_eq!(decide_shared_folder_hold(&state, given), Some(hold), "{rule:?}");
        assert!(!is_writable(&state), "{rule:?}");
        assert_eq!(decide_shared_folder_state(&state, given, true), SharedFolderState::ReadOnly(rule));
        assert_eq!(decide_shared_folder_state(&state, given, false), SharedFolderState::Syncing);
        assert_eq!(decide_shown_access(&state), (rule != LibraryReadOnly::NotChecked && !is_not_granted).then_some(ItemAccess::Read));
        assert_eq!(decide_shared_folder_hold(&KnownSharedFolder { trouble: Some(SharedFolderTrouble::FolderRefused), ..state }, given), Some(SharedFolderHold::Unreachable));
    }
    let open = library(None);
    assert_eq!((decide_shared_folder_hold(&open, given), is_writable(&open), decide_shown_access(&open)), (None, true, Some(ItemAccess::Write)));
    let refused = KnownSharedFolder { trouble: Some(SharedFolderTrouble::FolderRefused), ..open };
    assert_eq!(decide_shared_folder_state(&refused, given, true), SharedFolderState::LibraryUnreachable);
    assert_eq!(decide_shared_folder_state(&refused, AllFilesConsent::NotGiven, true), SharedFolderState::NotGranted);
}

#[test]
fn a_library_is_followed_with_the_rule_the_rows_keep_and_then_by_its_own_readings() {
    let (new, known, person) = (CloudFileSystemId::new(2), CloudFileSystemId::new(3), CloudFileSystemId::new(4));
    let kept = rows(&[(new, DriveKind::SharePoint, Some(LibraryReadOnly::NotChecked)), (known, DriveKind::SharePoint, None), (person, DriveKind::OneDrive, None)]);
    let states = SharedFolderStates::new(Arc::new(|| NOW));
    // Met before its shortcut was listed, so before it was known for a library.
    states.set_trouble(new, None);
    states.follow(&kept);
    assert_eq!(states.list_unwritable(), BTreeSet::from([new]), "with no answer yet it is not written to");
    assert!(states.set_account(AllFilesConsent::Given, true));
    assert_eq!([new, known, person].map(|shared| states.wants_library_rule(shared)), [true, true, false]);

    states.take_library_rule(new, &Err(LibraryRuleUnread::Unanswered("503".into())));
    assert_eq!(states.list_unwritable(), BTreeSet::from([new]));
    states.take_library_rule(new, &Ok(None));
    states.take_library_rule(known, &Ok(Some(LibraryReadOnly::CheckOut)));
    assert_eq!(states.list_unwritable(), BTreeSet::from([known]), "one library alone");
    assert_eq!(states.take_access_changes(), vec![new, known]);
    // The rows of before the readings change nothing of them.
    states.follow(&kept);
    assert_eq!(states.list_holds(), BTreeMap::from([(known, SharedFolderHold::ReadOnly)]));
    assert_eq!(states.describe(known), (None, Some(ItemAccess::Read), SharedFolderState::ReadOnly(LibraryReadOnly::CheckOut)));

    states.take_library_rule(known, &Ok(Some(LibraryReadOnly::ViewOnly)));
    states.take_library_rule(known, &Ok(Some(LibraryReadOnly::WritesNotGranted)));
    assert_eq!(states.describe(known), (None, None, SharedFolderState::ReadOnly(LibraryReadOnly::WritesNotGranted)), "it is another answer");
    assert_eq!(states.list_holds(), BTreeMap::from([(known, SharedFolderHold::NotGranted)]), "the consent ends it");

    assert!(states.set_account(AllFilesConsent::Given, false), "the reason is said no more");
    assert!(!states.wants_library_rule(known) && !states.set_account(AllFilesConsent::Given, false));
}
