use k1drive_dbus::overall::Reason;
use k1drive_dbus::rows::{Event, KeptBackReason};
use zbus::{OwnedObjectPath, Variant};

use super::*;
use crate::account_list::AccountList;
use crate::account_record::{ALL_FILES_NOT_GIVEN, SIGNED_IN};
use crate::daemon_connection::DaemonEvent;
use crate::properties::testing::of;

const PATH: &str = "/io/github/kartas39/K1Drive/Accounts/0123456789ab";
static NONE_CLOSED: PermissionCardMemory = PermissionCardMemory { notified: Vec::new(), closed: Vec::new() };
const NOW: i64 = 1_765_000_000;

/// A list with one account that answers, whose folder is in `reason`.
fn list(reason: Reason) -> AccountList {
    let mut list = AccountList::new(String::new(), "1", "c");
    let path = OwnedObjectPath::try_from(PATH).unwrap();
    list.apply_daemon(DaemonEvent::Fetched(Ok(of([("List", Variant::from(vec![path]))]))));
    let record = list.record_mut(PATH).unwrap();
    record.account_available = true;
    record.sync_available = true;
    record.folder.path = "/home/u/OneDrive".into();
    record.folder.overall_state = Some(reason.state());
    record.folder.overall_reason = Some(reason);
    record.folder.sync_reason = Some(reason);
    list
}

fn input<'a>(list: &'a AccountList) -> StatusInput<'a> {
    StatusInput {
        list,
        record: list.record(PATH),
        now: NOW,
        home: "/home/u",
        history_shown: false,
        search: "",
        permission_cards: &NONE_CLOSED,
    }
}

#[test]
fn a_working_folder_shows_everything_and_a_stopped_one_its_card() {
    let list = list(Reason::UpToDate);
    let shown = data(&input(&list));
    assert!(shown.available && shown.has_folder && shown.working && shown.running && !shown.stopped);
    assert_eq!(shown.headline, "Up to date");
    assert_eq!(shown.icon, "cloud_checkmark");
    assert_eq!(shown.folder_tooltip, "Open ~/OneDrive");

    let mut list = self::list(Reason::Stopped);
    list.record_mut(PATH).unwrap().folder.trouble = "the folder was moved".into();
    list.record_mut(PATH).unwrap().unsent.insert(UnsentPurpose::StoppedFolder, 2);
    let shown = data(&input(&list));
    assert!(shown.stopped && !shown.working);
    assert_eq!(shown.stopped_trouble, "the folder was moved");
    assert!(shown.stopped_folder_line.starts_with("K1Drive forgets ~/OneDrive and leaves"));
    assert_eq!(
        shown.stopped_unsent_line,
        "2 items are waiting to be sent to OneDrive: new or changed files and folders, renames, deletions. If you choose another folder, they are not sent."
    );
}

#[test]
fn no_service_shows_nothing_of_the_account() {
    let mut list = list(Reason::UpToDate);
    list.apply_daemon(DaemonEvent::OwnerChanged(false));
    let shown = data(&input(&list));
    assert!(!shown.available && !shown.working);
    assert_eq!(shown.daemon_error, "");
}

#[test]
fn the_head_offers_its_one_action() {
    let list = list(Reason::NoFolder);
    assert_eq!(data(&input(&list)).action, "choose-folder");
    let list = self::list(Reason::SigningIn);
    assert_eq!(data(&input(&list)).action, "cancel-sign-in");
}

#[test]
fn the_space_bar_and_its_legend() {
    let mut list = list(Reason::UpToDate);
    let record = list.record_mut(PATH).unwrap();
    record.folder.local_bytes = 1024;
    record.account.quota_used = 512;
    record.account.quota_total = 4096;
    record.folder.pinned_count = 1;
    record.folder.pinned_bytes = 1536;
    let shown = data(&input(&list));
    assert!(shown.has_total);
    assert_eq!(shown.local_part, 0.25);
    // A file not uploaded yet is here and not in OneDrive: the bright part is the longer.
    assert_eq!(shown.used_part, 0.25);
    assert_eq!(shown.local_line, "1.00 KiB on this device · 1 item always kept (1.50 KiB)");
    assert_eq!(shown.quota_line, "512 bytes used in OneDrive of 4.00 KiB");
    assert!(shown.pinned);
}

