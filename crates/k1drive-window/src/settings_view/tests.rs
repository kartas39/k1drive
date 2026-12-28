use zbus::{OwnedObjectPath, Variant};


use super::*;
use crate::app_registration::AppRegistration;
use crate::daemon_connection::DaemonEvent;
use crate::properties::testing::of;

const PATH: &str = "/io/github/kartas39/K1Drive/Accounts/0123456789ab";

fn list() -> AccountList {
    let mut list = AccountList::new(String::new(), "1", "c");
    let path = OwnedObjectPath::try_from(PATH).unwrap();
    list.apply_daemon(DaemonEvent::Fetched(Ok(of([("List", Variant::from(vec![path]))]))));
    let record = list.record_mut(PATH).unwrap();
    record.account_available = true;
    record.sync_available = true;
    record.account.state = SIGNED_IN.into();
    record.account.mode = READ_WRITE.into();
    record.folder.path = "/home/u/OneDrive".into();
    list
}

#[test]
fn a_signed_in_two_way_account() {
    let list = list();
    let data = account_settings(&list, list.record(PATH), "/home/u");
    assert!(data.available && data.signed_in && data.has_folder);
    assert!(data.two_way && data.two_way_enabled);
    assert!(data.two_way_description.starts_with("What you add, change"));
    assert_eq!(data.mode_line, "");
    assert_eq!(data.person, "Microsoft account");
    assert_eq!(data.folder_text, "~/OneDrive");
    assert!(data.another_folder && data.remove_enabled && !data.removing);
}

/// The section of the sign-in: whose it is, and the other drives it is of, which a sign-out takes
/// along; signed out it still names them. A library says its site and its page.
#[test]
fn the_sign_in_names_the_other_drives_it_is_of() {
    const LIBRARY: &str = "/io/github/kartas39/K1Drive/Accounts/aaaaaaaaaaaa";
    let mut list = list();
    let paths: Vec<OwnedObjectPath> = [PATH, LIBRARY].iter().map(|path| OwnedObjectPath::try_from(*path).unwrap()).collect();
    list.apply_daemon(DaemonEvent::Fetched(Ok(of([("List", Variant::from(paths))]))));
    for (path, label) in [(PATH, "Work"), (LIBRARY, "Marketing - Documents")] {
        let record = list.record_mut(path).unwrap();
        (record.account_available, record.sync_available) = (true, true);
        let account = &mut record.account;
        (account.state, account.label, account.email) = (SIGNED_IN.into(), label.into(), "anna@contoso.com".into());
        account.person = "P1".into();
    }
    list.record_mut(LIBRARY).unwrap().account.library = ("Documents".into(), "Marketing".into(), "https://contoso.sharepoint.com/m".into());
    let data = account_settings(&list, list.record(PATH), "/home/u");
    assert_eq!((data.signed_in_as.as_str(), data.also_used_by.as_str()), ("Signed in as anna@contoso.com", "SharePoint — Marketing - Documents"));
    assert!(data.sign_out_asks && data.library.is_empty());
    let data = account_settings(&list, list.record(LIBRARY), "/home/u");
    assert_eq!((data.also_used_by.as_str(), data.site.as_str()), ("OneDrive — Work", "Marketing"));
    assert_eq!((data.library.as_str(), data.library_address.as_str()), ("Documents", "https://contoso.sharepoint.com/m"));

    list.record_mut(LIBRARY).unwrap().account.state = "signed-out".into();
    let data = account_settings(&list, list.record(PATH), "/home/u");
    assert!(!data.sign_out_asks && !data.also_used_by.is_empty(), "nothing else stops, and it is still theirs");
    // Another app registration, or a person not known: a sign-in of its own.
    list.record_mut(LIBRARY).unwrap().account.registration.client_id = "1234".into();
    assert_eq!(account_settings(&list, list.record(PATH), "/home/u").also_used_by, "");
    for path in [PATH, LIBRARY] {
        let account = &mut list.record_mut(path).unwrap().account;
        account.registration.client_id.clear();
        account.person.clear();
    }
    assert_eq!(account_settings(&list, list.record(PATH), "/home/u").also_used_by, "");
}

#[test]
fn a_switch_under_way_shows_the_mode_asked_for_and_what_it_waits_for() {
    let mut list = list();
    let record = list.record_mut(PATH).unwrap();
    record.account.mode = READ_ONLY.into();
    let data = account_settings(&list, list.record(PATH), "/home/u");
    assert!(!data.two_way);
    assert!(data.two_way_description.ends_with("Turning it on may open your browser, to allow K1Drive to change your files."));

    let record = list.record_mut(PATH).unwrap();
    record.switching_to = READ_WRITE.into();
    let data = account_settings(&list, list.record(PATH), "/home/u");
    assert!(data.two_way && !data.two_way_enabled);
    assert_eq!(data.mode_line, "Starting the sign-in…");
    list.record_mut(PATH).unwrap().sign_in_url = "https://login".into();
    let data = account_settings(&list, list.record(PATH), "/home/u");
    assert_eq!(data.mode_line, "", "the card over the window says what it waits for");

    let record = list.record_mut(PATH).unwrap();
    record.switching_to.clear();
    record.sign_in_url.clear();
    record.account.mode = READ_WRITE.into();
    record.account.read_only_wanted = true;
    record.account.unsent_before_read_only = 2;
    let data = account_settings(&list, list.record(PATH), "/home/u");
    assert!(!data.two_way && data.read_only_pending && data.read_only_buttons_enabled);
    assert!(data.mode_line.starts_with("Switching to read-only: 2 changes still to send."));
}

