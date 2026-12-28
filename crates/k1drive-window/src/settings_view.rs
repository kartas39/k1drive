//! What Drive Settings, Settings and the page that adds an account show:
//! [`account_settings`], [`app_settings`] and [`sign_in`].

use k1drive_dbus::overall::Reason;
use k1drive_text::DriveKind;

use crate::account_list::AccountList;
use crate::account_record::{
    AccountRecord, ALL_FILES_GIVEN, ALL_FILES_NOT_GIVEN, FREE_SPACE_RESERVE_LIMIT, READ_ONLY, READ_WRITE, SIGNED_IN, SIGNING_IN,
    WAITING_FOR_SECRET_SERVICE,
};
use crate::account_status::plural;
use crate::app_registration;
use crate::{folder_text, AccountSettingsData, AppSettingsData, SignInData};

/// The whole app's own settings, kept by the window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DesktopSettings {
    pub start_at_login: bool,
    /// Why the last change of Start at login failed.
    pub autostart_error: String,
    pub show_progress: bool,
    pub show_in_places: bool,
    pub tray_per_account: bool,
    /// The newer release last told in a notification: told once.
    pub notified_release: String,
}

/// The choices of On battery, in the order the box lists them.
pub const ON_BATTERY: [&str; 3] = ["sync", "power-saver", "pause"];

/// The choices of Proxy, in the order the box lists them.
pub const PROXY: [&str; 3] = ["system", "none", "manual"];

/// Drive Settings of `record`.
pub fn account_settings(list: &AccountList, record: Option<&AccountRecord>, home: &str) -> AccountSettingsData {
    let Some(record) = record else { return AccountSettingsData { remove_enabled: true, ..AccountSettingsData::default() } };
    let account = &record.account;
    let folder = &record.folder;
    let cloud = record.drive_kind().name();
    let available = record.available();
    let signed_in = available && account.state == SIGNED_IN;
    // Why SharePoint keeps a library read-only: the switch is off then, and cannot be used.
    let obstacle = k1drive_text::library_rules::switch_text(&account.two_way_sync_ruled_out_by);
    // A library whose rules are not known is on two-way sync all the same: chosen, and allowed.
    let library_read_only = k1drive_text::library_rules::text(&account.library_read_only);
    let on = account.mode == READ_WRITE || library_read_only.is_some();
    let toward_two_way = record.switching_to == READ_WRITE;
    let toward_read_only = record.switching_to == READ_ONLY || account.read_only_wanted;
    let shown = obstacle.is_none() && (toward_two_way || (on && !toward_read_only));
    let is_ruled_out = obstacle.is_some();
    let two_way_description = if let Some(why) = obstacle {
        why
    } else if !shown {
        let read_only = format!("Files from {cloud} arrive and open as usual, but can't be changed here, and nothing is uploaded.");
        if on {
            read_only
        } else {
            format!("{read_only} Turning it on may open your browser, to allow K1Drive to change your files.")
        }
    } else if let Some(why) = library_read_only {
        why.to_owned()
    } else if on && !folder.writable {
        "Two-way sync is on, but the folder can't be watched right now, so nothing is uploaded. If it stays so, Status says why."
            .to_owned()
    } else {
        match record.drive_kind() {
            DriveKind::SharePoint => "What you add, change, rename, move or delete in the folder is uploaded to the library, for everyone who uses it.".to_owned(),
            DriveKind::OneDrive | DriveKind::GoogleDrive => {
                format!("What you add, change, rename, move or delete in the folder is uploaded to {cloud} and shows on your other devices.")
            }
        }
    };
    // While a switch to two-way waits in the browser, the card over the window says so.
    let mode_line = if !(toward_two_way || toward_read_only) || record.mode_sign_in_pending() {
        String::new()
    } else if toward_two_way {
        "Starting the sign-in…".to_owned()
    } else if account.read_only_wanted {
        plural(
            account.unsent_before_read_only,
            "Switching to read-only: 1 change still to send. The folder turns read-only by itself once it is uploaded.",
            "Switching to read-only: %1 changes still to send. The folder turns read-only by itself once they are uploaded.",
        )
    } else {
        "Switching to read-only…".to_owned()
    };
    // One sign-in of the account at a time: no other while a change of app registration or the
    // consent to reach all files is asked for or waits.
    let changing_registration = record.changing_registration() || record.asking_all_files();
    // The consent to reach all files, of an organization's account alone: a personal account and
    // a Google Drive account reach the files shared with them already.
    let all_files_given = account.all_files_consent == ALL_FILES_GIVEN;
    let all_files_shown = signed_in && (all_files_given || account.all_files_consent == ALL_FILES_NOT_GIVEN);
    let others: Vec<String> = list.neighbours(record).map(AccountRecord::title).collect();
    let (library_name, site, address) = &account.library;
    // While the account waits for the Secret Service, the service refuses what needs its
    // sign-in, a change of app registration and a removal among them.
    let waiting = account.state == WAITING_FOR_SECRET_SERVICE;
    let error = if record.account_error.is_empty() { &account.last_error } else { &record.account_error };
    AccountSettingsData {
        available,
        signed_in,
        has_folder: available && !folder.path.is_empty(),
        account_error: error.as_str().into(),
        sync_error: record.sync_error.as_str().into(),
        remove_error: match &list.remove_failed {
            Some(path) if *path == record.path => format!("This drive was not disconnected: {}", list.remove_error).into(),
            _ => Default::default(),
        },
        label: record.label().into(),
        person: if account.display_name.is_empty() { format!("{} account", account.service.company()) } else { account.display_name.clone() }
            .into(),
        signed_in_as: if signed_in && !account.email.is_empty() { format!("Signed in as {}", account.email) } else { "Sign-in".to_owned() }.into(),
        also_used_by: others.join("\n").into(),
        sign_out_asks: list.signed_out_with(record).next().is_some(),
        library: library_name.as_str().into(),
        site: site.as_str().into(),
        library_address: address.as_str().into(),
        registration: app_registration::line(&account.registration, account.service).into(),
        change_registration_enabled: !changing_registration && !toward_two_way && account.state != SIGNING_IN && !waiting,
        all_files_shown,
        all_files_given,
        all_files_description: if all_files_given {
            "K1Drive can reach files shared with you and your organization's libraries."
        } else {
            "Only this account's own files. Your organization's administrator may have to approve more."
        }
        .into(),
        allow_all_files_enabled: !changing_registration && !toward_two_way && !toward_read_only,
        two_way: shown,
        two_way_description: two_way_description.into(),
        two_way_enabled: signed_in && !is_ruled_out && !toward_two_way && !toward_read_only && !changing_registration,
        mode_line: mode_line.into(),
        read_only_pending: account.read_only_wanted,
        read_only_buttons_enabled: record.switching_to.is_empty() && !changing_registration,
        folder_text: folder_text::text(&folder.path, home).into(),
        another_folder: folder.overall_reason != Some(Reason::Stopped),
        thumbnails: folder.thumbnails,
        free_space_reserve: folder.free_space_reserve as i32,
        remove_enabled: list.removing.is_none() && !waiting,
        removing: list.removing.as_ref() == Some(&record.path),
    }
}