/// A drive with no limit has no bar and says the space it uses; one whose space is not known yet
/// says nothing of it.
#[test]
fn the_space_of_a_drive_with_no_limit_and_of_one_not_known() {
    let mut list = list(Reason::UpToDate);
    let record = list.record_mut(PATH).unwrap();
    record.account.quota_used = 512;
    let shown = data(&input(&list));
    assert_eq!((shown.has_total, shown.quota_line.as_str()), (false, ""));
    list.record_mut(PATH).unwrap().account.quota_state = crate::account_summary::UNLIMITED.into();
    let shown = data(&input(&list));
    assert_eq!((shown.has_total, shown.quota_line.as_str()), (false, "512 bytes used, with no storage limit"));
}

#[test]
fn each_way_says_its_speed_what_it_did_and_what_is_left() {
    let mut list = list(Reason::Transferring);
    let transfers = &mut list.record_mut(PATH).unwrap().transfers;
    transfers.download_speed = 2048;
    transfers.active_downloads = 1;
    transfers.download_done_bytes = 1024;
    transfers.download_left_count = 3;
    transfers.download_left_bytes = 4096;
    transfers.download_time_left = 61;
    transfers.upload_left_count = 1;
    let shown = data(&input(&list));
    assert_eq!(shown.down.speed_text, "2.00 KiB/s");
    assert!(!shown.down.idle);
    assert_eq!(shown.down.done_line, "1 file downloading · 1.00 KiB done");
    assert_eq!(shown.down.left_line, "3 files left · 4.00 KiB · about 2 min");
    assert_eq!(shown.down.speed_zero, "0 bytes/s");
    assert_eq!(shown.up.speed_text, "no transfers");
    assert!(shown.up.idle);
    assert_eq!(shown.up.left_line, "1 change left");
    assert_eq!(shown.thumbnails_line, "0 thumbnails downloading");
}

#[test]
fn time_left_is_rounded_up_to_its_unit() {
    assert_eq!(time_left_text(40), "about 40 s");
    assert_eq!(time_left_text(61), "about 2 min");
    assert_eq!(time_left_text(3600), "about 1 h");
    assert_eq!(time_left_text(3601), "about 1 h 1 min");
    assert_eq!(time_left_text(86_400), "about 1 d");
    assert_eq!(time_left_text(90_000), "about 1 d 1 h");
}

#[test]
fn the_pool_line_counts_down_retry_after() {
    let mut list = list(Reason::UpToDate);
    let transfers = &mut list.record_mut(PATH).unwrap().transfers;
    transfers.pool_in_use = 2;
    transfers.pool_size = 8;
    transfers.large_files = 1;
    transfers.large_streams = 2;
    transfers.large_stream_limit = 4;
    assert_eq!(data(&input(&list)).pool_line, "Pool: 2 of 8 · large files: 1 (2 of 4 streams)");
    list.record_mut(PATH).unwrap().transfers.retry_after = 30;
    assert_eq!(data(&input(&list)).pool_line, "Pool: 2 of 8 · large files: 1 (2 of 4 streams) — OneDrive asked to wait 30 s");
}

#[test]
fn what_waits_is_said_by_reason() {
    let mut list = list(Reason::UpToDate);
    list.record_mut(PATH).unwrap().not_uploaded.summary = vec![
        KeptBackReason { group: "waiting".into(), reason: "quiet-time".into(), count: 2, bytes: 0 },
        KeptBackReason { group: "per-file".into(), reason: "name-reserved".into(), count: 1, bytes: 0 },
    ];
    assert_eq!(
        waiting_lines(list.record(PATH)),
        vec![SharedString::from("2 wait: Changed a moment ago: it goes up once it has been left alone for a moment.")]
    );
}