/// SharePoint gave a reason: the switch is off and cannot be used, with the reason under it, whether
/// two-way sync had been chosen or not.
#[test]
fn a_library_sharepoint_keeps_read_only_has_its_switch_off_and_says_why() {
    let mut list = list();
    for library_read_only in ["check-out", ""] {
        let account = &mut list.record_mut(PATH).unwrap().account;
        account.mode = READ_ONLY.into();
        account.library_read_only = library_read_only.into();
        account.two_way_sync_ruled_out_by = "check-out".into();
        let data = account_settings(&list, list.record(PATH), "/home/u");
        assert!(!data.two_way && !data.two_way_enabled);
        assert!(data.two_way_description.starts_with("Not available: the library's owner requires files to be checked out"));
    }
    list.record_mut(PATH).unwrap().account.two_way_sync_ruled_out_by.clear();
    let data = account_settings(&list, list.record(PATH), "/home/u");
    assert!(!data.two_way && data.two_way_enabled, "it ended, and read-only was chosen");
}

/// Two-way sync was chosen, and allowed, and the library's rules are not known: the switch stays on, with why nothing
/// is uploaded, and can be turned off.
#[test]
fn a_library_whose_rules_are_not_known_stays_on_two_way_sync_and_says_why() {
    let mut list = list();
    let account = &mut list.record_mut(PATH).unwrap().account;
    account.mode = READ_ONLY.into();
    account.library_read_only = "not-said".into();
    let data = account_settings(&list, list.record(PATH), "/home/u");
    assert!(data.two_way && data.two_way_enabled);
    assert!(data.two_way_description.starts_with("SharePoint does not say whether this library takes changes"));

    list.record_mut(PATH).unwrap().switching_to = READ_ONLY.into();
    assert!(!account_settings(&list, list.record(PATH), "/home/u").two_way, "turned off");
}

#[test]
fn a_two_way_folder_that_cannot_be_watched_says_so() {
    let mut list = list();
    list.record_mut(PATH).unwrap().folder.writable = false;
    let data = account_settings(&list, list.record(PATH), "/home/u");
    assert!(data.two_way_description.starts_with("Two-way sync is on, but the folder can't be watched"));
}

/// What the service refuses while the account waits for the Secret Service is not offered:
/// neither a change of app registration nor a disconnect.
#[test]
fn an_account_waiting_for_the_secret_service_offers_no_change_of_registration_and_no_disconnect() {
    let mut list = list();
    list.record_mut(PATH).unwrap().account.state = WAITING_FOR_SECRET_SERVICE.into();
    let data = account_settings(&list, list.record(PATH), "/home/u");
    assert!(!data.signed_in && !data.two_way_enabled);
    assert!(!data.change_registration_enabled && !data.remove_enabled);
    assert!(data.has_folder, "its folder is shown");
}

#[test]
fn a_refused_disconnect_is_said_on_its_account() {
    let mut list = list();
    let path = OwnedObjectPath::try_from(PATH).unwrap();
    list.remove(&path);
    assert!(account_settings(&list, list.record(PATH), "/").removing);
    assert!(!account_settings(&list, list.record(PATH), "/").remove_enabled);
    list.apply_daemon(DaemonEvent::Removed { path, answer: Err("busy".into()) });
    assert_eq!(account_settings(&list, list.record(PATH), "/").remove_error, "This drive was not disconnected: busy");
}

#[test]
fn the_free_space_typed_is_a_whole_number_in_its_range() {
    assert_eq!(free_space_reserve("12", 10), Some(12));
    assert_eq!(free_space_reserve(" 12.6 ", 10), Some(13));
    assert_eq!(free_space_reserve("10", 10), None);
    assert_eq!(free_space_reserve("-5", 10), Some(0));
    assert_eq!(free_space_reserve("1e9", 10), Some(FREE_SPACE_RESERVE_LIMIT));
    assert_eq!(free_space_reserve("ten", 10), None);
}

