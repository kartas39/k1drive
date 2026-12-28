//! Every account as it is now, in a few facts: who it is, the state of its sync, what needs the
//! user and how full its drive is ([`summary`]). The sidebar lists them; the head of the page
//! shows the one chosen.

use k1drive_text::DriveKind;

use crate::account_list::AccountList;
use crate::account_record::AccountRecord;
use crate::account_status::{icon, AccountStatus};
use crate::permission_card::PermissionCardMemory;
use crate::{data_size, issues_view, AccountSummary, QuotaLevel};

/// The share of the space used from which a OneDrive is nearly full.
const NEARLY_FULL: f64 = 0.9;

/// `QuotaState` of a drive with no storage limit.
pub(crate) const UNLIMITED: &str = "unlimited";

/// How full a drive is that uses `used` bytes of `total`, 0 while the total is not known or
/// where the drive has no limit (`unlimited`); `full` is the daemon's word that an upload found
/// no room, which holds whatever the numbers say.
pub fn quota_level(used: u64, total: u64, unlimited: bool, full: bool) -> QuotaLevel {
    if full || (total > 0 && used >= total) {
        QuotaLevel::Full
    } else if unlimited {
        QuotaLevel::Unlimited
    } else if total == 0 {
        QuotaLevel::Unknown
    } else if used as f64 >= total as f64 * NEARLY_FULL {
        QuotaLevel::NearlyFull
    } else {
        QuotaLevel::Normal
    }
}

/// The icon of `drive`, by its name in the program.
fn service_icon(drive: DriveKind) -> &'static str {
    match drive {
        DriveKind::OneDrive => "service_onedrive",
        DriveKind::SharePoint => "service_sharepoint",
        DriveKind::GoogleDrive => "service_google_drive",
    }
}

/// `record` at `now` (unix seconds), its card on Status as `cards` has it.
pub fn summary(record: &AccountRecord, now: i64, cards: &PermissionCardMemory) -> AccountSummary {
    let status = AccountStatus::of(record, now);
    let used = record.account.quota_used;
    let total = record.account.quota_total;
    let unlimited = record.account.quota_state == UNLIMITED;
    // The bar says what the sizes under it say, also when the daemon calls OneDrive full first.
    let quota_part = if total > 0 { (used as f64 / total as f64).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let size = |bytes: u64| if total > 0 { data_size::text(bytes) } else { String::new() };
    // A drive with no limit has the space used and nothing left to say.
    let used_text = if unlimited && total == 0 { data_size::text(used) } else { size(used) };
    AccountSummary {
        id: record.id.as_str().into(),
        label: record.label().into(),
        service: record.drive_kind().name().into(),
        service_icon: service_icon(record.drive_kind()).into(),
        email: record.account.email.as_str().into(),
        state: status.state.as_str().into(),
        icon: icon(status.state).into(),
        headline: status.headline.into(),
        needs_permission: cards.card(record).is_some(),
        issues: issues_view::badge(Some(record)),
        quota_level: quota_level(used, total, unlimited, record.queue.quota_full),
        quota_part,
        quota_used: used_text.into(),
        quota_left: size(total.saturating_sub(used)).into(),
    }
}

/// Every account of `list`, in its order.
pub fn summaries(list: &AccountList, now: i64, cards: &PermissionCardMemory) -> Vec<AccountSummary> {
    list.records().iter().map(|record| summary(record, now, cards)).collect()
}

#[cfg(test)]
mod tests;