#[test]
fn history_is_searched_by_path_and_says_what_happened() {
    let mut list = list(Reason::UpToDate);
    list.record_mut(PATH).unwrap().activity = vec![
        Event { at: NOW, kind: "cloud-moved".into(), path: "/home/u/OneDrive/Report.odt".into(), detail: "/old/Report.odt".into() },
        Event { at: NOW, kind: "downloaded".into(), path: "/home/u/OneDrive/photo.jpg".into(), detail: String::new() },
    ];
    let record = list.record(PATH);
    assert!(history_rows(record, false, "", NOW).is_empty());
    let rows = history_rows(record, true, "REPORT", NOW);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Report.odt");
    assert_eq!(rows[0].icon, "arrow_upload");
    assert!(rows[0].description.starts_with("Moved in OneDrive too: was /old/Report.odt · "));
    assert_eq!(data(&input(&list)).history_count, "2 events");
    let mut searched = input(&list);
    searched.search = "nothing";
    assert_eq!(data(&searched).nothing_found, "Nothing matches “nothing”");
}

/// A moved item says in History where it was, whichever side moved it.
#[test]
fn a_moved_item_says_where_it_was() {
    let said = |kind: &str, detail: &str| detail_text(&Event { at: NOW, kind: kind.into(), path: "/home/u/OneDrive/new.txt".into(), detail: detail.into() }, DriveKind::OneDrive);
    for kind in ["moved", "cloud-moved"] {
        assert_eq!(said(kind, "/home/u/OneDrive/old.txt"), "was /home/u/OneDrive/old.txt", "{kind}");
        assert_eq!(said(kind, ""), "", "{kind}");
    }
}

/// A download that failed says why in History by the daemon's code, in the catalogue's
/// sentence; one stored before codes, as it was.
#[test]
fn a_failed_download_says_why_in_words() {
    let failed = |detail: &str| Event { at: NOW, kind: "failed".into(), path: "/home/u/OneDrive/big.iso".into(), detail: detail.into() };
    assert_eq!(detail_text(&failed("no-disk-space"), DriveKind::OneDrive), "This computer's disk is full.");
    assert_eq!(detail_text(&failed("not enough disk space"), DriveKind::OneDrive), "not enough disk space");
}

/// A directory that could not be removed here says in History what keeps it, by the daemon's code,
/// and in a folder shared with the account sends nobody to delete the owner's items.
#[test]
fn a_directory_that_was_not_removed_says_what_keeps_it() {
    let said = |detail: &str| detail_text(&Event { at: NOW, kind: "not-removed-here".into(), path: "/home/u/OneDrive/Trips/plans".into(), detail: detail.into() }, DriveKind::OneDrive);
    assert_eq!(said(""), "It holds items that can't be shown in the folder. Remove it in OneDrive.");
    assert_eq!(said("shared"), "It holds items of a folder shared with you that can't be shown here. Deleting it in the cloud deletes them for everyone.");
    assert_eq!(
        said("shown-at-shortcut: /home/u/OneDrive/Inner"),
        "It holds a folder that is shown at its own shortcut, /home/u/OneDrive/Inner. Deleting it in OneDrive deletes that folder for everyone."
    );
}

/// So does a name that could not be given here, whose holder in a shared folder is the owner's.
#[test]
fn a_name_that_is_taken_says_what_holds_it() {
    let said = |detail: &str| detail_text(&Event { at: NOW, kind: "name-taken-in-onedrive".into(), path: "/home/u/OneDrive/Trips/IT".into(), detail: detail.into() }, DriveKind::OneDrive);
    let cannot_be_shown = "It is neither a file nor a folder K1Drive can show.";
    assert_eq!(said("unsupported"), format!("OneDrive has an item of this name, not shown under it in the folder. {cannot_be_shown} Rename it in OneDrive to use the name."));
    assert_eq!(said("in-shared-folder: unsupported"), format!("The folder shared with you has an item of this name, not shown under it here. {cannot_be_shown} Renaming it in the cloud renames it for everyone."));
}

/// Every kind of event the daemon sends (`ActivityKind`) has its words in History: a kind
/// renamed on either side would show as its bare name, and fails here.
#[test]
fn every_kind_of_event_the_daemon_sends_has_its_words() {
    for kind in k1drive_tree::ActivityKind::ALL {
        assert_ne!(what(kind.as_str(), DriveKind::OneDrive), kind.as_str(), "History has no words for {kind:?}");
    }
}