/// The number typed for the free space to keep, in GiB, within its range: `None` when it is not
/// a number, or is the one kept.
pub fn free_space_reserve(typed: &str, kept: u64) -> Option<u64> {
    let number: f64 = typed.trim().parse().ok()?;
    if !number.is_finite() {
        return None;
    }
    let wanted = number.round().clamp(0.0, FREE_SPACE_RESERVE_LIMIT as f64) as u64;
    (wanted != kept).then_some(wanted)
}

/// Settings.
pub fn app_settings(list: &AccountList, desktop: &DesktopSettings) -> AppSettingsData {
    AppSettingsData {
        action_error: list.action_error.as_str().into(),
        available: list.service_available,
        start_at_login: desktop.start_at_login,
        autostart_error: desktop.autostart_error.as_str().into(),
        show_progress: desktop.show_progress,
        show_in_places: desktop.show_in_places,
        tray_per_account: desktop.tray_per_account,
        pause_on_metered: list.pause_on_metered,
        on_battery: ON_BATTERY.iter().position(|choice| *choice == list.on_battery).unwrap_or(0) as i32,
        proxy: PROXY.iter().position(|choice| *choice == list.shown_proxy()).unwrap_or(0) as i32,
        proxy_address: list.proxy_address.as_str().into(),
        proxy_user_name: list.proxy_user_name.as_str().into(),
        secrets_in_files: list.secret_store == "files",
        proxy_editing: list.manual_proxy_edit.is_some(),
        proxy_saving: list.manual_proxy_edit.as_ref().is_some_and(|edit| edit.is_saving),
        proxy_refusal: list.manual_proxy_edit.as_ref().map(|edit| edit.refusal.as_str()).unwrap_or_default().into(),
    }
}

/// The page that adds an account.
pub fn sign_in(list: &AccountList) -> SignInData {
    SignInData {
        intro: list.records().is_empty() && list.adding.is_none(),
        add_error: list.failed_sign_in.as_ref().map(|failed| failed.why.as_str()).unwrap_or_default().into(),
        adding: list.adding.is_some(),
    }
}

#[cfg(test)]
mod tests;