#[test]
fn settings_show_the_daemons_choices() {
    let mut list = list();
    list.on_battery = "pause".into();
    let data = app_settings(&list, &DesktopSettings::default());
    assert_eq!(data.on_battery, 2);
    assert!(data.pause_on_metered && data.available);
    list.on_battery = "odd".into();
    assert_eq!(app_settings(&list, &DesktopSettings::default()).on_battery, 0);

    let shown = |list: &AccountList| {
        let data = app_settings(list, &DesktopSettings::default());
        (data.proxy, data.proxy_address.to_string())
    };
    assert_eq!(shown(&list), (0, String::new()));
    (list.proxy, list.proxy_address) = ("none".into(), "socks5://proxy.example:1080".into());
    assert_eq!(shown(&list), (1, "socks5://proxy.example:1080".into()));
    list.proxy = "manual".into();
    assert_eq!(shown(&list).0, 2);
    (list.proxy, list.proxy_address) = ("system".into(), String::new());
    list.manual_proxy_edit = Some(crate::account_list::ManualProxyEdit { is_saving: true, refusal: String::new() });
    assert_eq!(shown(&list), (2, String::new()), "Manual, while it is edited");
    let data = app_settings(&list, &DesktopSettings::default());
    assert!(data.proxy_editing && data.proxy_saving && data.proxy_refusal.is_empty());
    assert!(!data.secrets_in_files, "the system's wallet");
    list.secret_store = "files".into();
    assert!(app_settings(&list, &DesktopSettings::default()).secrets_in_files);
}

#[test]
fn adding_a_onedrive_shows_its_intro_only_with_none() {
    let mut list = AccountList::new(String::new(), "1", "c");
    assert!(sign_in(&list).intro);
    list.sign_in(crate::sign_in_wait::SignInRequest::default());
    let data = sign_in(&list);
    assert!(!data.intro && data.adding);
}

/// The app registration in words, and no other sign-in of the account offered while a change
/// of it is under way.
#[test]
fn the_app_registration_and_its_change() {
    let mut list = list();
    let data = account_settings(&list, list.record(PATH), "/home/u");
    assert_eq!(data.registration, "K1Drive's own");
    assert!(data.change_registration_enabled);

    let own = AppRegistration { client_id: "0f8fad5b-d9cb-469f-a165-70867728950e".into(), tenant: String::new(), secret: String::new() };
    list.record_mut(PATH).unwrap().set_app_registration(&own);
    let data = account_settings(&list, list.record(PATH), "/home/u");
    assert!(!data.change_registration_enabled && !data.two_way_enabled);
    list.record_mut(PATH).unwrap().sign_in_url = "https://login".into();
    assert!(!account_settings(&list, list.record(PATH), "/home/u").change_registration_enabled);

    // Not while a switch to two-way waits, nor while the account signs in.
    let record = list.record_mut(PATH).unwrap();
    record.cancel_sign_in();
    record.switching_to = READ_WRITE.into();
    assert!(!account_settings(&list, list.record(PATH), "/home/u").change_registration_enabled);
    let record = list.record_mut(PATH).unwrap();
    record.switching_to.clear();
    record.account.state = SIGNING_IN.into();
    assert!(!account_settings(&list, list.record(PATH), "/home/u").change_registration_enabled);
}

/// The consent to reach all files, of an organization's account alone: what it reaches, and Allow
/// Access while it is not given and no other sign-in of the account is under way.
#[test]
fn the_files_shared_with_an_organizations_account() {
    let mut list = list();
    for consent in ["", "not-needed"] {
        list.record_mut(PATH).unwrap().account.all_files_consent = consent.into();
        assert!(!account_settings(&list, list.record(PATH), "/home/u").all_files_shown, "{consent:?}");
    }
    list.record_mut(PATH).unwrap().account.all_files_consent = ALL_FILES_NOT_GIVEN.into();
    let data = account_settings(&list, list.record(PATH), "/home/u");
    assert!(data.all_files_shown && !data.all_files_given && data.allow_all_files_enabled);
    assert_eq!(data.all_files_description, "Only this account's own files. Your organization's administrator may have to approve more.");

    list.record_mut(PATH).unwrap().ask_all_files_consent();
    let data = account_settings(&list, list.record(PATH), "/home/u");
    assert!(!data.allow_all_files_enabled && !data.change_registration_enabled && !data.two_way_enabled);
    list.record_mut(PATH).unwrap().sign_in_url = "https://login".into();

    let record = list.record_mut(PATH).unwrap();
    record.cancel_sign_in();
    record.switching_to = READ_WRITE.into();
    assert!(!account_settings(&list, list.record(PATH), "/home/u").allow_all_files_enabled, "not while a switch waits");
    let record = list.record_mut(PATH).unwrap();
    record.switching_to.clear();
    record.account.all_files_consent = ALL_FILES_GIVEN.into();
    let data = account_settings(&list, list.record(PATH), "/home/u");
    assert!(data.all_files_shown && data.all_files_given);
    assert_eq!(data.all_files_description, "K1Drive can reach files shared with you and your organization's libraries.");
    list.record_mut(PATH).unwrap().account.state = "signed-out".into();
    assert!(!account_settings(&list, list.record(PATH), "/home/u").all_files_shown, "signed out: not shown");
}