/// Each shared folder by its name, whose and with what access; one that cannot sync with its
/// line, and Allow Access… beside one that waits for the permission of a work or school account.
#[test]
fn a_shared_folder_says_whose_it_is_the_access_and_what_keeps_it_from_syncing() {
    let mut list = list(Reason::UpToDate);
    let shared = |path: &str, owner: &str, access: &str, state: &str| k1drive_dbus::rows::SharedFolder { path: path.into(), owner: owner.into(), access: access.into(), state: state.into() };
    list.record_mut(PATH).unwrap().folder.shared_folders = vec![
        shared("/home/u/OneDrive/Trips", "Ann", "write", "syncing"),
        shared("/home/u/OneDrive/Plans", "", "unknown", "not-granted"),
        shared("/home/u/OneDrive/Team", "", "read", "check-out"),
    ];
    let record = list.record_mut(PATH).unwrap();
    (record.account.state, record.account.all_files_consent) = (SIGNED_IN.into(), ALL_FILES_NOT_GIVEN.into());
    let rows = list_shared_folder_rows(list.record(PATH));
    assert_eq!((rows[0].name.as_str(), rows[0].description.as_str(), rows[0].line.as_str()), ("Trips", "Shared by Ann · Can edit", ""));
    assert_eq!((rows[1].name.as_str(), rows[1].description.as_str()), ("Plans", "Shared with you"));
    assert_eq!(rows[1].line, "K1Drive needs your permission to sync it.");
    assert_eq!(rows.iter().map(|row| row.waits_for_permission).collect::<Vec<_>>(), [false, true, false]);
    assert_eq!(rows[2].description, "Shared with you · Can view");
    assert!(rows[2].line.contains("requires files to be checked out"), "{}", rows[2].line);
    assert!(list_shared_folder_rows(None).is_empty());
}

/// The card, and the button beside the folder with the card closed too. `LastError` is not said here:
/// it also says what is no answer to the button.
#[test]
fn a_folder_that_waits_has_its_card_until_closed_and_its_button_after() {
    let mut list = list(Reason::UpToDate);
    let record = list.record_mut(PATH).unwrap();
    record.account.last_error = "The permission is wider than asked for".into();
    record.folder.shared_folders = vec![k1drive_dbus::rows::SharedFolder { path: "/home/u/OneDrive/Docs".into(), owner: String::new(), access: "unknown".into(), state: "not-granted".into() }];
    (record.account.state, record.account.all_files_consent) = (SIGNED_IN.into(), ALL_FILES_NOT_GIVEN.into());
    let shown = data(&input(&list));
    assert_eq!((shown.permission_title.as_str(), shown.headline.as_str()), ("“Docs” needs your permission", "Up to date"));
    assert!(shown.allow_access_enabled);
    assert_eq!(shown.account_error, "");
    let mut closed = PermissionCardMemory::default();
    closed.close(list.record(PATH).unwrap());
    let shown = data(&StatusInput { permission_cards: &closed, ..input(&list) });
    assert_eq!((shown.permission_title.as_str(), shown.allow_access_enabled), ("", true));
    assert!(list_shared_folder_rows(list.record(PATH))[0].waits_for_permission);
}

/// What Status says of a SharePoint library names SharePoint and the site, never a OneDrive.
#[test]
fn a_librarys_status_names_sharepoint() {
    let mut list = list(Reason::Stopped);
    let record = list.record_mut(PATH).unwrap();
    record.account.library.0 = "Documents".into();
    (record.account.quota_total, record.account.quota_used) = (2048, 1024);
    let data = data(&input(&list));
    assert!(data.stopped_folder_line.contains("The library shows up in the empty folder you choose"), "{}", data.stopped_folder_line);
    assert_eq!(data.quota_line, "1.00 KiB used in SharePoint of 2.00 KiB");
    assert_eq!(what("cloud-deleted", DriveKind::SharePoint), "Moved to the SharePoint site's recycle bin");
    assert_eq!(what("updated", DriveKind::SharePoint), "Updated from SharePoint");
}

#[test]
fn a_library_that_takes_no_changes_says_why() {
    let mut list = list(Reason::UpToDate);
    assert_eq!(data(&input(&list)).library_line, "");
    list.record_mut(PATH).unwrap().account.library_read_only = "approval".into();
    let data = data(&input(&list));
    assert!(data.library_line.starts_with("This library is read-only here: its owner has every change approved"), "{}", data.library_line);
}
